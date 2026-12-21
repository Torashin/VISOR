//! One VISOR per user session. Two would fight over the same camera, the
//! same monitor and the same config file.
//!
//! The marker is a named auto-reset event rather than a mutex, because the
//! same object then carries the second launch's request: it sets the event,
//! and the running VISOR opens its tuning window, so starting VISOR again
//! shows it instead of doing nothing visible.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};
use windows::core::HSTRING;

/// `Local\`: one per logon session, so two users on one PC each get theirs.
pub const INSTANCE_NAME: &str = r"Local\VISOR-single-instance";

/// Personal branch: a launch with this argument asks the running VISOR to
/// connect or disconnect the Mu-so instead of showing its window. It is what
/// the desktop shortcut passes.
pub const SPEAKER_TOGGLE_ARG: &str = "--speaker-toggle";
const SPEAKER_EVENT_NAME: &str = r"Local\VISOR-speaker-toggle";

/// Whether this launch asks for the speaker toggle. The first argument is
/// the program itself and is skipped.
pub fn wants_speaker_toggle(args: impl IntoIterator<Item = String>) -> bool {
    args.into_iter().skip(1).any(|a| a == SPEAKER_TOGGLE_ARG)
}

/// What claiming the instance found.
pub enum Claim {
    /// This is the only VISOR. Keep it alive for the whole run.
    First(Instance),
    /// Another VISOR runs, and has been asked to show its window, or to
    /// toggle the speaker.
    AlreadyRunning,
    /// The marker could not be made. Run anyway: a second VISOR is a lesser
    /// harm than none.
    Unknown,
}

pub struct Instance {
    show: HANDLE,
    speaker: Option<HANDLE>,
}

// SAFETY: an event handle may be used from any thread.
unsafe impl Send for Instance {}

impl Instance {
    /// Whether a second launch asked for the window since the last call.
    pub fn show_requested(&self) -> bool {
        // SAFETY: a valid event handle owned by `self`; zero timeout.
        unsafe { WaitForSingleObject(self.show, 0) == WAIT_OBJECT_0 }
    }

    /// Whether a second launch asked for the speaker toggle since the last call.
    pub fn speaker_requested(&self) -> bool {
        // SAFETY: as in `show_requested`.
        self.speaker
            .is_some_and(|h| unsafe { WaitForSingleObject(h, 0) } == WAIT_OBJECT_0)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // SAFETY: the handles were created by `claim` and are closed once.
        unsafe {
            let _ = CloseHandle(self.show);
            if let Some(speaker) = self.speaker {
                let _ = CloseHandle(speaker);
            }
        }
    }
}

pub fn claim(speaker_toggle: bool) -> Claim {
    // SAFETY: an unnamed-security, auto-reset, initially clear event; the
    // name outlives the call.
    let made = unsafe { CreateEventW(None, false, false, &HSTRING::from(INSTANCE_NAME)) };
    let Ok(handle) = made else {
        return Claim::Unknown;
    };
    // SAFETY: read straight after the call that set it.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        // SAFETY: the handle refers to the running VISOR's event. This launch
        // came from the user, so it may hand its right to take the
        // foreground on: without that the window would open behind others.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(
                windows::Win32::UI::WindowsAndMessaging::ASFW_ANY,
            );
            if speaker_toggle {
                if let Ok(speaker) = speaker_event() {
                    let _ = SetEvent(speaker);
                    let _ = CloseHandle(speaker);
                }
            } else {
                let _ = SetEvent(handle);
            }
            let _ = CloseHandle(handle);
        }
        return Claim::AlreadyRunning;
    }
    Claim::First(Instance {
        show: handle,
        speaker: speaker_event().ok(),
    })
}

/// Opens the running VISOR's speaker event, or makes it for this one.
fn speaker_event() -> windows::core::Result<HANDLE> {
    // SAFETY: as in `claim`.
    unsafe { CreateEventW(None, false, false, &HSTRING::from(SPEAKER_EVENT_NAME)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_speaker_argument_asks_for_the_toggle() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(wants_speaker_toggle(args(&[
            "visor.exe",
            "--speaker-toggle"
        ])));
        assert!(!wants_speaker_toggle(args(&["visor.exe"])));
        assert!(!wants_speaker_toggle(args(&["--speaker-toggle"])));
        assert!(SPEAKER_EVENT_NAME.starts_with(r"Local\"));
    }

    #[test]
    fn the_name_is_per_session() {
        assert!(INSTANCE_NAME.starts_with(r"Local\"));
        assert!(
            !INSTANCE_NAME[6..].contains('\\'),
            "one name, no namespaces"
        );
    }
}
