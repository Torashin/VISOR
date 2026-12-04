use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

pub trait IdleSource: Send {
    /// How long since the last keyboard or mouse input.
    fn idle_for(&self) -> Duration;
}

/// Input within this long after VISOR's own wake input is that input, not you.
const OWN_INPUT_WINDOW_MS: u32 = 250;

pub struct Win32Idle {
    /// Tick of the last input that was not VISOR's own wake, or 0 before the
    /// first reading.
    last_real: AtomicU32,
}

impl Win32Idle {
    pub fn new() -> Self {
        Self {
            last_real: AtomicU32::new(0),
        }
    }
}

/// Which input tick to measure idleness from.
///
/// VISOR wakes a display by sending a zero-distance mouse move, and Windows
/// counts that as input. Counted, it would make every camera wake look like
/// the user touching the mouse, skipping the probation that lets a false
/// camera wake fall back. So input that lands just after VISOR's own wake is
/// treated as not having happened, and the previous real input is kept.
fn real_input_tick(observed: u32, own_wake: u32, previous_real: u32) -> u32 {
    let ours = own_wake != 0 && observed.wrapping_sub(own_wake) < OWN_INPUT_WINDOW_MS;
    if ours && previous_real != 0 {
        previous_real
    } else {
        observed
    }
}

impl Default for Win32Idle {
    fn default() -> Self {
        Self::new()
    }
}

impl IdleSource for Win32Idle {
    fn idle_for(&self) -> Duration {
        let mut info = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: `info` is a correctly sized, initialised LASTINPUTINFO.
        let ok = unsafe { GetLastInputInfo(&mut info) };
        if !ok.as_bool() {
            // Fail toward presence (spec §2.1): report zero idle so VISOR
            // never blanks a screen because this call failed.
            return Duration::ZERO;
        }
        // Both values are 32-bit millisecond tick counts that wrap roughly
        // every 49 days; wrapping_sub gives the correct delta across a wrap.
        let real = real_input_tick(
            info.dwTime,
            crate::actions::broadcast::last_wake_tick(),
            self.last_real.load(Ordering::Relaxed),
        );
        self.last_real.store(real, Ordering::Relaxed);
        // SAFETY: GetTickCount takes no arguments and has no preconditions.
        let now = unsafe { GetTickCount() };
        Duration::from_millis(now.wrapping_sub(real) as u64)
    }
}

/// Test double used by the engine tests in later tasks.
pub struct FakeIdle(AtomicU64);

impl FakeIdle {
    pub fn new(d: Duration) -> Self {
        Self(AtomicU64::new(d.as_millis() as u64))
    }
    pub fn set(&self, d: Duration) {
        self.0.store(d.as_millis() as u64, Ordering::Relaxed);
    }
}

impl IdleSource for FakeIdle {
    fn idle_for(&self) -> Duration {
        Duration::from_millis(self.0.load(Ordering::Relaxed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_idle_returns_what_it_was_given() {
        let f = FakeIdle::new(Duration::from_secs(42));
        assert_eq!(f.idle_for(), Duration::from_secs(42));
        f.set(Duration::from_secs(1));
        assert_eq!(f.idle_for(), Duration::from_secs(1));
    }

    #[test]
    fn visors_own_wake_input_does_not_count_as_the_user() {
        // Last real input at 1_000; VISOR woke the display at 50_000, and
        // Windows logged that as input at 50_010.
        assert_eq!(real_input_tick(50_010, 50_000, 1_000), 1_000);
        // Real input a second later is the user.
        assert_eq!(real_input_tick(51_000, 50_000, 1_000), 51_000);
        // Input from before the wake is real.
        assert_eq!(real_input_tick(1_000, 50_000, 900), 1_000);
        // VISOR never woke anything.
        assert_eq!(real_input_tick(7_000, 0, 1_000), 7_000);
    }

    #[test]
    fn win32_idle_reports_something_plausible() {
        // We cannot script real input, but the value must be finite and not
        // absurd — this catches a tick-arithmetic bug that returns ~49 days.
        let idle = Win32Idle::new().idle_for();
        assert!(
            idle < Duration::from_secs(60 * 60 * 24),
            "implausible idle time: {idle:?}"
        );
    }
}
