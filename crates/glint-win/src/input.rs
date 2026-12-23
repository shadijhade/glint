//! The state of the mouse's buttons and of the Shift, Ctrl, Alt and Windows keys, and the time a double click has.

use std::time::Duration;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU,
    VK_RBUTTON, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};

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
