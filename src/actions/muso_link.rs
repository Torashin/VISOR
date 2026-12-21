//! Personal branch: connect this PC to the Mu-so over Bluetooth from the
//! tray, a desktop shortcut or a spoken command, and send Windows sound to it
//! while it is connected.
//!
//! Connecting takes the speaker over from any other device: if one holds its
//! Bluetooth link, the speaker is put in standby first, which drops it, and
//! the PC's connection wakes it again. Disconnecting puts it back in standby.

mod policy;

use super::chime::wait_until;
use super::chime::win::{bt_oneshot, find, take_pwstr};
use crate::config::{ChimeConfig, Config};
use crate::core::engine::CheckSlot;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Win32::Media::Audio::{
    DEVICE_STATE_ACTIVE, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{
    KSPROPERTY_ONESHOT_DISCONNECT, KSPROPERTY_ONESHOT_RECONNECT,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::PCWSTR;

/// How often the worker checks whether the speaker is still connected.
const POLL: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const DISCONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Time for the other device's link to drop after the speaker goes to standby.
const RELEASE_SETTLE: Duration = Duration::from_secs(2);
/// A new Bluetooth link loses the first moment of sound on many speakers.
const SETTLE_BEFORE_CHIME: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkRequest {
    Connect,
    Disconnect,
    Toggle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LinkState {
    Unknown = 0,
    Disconnected = 1,
    Connected = 2,
    Working = 3,
}

impl LinkState {
    fn from_u8(value: u8) -> Self {
        match value {
            1 => Self::Disconnected,
            2 => Self::Connected,
            3 => Self::Working,
            _ => Self::Unknown,
        }
    }
}

pub fn menu_label(state: LinkState) -> &'static str {
    match state {
        LinkState::Connected => "Disconnect Mu-so",
        LinkState::Working => "Mu-so: working…",
        LinkState::Disconnected | LinkState::Unknown => "Connect Mu-so",
    }
}

/// Whether a request connects, given whether the PC already holds the link.
fn connects(request: LinkRequest, connected: bool) -> bool {
    match request {
        LinkRequest::Connect => true,
        LinkRequest::Disconnect => false,
        LinkRequest::Toggle => !connected,
    }
}

#[derive(Clone)]
pub struct SpeakerLink {
    tx: Sender<LinkRequest>,
    state: Arc<AtomicU8>,
}

impl SpeakerLink {
    /// Start the worker. Results go to `report`, which the tray shows.
    pub fn spawn(report: CheckSlot) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(AtomicU8::new(LinkState::Unknown as u8));
        let worker_state = Arc::clone(&state);
        std::thread::Builder::new()
            .name("speaker link".into())
            .spawn(move || worker(rx, &worker_state, &report))?;
        Ok(Self { tx, state })
    }

    pub fn request(&self, request: LinkRequest) {
        if self.tx.send(request).is_err() {
            tracing::warn!(?request, "speaker link worker is gone");
        }
    }

    pub fn state(&self) -> LinkState {
        LinkState::from_u8(self.state.load(Ordering::Relaxed))
    }
}

fn worker(rx: Receiver<LinkRequest>, state: &AtomicU8, report: &CheckSlot) {
    // SAFETY: initialises COM for this thread, which owns every COM object
    // created below.
    if let Err(error) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
        tracing::warn!(%error, "speaker link: COM unavailable");
        return;
    }
    // SAFETY: a plain COM call on this thread.
    let devices: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(devices) => devices,
            Err(error) => {
                tracing::warn!(%error, "speaker link: no audio devices");
                return;
            }
        };
    let mut link = Link {
        devices,
        speaker_id: None,
        restore: None,
    };
    link.speaker_id = link.speaker().ok().map(|(_, id)| id);
    loop {
        match rx.recv_timeout(POLL) {
            Ok(request) => {
                state.store(LinkState::Working as u8, Ordering::Relaxed);
                let message = link
                    .handle(request)
                    .unwrap_or_else(|e| format!("Mu-so: {e}"));
                tracing::info!(?request, %message, "speaker link");
                if let Ok(mut slot) = report.lock() {
                    *slot = Some(message);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let connected = link.connected();
        if !connected && link.restore.is_some() {
            tracing::info!("speaker link: Mu-so no longer connected");
            link.restore_output();
        }
        let shown = if connected {
            LinkState::Connected
        } else {
            LinkState::Disconnected
        };
        state.store(shown as u8, Ordering::Relaxed);
    }
}

struct Link {
    devices: IMMDeviceEnumerator,
    /// The speaker's endpoint id, null-terminated, once found.
    speaker_id: Option<Vec<u16>>,
    /// The default output before the speaker took over, to go back to.
    restore: Option<Vec<u16>>,
}

impl Link {
    /// The speaker's endpoint and id, by the name `[speaker_standby]
    /// windows_output` gives.
    fn speaker(&self) -> Result<(windows::Win32::Media::Audio::IMMDevice, Vec<u16>), String> {
        let cfg = Config::load_or_default(&Config::default_path());
        let wanted = match cfg.speaker_standby.windows_output.trim() {
            "" => "Mu-so",
            name => name,
        };
        // SAFETY: COM calls on this thread's own objects.
        unsafe {
            let (device, _) = find(&self.devices, wanted)
                .map_err(|e| e.to_string())?
                .ok_or_else(|| format!("no sound device matches \"{wanted}\""))?;
            let id = take_pwstr(device.GetId().map_err(|e| e.to_string())?);
            Ok((device, id))
        }
    }

    fn active(&self, id: &[u16]) -> bool {
        // SAFETY: `id` is null-terminated and outlives the call.
        let state = unsafe { self.devices.GetDevice(PCWSTR(id.as_ptr())) }
            .and_then(|d| unsafe { d.GetState() });
        matches!(state, Ok(s) if s == DEVICE_STATE_ACTIVE)
    }

    fn connected(&self) -> bool {
        self.speaker_id.as_deref().is_some_and(|id| self.active(id))
    }

    fn default_output(&self) -> Option<Vec<u16>> {
        // SAFETY: COM calls on this thread's own objects.
        unsafe {
            let device = self
                .devices
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()?;
            Some(take_pwstr(device.GetId().ok()?))
        }
    }

    /// Send Windows sound back where it was before the speaker connected,
    /// if that device is still there. Otherwise Windows has already chosen.
    fn restore_output(&mut self) {
        let Some(previous) = self.restore.take() else {
            return;
        };
        if !self.active(&previous) {
            return;
        }
        match policy::set_default_output(&previous) {
            Ok(()) => tracing::info!("speaker link: Windows sound back on the previous output"),
            Err(error) => tracing::warn!(%error, "speaker link: could not restore the output"),
        }
    }

    fn handle(&mut self, request: LinkRequest) -> Result<String, String> {
        let (device, id) = self.speaker()?;
        self.speaker_id = Some(id.clone());
        if connects(request, self.active(&id)) {
            self.connect(&device, &id)
        } else {
            self.disconnect(&device, &id)
        }
    }

    fn connect(
        &mut self,
        device: &windows::Win32::Media::Audio::IMMDevice,
        id: &[u16],
    ) -> Result<String, String> {
        let cfg = Config::load_or_default(&Config::default_path());
        let newly = !self.active(id);
        if newly {
            if let Some(ip) = cfg.speaker_standby.effective() {
                match super::speaker_standby::release_bluetooth(ip) {
                    Ok(true) => {
                        tracing::info!(
                            "speaker link: another device had the Mu-so; put it in standby"
                        );
                        std::thread::sleep(RELEASE_SETTLE);
                    }
                    Ok(false) => {}
                    Err(error) => tracing::warn!(%error, "speaker link: could not check the Mu-so"),
                }
            }
            // SAFETY: COM calls on this thread's own objects.
            unsafe { bt_oneshot(&self.devices, device, KSPROPERTY_ONESHOT_RECONNECT) }
                .map_err(|e| format!("Windows refused to connect it ({e})"))?;
            if !wait_until(CONNECT_TIMEOUT, Duration::from_millis(250), || {
                self.active(id)
            }) {
                return Err("did not connect (is it in range?)".into());
            }
        }
        if let Some(current) = self.default_output()
            && current != id
        {
            policy::set_default_output(id)
                .map_err(|e| format!("connected, but not made the default ({e})"))?;
            self.restore.get_or_insert(current);
        }
        if newly {
            std::thread::sleep(SETTLE_BEFORE_CHIME);
        }
        let chime = ChimeConfig {
            speaker: cfg.speaker_standby.windows_output.clone(),
            ..cfg.chime
        };
        if let Err(error) = super::chime::play_now(&chime) {
            tracing::warn!(%error, "speaker link: confirmation chime failed");
        }
        Ok("Mu-so connected".into())
    }

    fn disconnect(
        &mut self,
        device: &windows::Win32::Media::Audio::IMMDevice,
        id: &[u16],
    ) -> Result<String, String> {
        if !self.active(id) {
            self.restore_output();
            return Ok("Mu-so was not connected".into());
        }
        // SAFETY: COM calls on this thread's own objects.
        unsafe { bt_oneshot(&self.devices, device, KSPROPERTY_ONESHOT_DISCONNECT) }
            .map_err(|e| format!("Windows refused to disconnect it ({e})"))?;
        let gone = wait_until(DISCONNECT_TIMEOUT, Duration::from_millis(250), || {
            !self.active(id)
        });
        self.restore_output();
        if !gone {
            return Err("still connected after 10 s".into());
        }
        let cfg = Config::load_or_default(&Config::default_path());
        let Some(ip) = cfg.speaker_standby.effective() else {
            return Ok("Mu-so disconnected".into());
        };
        match super::speaker_standby::sleep(ip) {
            Ok(()) => Ok("Mu-so disconnected and asleep".into()),
            Err(error) => Ok(format!("Mu-so disconnected, but still awake ({error})")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_connects_only_when_not_connected() {
        assert!(connects(LinkRequest::Toggle, false));
        assert!(!connects(LinkRequest::Toggle, true));
        for connected in [false, true] {
            assert!(connects(LinkRequest::Connect, connected));
            assert!(!connects(LinkRequest::Disconnect, connected));
        }
    }

    #[test]
    fn the_menu_offers_the_opposite_of_the_current_state() {
        assert_eq!(menu_label(LinkState::Connected), "Disconnect Mu-so");
        assert_eq!(menu_label(LinkState::Disconnected), "Connect Mu-so");
        assert_eq!(menu_label(LinkState::Unknown), "Connect Mu-so");
    }

    #[test]
    #[ignore = "calls Windows' default-output switch, with the device already the default"]
    fn the_default_output_can_be_set() {
        // SAFETY: COM for this test thread, then plain COM calls on it.
        let devices: IMMDeviceEnumerator = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).unwrap()
        };
        let link = Link {
            devices,
            speaker_id: None,
            restore: None,
        };
        let current = link.default_output().unwrap();
        policy::set_default_output(&current).unwrap();
        assert_eq!(link.default_output(), Some(current));
    }

    #[test]
    fn states_round_trip_through_the_atomic() {
        for state in [
            LinkState::Unknown,
            LinkState::Disconnected,
            LinkState::Connected,
            LinkState::Working,
        ] {
            assert_eq!(LinkState::from_u8(state as u8), state);
        }
    }
}
