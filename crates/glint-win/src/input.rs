//! The state of the mouse's buttons and of Space and the Shift, Ctrl, Alt and Windows keys, the time a double click has,
//! and whether a press is a pen's.

use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU,
    VK_RBUTTON, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageExtraInfo, GetSystemMetrics, SM_SWAPBUTTON};

/// Whether the primary mouse button is down now: the right one when the buttons are swapped, else the left one.
#[must_use]
pub fn primary_button_down() -> bool {
    // SAFETY: a number only.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    key_held(if swapped { VK_RBUTTON } else { VK_LBUTTON })
}

/// How long after one press of a button another one still makes a double click with it, as Windows is set.
#[must_use]
pub fn double_click_time() -> Duration {
    // SAFETY: a number only.
    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }))
}

/// Whether the mouse message this thread is handling was made by a pen. A tablet's driver can also move the mouse itself,
/// as Wacom's does with Windows Ink off: Windows doesn't know of a pen then.
#[must_use]
pub fn by_pen() -> bool {
    // SAFETY: a number only.
    let maker = unsafe { GetMessageExtraInfo() }.0;
    // How Windows marks what it makes of a pen or a finger. The last 7 bits number it, and the one before is a finger's.
    maker & 0xFFFF_FF80 == 0xFF51_5700
}

/// Whether Shift was down as of the latest keyboard message this thread read, rather than now.
#[must_use]
pub fn shift_down() -> bool {
    key_down(VK_SHIFT)
}

/// Whether Ctrl was down as of the latest keyboard message this thread read, rather than now.
#[must_use]
pub fn control_down() -> bool {
    key_down(VK_CONTROL)
}

/// Whether Space was down as of the latest keyboard message this thread read, rather than now.
#[must_use]
pub fn space_down() -> bool {
    key_down(VK_SPACE)
}

/// Whether Shift is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn shift_held() -> bool {
    key_held(VK_SHIFT)
}

/// Whether Ctrl is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn control_held() -> bool {
    key_held(VK_CONTROL)
}

/// Whether Alt is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn alt_held() -> bool {
    key_held(VK_MENU)
}

/// Whether a Windows key is down now, for a thread that reads no keyboard messages of its own.
#[must_use]
pub fn win_held() -> bool {
    key_held(VK_LWIN) || key_held(VK_RWIN)
}

fn key_held(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a number only.
    let state = unsafe { GetAsyncKeyState(i32::from(key.0)) };
    // The state's top bit is set while the key is down.
    state < 0
}

fn key_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a number only.
    let state = unsafe { GetKeyState(i32::from(key.0)) };
    // The state's top bit is set while the key is down.
    state < 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::SetMessageExtraInfo;

    #[test]
    fn a_pens_press_is_told_from_a_mouses_and_a_fingers() {
        for (maker, pen) in [
            (0, false),
            (0xFF51_5700, true),
            (0xFF51_5701, true),
            (0xFF51_577F, true),
            (0xFF51_5780, false),
            (0xFF51_57FF, false),
            // What another program says of a click it makes.
            (0x5700, false),
            (-1, false),
        ] {
            // SAFETY: a number only.
            unsafe { SetMessageExtraInfo(LPARAM(maker)) };
            assert_eq!(by_pen(), pen, "{maker:#x}");
        }
    }
}
