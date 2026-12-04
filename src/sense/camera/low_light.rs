use super::{CloseOnDrop, WinRtCamera};
use std::time::{Duration, Instant};
use windows::Media::Capture::{MediaCapture, MediaCaptureSharingMode};
use windows::Media::Devices::MediaDeviceControl;
use windows::Win32::Foundation::E_FAIL;
use windows::core::{Error, HSTRING, Result};

const DARK_LUMA: u8 = 48;
const DARK_FOR: Duration = Duration::from_millis(750);
const FRAME_STALL: Duration = Duration::from_millis(1250);
const RETRY_AFTER_FAILURE: Duration = Duration::from_secs(5 * 60);
// Exposure is the base-2 logarithm of seconds.
const MAX_SHUTTER: f64 = -2.0;

pub(super) enum ExposureAccess {
    Exclusive,
    Shared(HSTRING),
}

#[derive(Default)]
pub(super) struct LowLight {
    exposure: Option<Exposure>,
    meter: Meter,
    retry_at: Option<Instant>,
}

impl LowLight {
    pub(super) fn active(&self) -> bool {
        self.exposure.is_some()
    }

    pub(super) fn observe(
        &mut self,
        capture: &MediaCapture,
        access: &ExposureAccess,
        luma: Option<u8>,
        now: Instant,
        frame_events: bool,
    ) {
        let ready = self.exposure.is_none() && self.retry_at.is_none_or(|time| now >= time);
        if !self
            .meter
            .observe(luma.filter(|_| ready), now, frame_events)
        {
            return;
        }
        match Exposure::extend(capture, access) {
            Ok(exposure) => {
                self.exposure = Some(exposure);
                self.retry_at = None;
            }
            Err(error) => {
                tracing::info!(%error, "camera could not extend exposure");
                self.retry_at = Some(now + RETRY_AFTER_FAILURE);
            }
        }
    }

    pub(super) fn check_stall(&mut self, now: Instant) {
        if self.exposure.is_some() && self.meter.stalled(now) {
            tracing::warn!("camera stalled at the longer shutter");
            self.close();
            self.retry_at = Some(now + RETRY_AFTER_FAILURE);
        }
    }

    pub(super) fn close(&mut self) {
        // The longer shutter itself can brighten frames. Wait for the camera to
        // close before interpreting a frame under its original settings again.
        self.exposure = None;
        self.meter = Meter::default();
    }
}

#[derive(Default)]
struct Meter {
    last: Option<Instant>,
    dark_since: Option<Instant>,
}

impl Meter {
    fn observe(&mut self, luma: Option<u8>, now: Instant, frame_events: bool) -> bool {
        if self.last.is_some_and(|last| last >= now) {
            return false;
        }
        if frame_events && self.stalled(now) {
            self.dark_since = None;
        }
        self.last = Some(now);
        if luma.is_none_or(|luma| luma > DARK_LUMA) {
            self.dark_since = None;
            return false;
        }
        if now.duration_since(*self.dark_since.get_or_insert(now)) < DARK_FOR {
            return false;
        }
        self.dark_since = None;
        true
    }

    fn stalled(&self, now: Instant) -> bool {
        self.last
            .is_some_and(|last| now.saturating_duration_since(last) >= FRAME_STALL)
    }
}

struct Exposure {
    control: MediaDeviceControl,
    saved: (f64, bool),
    _owner: Option<CloseOnDrop<MediaCapture>>,
}

impl Exposure {
    fn extend(capture: &MediaCapture, access: &ExposureAccess) -> Result<Self> {
        // The shared reader keeps streaming while a separate session owns exposure.
        let owner = match access {
            ExposureAccess::Exclusive => None,
            ExposureAccess::Shared(id) if id.is_empty() => {
                return Err(Error::new(E_FAIL, "could not identify the shared camera"));
            }
            ExposureAccess::Shared(id) => Some(CloseOnDrop(
                WinRtCamera::initialize_capture(id, MediaCaptureSharingMode::ExclusiveControl)?,
                MediaCapture::Close,
            )),
        };
        let controller = owner
            .as_deref()
            .unwrap_or(capture)
            .VideoDeviceController()?;
        let control = controller.Exposure()?;
        let saved = read_exposure(&control)?;
        let caps = control.Capabilities()?;
        let target = shutter_target(saved.0, caps.Min()?, caps.Max()?, caps.Step()?)
            .ok_or_else(|| Error::new(E_FAIL, "no longer shutter within 250 ms"))?;
        let restore = Self {
            control,
            saved,
            _owner: owner,
        };
        if (saved.1 && !restore.control.TrySetAuto(false)?)
            || !restore.control.TrySetValue(target)?
        {
            return Err(Error::new(E_FAIL, "camera refused a longer shutter"));
        }
        let (actual, auto) = read_exposure(&restore.control)?;
        if !(!auto && actual > saved.0 && actual <= target) {
            return Err(Error::new(
                E_FAIL,
                "camera did not report a longer manual shutter within 250 ms",
            ));
        }
        tracing::info!(
            previous_ms = saved.0.exp2() * 1000.0,
            shutter_ms = actual.exp2() * 1000.0,
            "camera entered automatic low-light mode"
        );
        Ok(restore)
    }
}

impl Drop for Exposure {
    fn drop(&mut self) {
        let value = self.control.TrySetValue(self.saved.0);
        let auto = self.control.TrySetAuto(self.saved.1);
        let actual = read_exposure(&self.control);
        if matches!((&value, &auto), (Ok(true), Ok(true)))
            && actual
                .as_ref()
                .is_ok_and(|&(value, auto)| auto == self.saved.1 && (auto || value == self.saved.0))
        {
            tracing::info!("camera restored its original exposure");
        } else {
            tracing::warn!(?value, ?auto, ?actual, "restoring camera exposure failed");
        }
    }
}

fn read_exposure(control: &MediaDeviceControl) -> Result<(f64, bool)> {
    let (mut value, mut auto) = (0.0, false);
    if control.TryGetValue(&mut value)? && control.TryGetAuto(&mut auto)? {
        Ok((value, auto))
    } else {
        Err(Error::new(E_FAIL, "camera did not report its exposure"))
    }
}

fn shutter_target(current: f64, min: f64, max: f64, step: f64) -> Option<f64> {
    if ![current, min, max, step].into_iter().all(f64::is_finite)
        || !(min..=max).contains(&current)
        || step <= 0.0
    {
        return None;
    }
    let limit = max.min(MAX_SHUTTER);
    let target = min + ((limit - min) / step).floor() * step;
    (target > current && target <= limit).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::super::{Camera, capture_bitmap};
    use super::*;
    use windows::Devices::Enumeration::{DeviceClass, DeviceInformation};

    #[test]
    fn darkness_must_persist_across_distinct_frames() {
        let t = Instant::now();
        let ms = |ms| t + Duration::from_millis(ms);
        let mut meter = Meter::default();
        assert!(!meter.observe(Some(40), t, true));
        assert!(!meter.observe(Some(40), t, true));
        assert!(!meter.observe(Some(80), ms(500), true));
        assert!(!meter.observe(Some(40), ms(750), true));
        assert!(meter.observe(Some(40), ms(1500), true));
    }

    #[test]
    fn only_frame_events_can_show_a_gap_between_valid_samples() {
        let t = Instant::now();
        let mut meter = Meter::default();
        assert!(!meter.observe(Some(40), t, true));
        let after_stall = t + FRAME_STALL;
        assert!(meter.stalled(after_stall));
        assert!(!meter.observe(Some(40), after_stall, true));
        assert!(meter.observe(Some(40), after_stall + DARK_FOR, true));

        let mut periodic = Meter::default();
        assert!(!periodic.observe(Some(40), t, false));
        assert!(periodic.observe(Some(40), t + Duration::from_secs(2), false));
    }

    #[test]
    fn bounds_the_shutter_to_the_camera_range_and_quarter_second() {
        assert_eq!(shutter_target(-6.0, -11.0, -1.0, 1.0), Some(-2.0));
        assert_eq!(shutter_target(-6.0, -11.0, -3.0, 2.0), Some(-3.0));
        assert_eq!(shutter_target(-6.0, -11.0, -1.0, 2.0), Some(-3.0));
        assert_eq!(shutter_target(-2.0, -11.0, -1.0, 1.0), None);
        assert_eq!(shutter_target(-6.0, -11.0, -1.0, 0.0), None);
        assert_eq!(shutter_target(f64::NAN, -11.0, -1.0, 1.0), None);
    }

    #[test]
    #[ignore = "requires the authorized OKIOLABS A6 webcam"]
    fn a6_slow_shutter_delivers_frames_and_restores_exposure() -> Result<()> {
        let _ = tracing_subscriber::fmt().with_test_writer().try_init();
        let cameras =
            DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::VideoCapture)?.get()?;
        let device = (&cameras)
            .into_iter()
            .find(|device| device.Name().is_ok_and(|name| name == "OKIOLABS A6"))
            .expect("OKIOLABS A6 present")
            .Id()?;
        let mut camera = WinRtCamera::new(&device.to_string_lossy());
        camera.open();
        assert!(matches!(camera.exposure_access, ExposureAccess::Shared(_)));
        let sample = |camera: &mut WinRtCamera| {
            let until = Instant::now() + Duration::from_secs(4);
            let mut times = Vec::new();
            while Instant::now() < until && times.len() < 10 {
                std::thread::sleep(Duration::from_millis(15));
                if let Some(frame) = camera.acquire_frame(true)
                    && capture_bitmap(&frame).is_ok()
                {
                    times.push(camera.latest_frame.as_ref().unwrap().timestamp);
                }
            }
            let len = times.len();
            assert!(len >= 6, "camera delivered only {len} frames");
            (len - 1) as f64 * 10_000_000.0 / (times[len - 1] - times[0]) as f64
        };
        let before = sample(&mut camera);
        camera.observe_light(Some(32), true);
        std::thread::sleep(DARK_FOR + Duration::from_millis(15));
        let frame = camera
            .acquire_frame(true)
            .expect("fresh frame before enabling");
        drop(frame);
        camera.observe_light(Some(32), true);
        let exposure = camera
            .low_light
            .exposure
            .as_ref()
            .expect("automatic shutter activated");
        let normal = exposure.saved;
        assert_eq!(read_exposure(&exposure.control)?, (-2.0, false));
        std::thread::sleep(Duration::from_millis(550));
        let slow = sample(&mut camera);
        camera.close();
        let verify = CloseOnDrop(
            WinRtCamera::initialize_capture(&device, MediaCaptureSharingMode::ExclusiveControl)?,
            MediaCapture::Close,
        );
        let restored = read_exposure(&verify.VideoDeviceController()?.Exposure()?)?;
        assert_eq!(restored.1, normal.1);
        if !normal.1 {
            assert_eq!(restored.0, normal.0);
        }
        println!(
            "A6 frame delivery {before:.1} fps normal, {slow:.1} fps at 250 ms, restored exposure {restored:?}"
        );
        assert!(
            slow < 9.0 && slow < before,
            "shutter did not lower camera delivery rate"
        );
        Ok(())
    }
}
