//! The state of the mouse's buttons.

use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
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
