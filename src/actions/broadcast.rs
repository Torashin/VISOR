use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SC_MONITORPOWER, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SYSCOMMAND,
};

const MONITOR_ON: isize = -1;
const MONITOR_OFF: isize = 2;

/// Spec §6.3 — the quarantined mechanism of last resort.
///
/// Limit the time spent waiting on each window so a stalled recipient cannot
/// block startup or the tray message pump indefinitely.
pub fn set_power(on: bool) {
    // SAFETY: a broadcast WM_SYSCOMMAND with well-formed parameters; no
    // out-parameters and no pointers are passed.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SYSCOMMAND,
            WPARAM(SC_MONITORPOWER as usize),
            LPARAM(if on { MONITOR_ON } else { MONITOR_OFF }),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

/// Wake a display that Windows has put in standby, the way a mouse wiggle does.
///
/// `set_power(true)` is not enough on Windows 10 and 11: the monitor starts to
/// wake, but Windows still counts the display as off, sends no picture, and the
/// monitor goes back to sleep. Real input is what Windows turns the display on
/// for, so this sends a mouse move of zero distance. The pointer does not move.
///
/// It does reset the "time since last input" clock (`GetLastInputInfo`), so
/// the time it was sent is kept in [`last_wake_tick`] for the idle source to
/// discount.
pub fn wake() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
    };
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: GetTickCount has no preconditions.
    let tick = unsafe { windows::Win32::System::SystemInformation::GetTickCount() };
    // Stored before sending, so the idle source can never see the input
    // without also seeing that it was ours. 0 means "never", so avoid it.
    LAST_WAKE_TICK.store(tick.max(1), std::sync::atomic::Ordering::Release);
    // SAFETY: one fully initialised INPUT, and the size passed is its own.
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    if sent != 1 {
        tracing::warn!("SendInput did not accept the wake move");
    }
}

/// `GetTickCount` when [`wake`] last sent its input, or 0 if it never has.
static LAST_WAKE_TICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn last_wake_tick() -> u32 {
    LAST_WAKE_TICK.load(std::sync::atomic::Ordering::Acquire)
}
