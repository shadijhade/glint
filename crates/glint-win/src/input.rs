//! The state of the mouse's buttons and of the Shift and Ctrl keys.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_RBUTTON, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};

/// Whether the primary mouse button is down now: the right one when the buttons are swapped, else the left one.
#[must_use]
pub fn primary_button_down() -> bool {
    // SAFETY: a number only.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    let primary = if swapped { VK_RBUTTON } else { VK_LBUTTON };
    // SAFETY: a number only.
    let state = unsafe { GetAsyncKeyState(i32::from(primary.0)) };
    // The state's top bit is set while the button is down.
    state < 0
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

fn key_down(key: VIRTUAL_KEY) -> bool {
    // SAFETY: a number only.
    let state = unsafe { GetKeyState(i32::from(key.0)) };
    // The state's top bit is set while the key is down.
    state < 0
}
