//! The state of the mouse's buttons and of the Shift, Ctrl, Alt and Windows keys, the time a double click has, whether a
//! press is a pen's or a finger's, how long nobody has used any of them, and what the keys type on each of the person's
//! keyboards.

use glint_num::size_u32;
use std::time::Duration;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyState, GetKeyboardLayout, GetKeyboardLayoutList, GetLastInputInfo, HKL,
    LASTINPUTINFO, MAPVK_VSC_TO_VK_EX, MapVirtualKeyExW, ToUnicodeEx, VIRTUAL_KEY, VK_CONTROL, VK_LBUTTON, VK_LWIN,
    VK_MENU, VK_RBUTTON, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageExtraInfo, GetSystemMetrics, SM_SWAPBUTTON};

/// Whether the primary mouse button is down now: the right one when the buttons are swapped, else the left one.
#[must_use]
pub fn primary_button_down() -> bool {
    // SAFETY: a number only.
    let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
    key_held(if swapped { VK_RBUTTON } else { VK_LBUTTON })
}

/// Whether the secondary mouse button, the one that asks for a menu, was down as of the latest message of the mouse that this
/// thread read, rather than now. While it says so, the message that the button was let go is still to be read.
#[must_use]
pub fn secondary_button_down() -> bool {
    // The messages name the buttons by what they do, so this is the left one when the buttons are swapped.
    key_down(VK_RBUTTON)
}

/// How long after one press of a button another one still makes a double click with it, as Windows is set.
#[must_use]
pub fn double_click_time() -> Duration {
    // SAFETY: a number only.
    Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }))
}

/// How long ago somebody last used the mouse, the keyboard, a pen or a finger, in whatever program that was.
#[must_use]
pub fn idle() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_u32::<LASTINPUTINFO>(),
        dwTime: 0,
    };
    // SAFETY: the structure is this function's own, and says how big it is.
    if !unsafe { GetLastInputInfo(&raw mut last) }.as_bool() {
        return Duration::ZERO;
    }
    // SAFETY: a number only.
    since(last.dwTime, unsafe { GetTickCount() })
}

/// How long before `now` the input at `then` came, both in milliseconds of Windows' clock. It starts over at zero every
/// 49.7 days, and an input that a program makes says itself when it came, which can be a little after `now`.
fn since(then: u32, now: u32) -> Duration {
    let ago = now.wrapping_sub(then);
    Duration::from_millis(if ago > u32::MAX / 2 { 0 } else { ago.into() })
}

/// Whether the mouse message this thread is handling was made by a pen or by a finger. A tablet's driver can also move the
/// mouse itself, as Wacom's does with Windows Ink off: Windows doesn't know of a pen then.
#[must_use]
pub fn by_pen_or_finger() -> bool {
    // SAFETY: a number only.
    let maker = unsafe { GetMessageExtraInfo() }.0;
    // How Windows marks what it makes of a pen or a finger. The last 7 bits number it, and the one before is a finger's.
    maker & 0xFFFF_FF00 == 0xFF51_5700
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

/// What the keys type on each of the person's keyboards, read anew each time, since one can be added at any moment. The
/// one that is on in this thread's window comes first. The keys are in the same order for all of them, each alone and
/// with Shift. A key that types no text by itself, as an accent that waits for its letter, has an empty one.
///
/// There is nothing to compare for a person with one keyboard: the list is empty then.
#[must_use]
pub fn keyboards() -> Vec<Vec<String>> {
    // SAFETY: a number only.
    keyboards_from(unsafe { GetKeyboardLayout(0) })
}

/// [`keyboards`], with `on` as the one that is on.
fn keyboards_from(on: HKL) -> Vec<Vec<String>> {
    let mut layouts = layouts();
    if layouts.len() < 2 {
        return Vec::new();
    }
    // False goes before true.
    layouts.sort_by_key(|&layout| layout != on);
    layouts.into_iter().map(keys_of).collect()
}

/// The person's keyboards.
fn layouts() -> Vec<HKL> {
    // SAFETY: with no list to fill, the call only counts the layouts.
    let count = usize::try_from(unsafe { GetKeyboardLayoutList(None) }).unwrap_or(0);
    let mut layouts = vec![HKL::default(); count];
    // SAFETY: the call writes no more layouts than the list has room for, which the binding tells it.
    let count = usize::try_from(unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }).unwrap_or(0);
    layouts.truncate(count);
    layouts
}

/// What each key types on `layout`, alone and with Shift.
fn keys_of(layout: HKL) -> Vec<String> {
    // The keys by their places, as scan codes: from 1 to the last one of the bottom row, the space bar, and the one
    // beside the left Shift that only some keyboards have.
    (0x02..=0x35)
        .chain([0x39, 0x56])
        .flat_map(|key| [false, true].map(|shift| typed_by(key, shift, layout)))
        .collect()
}

/// What the key with the scan code `key` types on `layout`, alone or with Shift.
fn typed_by(key: u32, shift: bool, layout: HKL) -> String {
    /// The keyboard's own state stays as it is, and with it an accent that somebody has typed and that waits for its
    /// letter (Windows 10 1607 and later).
    const STATE_STAYS: u32 = 1 << 2;
    let mut held = [0; 256];
    if shift {
        held[usize::from(VK_SHIFT.0)] = 0x80;
    }
    let mut text = [0; 16];
    // SAFETY: the calls read `held` and write no more to `text` than it has room for, which the binding tells them.
    let length = unsafe {
        let code = MapVirtualKeyExW(key, MAPVK_VSC_TO_VK_EX, Some(layout));
        ToUnicodeEx(code, key, &held, &mut text, STATE_STAYS, Some(layout))
    };
    // An accent's length is below zero, and Tab, Enter and Backspace type a control character.
    usize::try_from(length)
        .ok()
        .and_then(|length| String::from_utf16(text.get(..length)?).ok())
        .filter(|text| !text.contains(char::is_control))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::UI::WindowsAndMessaging::SetMessageExtraInfo;

    #[test]
    fn a_pens_and_a_fingers_press_are_told_from_a_mouses() {
        for (maker, by_hand) in [
            (0, false),
            (0xFF51_5700, true),
            (0xFF51_5701, true),
            (0xFF51_577F, true),
            (0xFF51_5780, true),
            (0xFF51_57FF, true),
            // What another program says of a click it makes.
            (0x5700, false),
            (-1, false),
        ] {
            // SAFETY: a number only.
            unsafe { SetMessageExtraInfo(LPARAM(maker)) };
            assert_eq!(by_pen_or_finger(), by_hand, "{maker:#x}");
        }
    }

    #[test]
    fn how_long_nobody_has_used_the_pc_counts_over_the_clocks_start() {
        for (then, now, ago) in [
            (1_000, 1_000, 0),
            (1_000, 61_000, 60_000),
            (u32::MAX - 499, 500, 1_000),
            // An input that says it came later than now.
            (1_015, 1_000, 0),
            (5, u32::MAX - 5, 0),
        ] {
            assert_eq!(since(then, now), Duration::from_millis(ago), "{then} {now}");
        }
        // Whatever it is here, it began after the PC did, and time only adds to it as long as nobody uses it.
        assert!(idle() < Duration::from_hours(25 * 24));
    }

    #[test]
    fn the_keys_of_a_keyboard_are_the_texts_they_type() {
        // SAFETY: a number only.
        let keys = keys_of(unsafe { GetKeyboardLayout(0) });
        assert!(!keys.concat().contains(char::is_control), "{keys:?}");
        // Whatever this PC's keyboard is, every row has keys that type something, and with Shift something else.
        let keys: Vec<&[String]> = keys.chunks(2).collect();
        for first in [0x02, 0x10, 0x1E, 0x2C] {
            let row = &keys[first - 0x02..first - 0x02 + 10];
            assert!(row.iter().filter(|key| !key[0].is_empty()).count() > 5, "{row:?}");
            assert!(row.iter().filter(|key| key[0] != key[1]).count() > 5, "{row:?}");
        }
        // The space bar comes after the rows.
        assert_eq!(keys[0x36 - 0x02][0], " ");
    }

    #[test]
    fn all_keyboards_have_the_same_keys_and_the_one_that_is_on_comes_first() {
        let layouts = layouts();
        for &on in &layouts {
            let keyboards = keyboards_from(on);
            // One keyboard alone has nothing to be compared with.
            assert_eq!(keyboards.len(), if layouts.len() < 2 { 0 } else { layouts.len() });
            assert!(keyboards.first().is_none_or(|first| *first == keys_of(on)), "{on:?}");
            assert!(
                keyboards.iter().all(|keys| keys.len() == keyboards[0].len()),
                "{keyboards:?}"
            );
        }
    }
}
