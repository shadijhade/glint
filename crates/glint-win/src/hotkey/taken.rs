//! A shortcut of a Windows key and a letter that another program holds, heard before that program is.
//!
//! [`Hotkey::register`] fails for such a shortcut, so a low-level keyboard hook takes the letter while a Windows key is
//! down, and presses a stand-in: a key no keyboard has, registered as a shortcut of this program's. The stand-in does
//! two things the hook can't. Windows lets a program it reports a shortcut to bring its window to the front, and a
//! Windows key let go of after another key was pressed doesn't open Start.
//!
//! Windows calls no hook of a program for keys typed into a window of one with more rights (one run as administrator),
//! so there the shortcut stays the other program's.

use super::{Hotkey, Stopper};
use crate::error::{CallError, Named};
use crate::input::{alt_held, control_held, shift_held, win_held};
use glint_num::size_u32;
use std::cell::Cell;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_WIN, SendInput, VIRTUAL_KEY,
    VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_UP, MSG, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_HOTKEY,
};

/// The stand-ins tried, in order: virtual keys Windows leaves unassigned. Not 0xE8, another such key, which `AutoHotkey`
/// presses on its own account.
const STAND_INS: [u16; 9] = [0x97, 0x98, 0x99, 0x9A, 0x9B, 0x9C, 0x9D, 0x9E, 0x9F];

/// How long after a Windows key went down the hook trusts having seen it, in milliseconds, where Windows doesn't say it
/// is down. A key held repeats well within it. It is no longer, as the hook doesn't see the key let go of on the lock
/// screen, and a plain letter typed later must stay one.
const SEEN_FOR: u32 = 1000;

thread_local! {
    /// What the calling thread's hook takes, while it has one.
    static WATCH: Cell<Option<Watch>> = const { Cell::new(None) };
    /// The hook pressed the stand-in, and the thread hasn't heard of it yet: another program's press of that key is
    /// nothing to it.
    static PRESSED: Cell<bool> = const { Cell::new(false) };
}

/// The shortcut, this program's until this is dropped. Only the thread that took it can let it go, so this stays
/// there: it isn't `Send`.
#[derive(Debug)]
pub struct TakenKey {
    hook: HHOOK,
    /// The stand-in pressed with a Windows key down.
    with_win: Hotkey,
    /// The stand-in pressed where Windows doesn't know of the Windows key.
    alone: Hotkey,
}

impl TakenKey {
    /// Takes a Windows key and the letter `key`, a virtual key, for the calling thread, which has to
    /// [`listen`](Self::listen) at once: until then every key typed waits for it. One to a thread.
    ///
    /// # Errors
    ///
    /// When every stand-in is another program's, or Windows refuses the hook.
    pub fn take(key: u16) -> Result<Self, CallError> {
        let (stand_in, with_win, alone) = stand_in()?;
        // SAFETY: no name asks for this program's own module, which stays loaded.
        let module = unsafe { GetModuleHandleW(None) }.named("GetModuleHandleW")?;
        WATCH.set(Some(Watch::new(key, stand_in)));
        // SAFETY: `key_event` is in this module and has the signature of a keyboard hook. Windows calls it on this
        // thread, while it waits for messages, until the hook is let go as this is dropped.
        let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_event), Some(module.into()), 0) }
            .named("SetWindowsHookExW")
            .inspect_err(|_| WATCH.set(None))?;
        Ok(Self { hook, with_win, alone })
    }

    /// What ends [`listen`](Self::listen), from any thread.
    #[must_use]
    pub fn stopper(&self) -> Stopper {
        self.with_win.stopper()
    }

    /// Calls `pressed` for each press of the shortcut, until a [`Stopper`] ends it or Windows can't read the thread's
    /// messages. Every key typed waits for `pressed` to return.
    pub fn listen(&self, mut pressed: impl FnMut()) {
        let mut message = MSG::default();
        // SAFETY: a local the call writes, with this thread's own messages. It returns 0 for WM_QUIT and -1 when it
        // fails.
        while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY
                && i32::try_from(message.wParam.0).is_ok_and(|id| id == self.with_win.id || id == self.alone.id)
                && PRESSED.take()
            {
                pressed();
            }
        }
    }
}

impl Drop for TakenKey {
    fn drop(&mut self) {
        // SAFETY: the hook this set, let go once, on the thread that set it (the value isn't `Send`).
        let _ = unsafe { UnhookWindowsHookEx(self.hook) };
        WATCH.set(None);
    }
}

/// The first stand-in no other program has, registered with a Windows key and alone.
///
/// # Errors
///
/// When other programs have them all: the error of the last.
fn stand_in() -> Result<(u16, Hotkey, Hotkey), CallError> {
    let register = |key: u16| {
        let with_win = Hotkey::register(MOD_WIN.0, u32::from(key))?;
        Ok((key, with_win, Hotkey::register(0, u32::from(key))?))
    };
    let [first, others @ ..] = STAND_INS;
    others
        .into_iter()
        .fold(register(first), |found, key| found.or_else(|_| register(key)))
}

/// The hook: Windows calls it with each key pressed or let go of, before any program hears of it.
///
/// # Safety
///
/// Only Windows may call it, as a `WH_KEYBOARD_LL` hook.
unsafe extern "system" fn key_event(code: i32, message: WPARAM, event: LPARAM) -> LRESULT {
    if u32::try_from(code) == Ok(HC_ACTION) {
        // SAFETY: with this code Windows passes a KBDLLHOOKSTRUCT of its own, there until the hook returns.
        let event = unsafe { &*std::ptr::with_exposed_provenance::<KBDLLHOOKSTRUCT>(event.0.cast_unsigned()) };
        if hear(event) {
            return LRESULT(1);
        }
    }
    // SAFETY: what Windows passed, handed on as it came. The hook's handle isn't needed.
    unsafe { CallNextHookEx(None, code, message, event) }
}

/// Whether the key is kept from every program. The stand-in is pressed here, in the hook, so that Windows has it before
/// the Windows key is let go of.
fn hear(event: &KBDLLHOOKSTRUCT) -> bool {
    let Some(mut watch) = WATCH.get() else { return false };
    let heard = watch.hear(
        event.vkCode,
        !event.flags.contains(LLKHF_UP),
        event.time,
        Modifiers::now,
    );
    WATCH.set(Some(watch));
    match heard {
        Heard::Other => false,
        Heard::Kept => true,
        // Pressing it calls this hook again, for the stand-in, so nothing is borrowed here.
        Heard::Pressed if press(watch.stand_in) => true,
        Heard::Pressed => {
            // Windows took no key: the shortcut does what it would without this.
            watch.kept = false;
            WATCH.set(Some(watch));
            false
        }
    }
}

/// Presses `key` and lets it go. False when Windows doesn't take it.
fn press(key: u16) -> bool {
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(key),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    PRESSED.set(true);
    let events = [event(KEYBD_EVENT_FLAGS(0)), event(KEYEVENTF_KEYUP)];
    // SAFETY: the events are keyboard ones, as their type says, and live until the call returns.
    unsafe { SendInput(&events, size_u32::<INPUT>().cast_signed()) == 2 }
}

/// Which of the keys held with a letter are down.
#[derive(Clone, Copy, Default)]
struct Modifiers {
    win: bool,
    /// Ctrl, Alt or Shift, which make it another shortcut.
    others: bool,
}

impl Modifiers {
    fn now() -> Self {
        Self {
            win: win_held(),
            others: control_held() || alt_held() || shift_held(),
        }
    }
}

/// What the hook makes of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    /// Not the shortcut's: it goes on to the programs.
    Other,
    /// The shortcut was pressed.
    Pressed,
    /// The shortcut's letter, still held or let go of.
    Kept,
}

/// Finds the shortcut among the keys.
#[derive(Clone, Copy)]
struct Watch {
    key: u16,
    stand_in: u16,
    /// When a Windows key last went down, by the events' clock, until it is let go of.
    win_seen: Option<u32>,
    /// The letter is down and was kept.
    kept: bool,
}

impl Watch {
    fn new(key: u16, stand_in: u16) -> Self {
        Self {
            key,
            stand_in,
            win_seen: None,
            kept: false,
        }
    }

    /// What the key `code` going `down`, or up, at `time` is. `held` says which modifiers are down, and is asked only
    /// for the shortcut's letter.
    fn hear(&mut self, code: u32, down: bool, time: u32, held: impl Fn() -> Modifiers) -> Heard {
        if code == u32::from(VK_LWIN.0) || code == u32::from(VK_RWIN.0) {
            self.win_seen = down.then_some(time);
            return Heard::Other;
        }
        if code != u32::from(self.key) {
            return Heard::Other;
        }
        if self.kept {
            self.kept = down;
            return Heard::Kept;
        }
        if !down {
            return Heard::Other;
        }
        let held = held();
        // The clock starts again from zero every 49.7 days.
        let seen = self.win_seen.is_some_and(|at| time.wrapping_sub(at) <= SEEN_FOR);
        if held.others || !(held.win || seen) {
            return Heard::Other;
        }
        self.kept = true;
        Heard::Pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const E: u32 = 0x45;
    const WIN: u32 = 0x5B;
    const NONE: Modifiers = Modifiers {
        win: false,
        others: false,
    };
    const WIN_HELD: Modifiers = Modifiers {
        win: true,
        others: false,
    };

    fn watch() -> Watch {
        Watch::new(0x45, 0x97)
    }

    #[test]
    fn win_and_the_letter_is_one_press_however_long_it_is_held() {
        let mut watch = watch();
        assert_eq!(watch.hear(WIN, true, 0, || NONE), Heard::Other);
        assert_eq!(watch.hear(E, true, 5000, || WIN_HELD), Heard::Pressed);
        assert_eq!(watch.hear(E, true, 5500, || WIN_HELD), Heard::Kept);
        // The stand-in itself goes on, to be reported as a shortcut.
        assert_eq!(watch.hear(0x97, true, 5500, || WIN_HELD), Heard::Other);
        // Win is let go of first: the letter's repeats and its release are still no program's.
        assert_eq!(watch.hear(WIN, false, 5600, || NONE), Heard::Other);
        assert_eq!(watch.hear(E, true, 5700, || NONE), Heard::Kept);
        assert_eq!(watch.hear(E, false, 5800, || NONE), Heard::Kept);
        assert_eq!(
            watch.hear(E, true, 5900, || NONE),
            Heard::Other,
            "a plain letter after it"
        );
        assert_eq!(watch.hear(E, false, 6000, || NONE), Heard::Other);
    }

    #[test]
    fn other_shortcuts_and_plain_letters_go_on() {
        let mut watch = watch();
        assert_eq!(watch.hear(E, true, 0, || NONE), Heard::Other);
        assert_eq!(watch.hear(0x52, true, 0, || WIN_HELD), Heard::Other, "Win+R");
        let with_shift = Modifiers {
            win: true,
            others: true,
        };
        assert_eq!(watch.hear(E, true, 0, || with_shift), Heard::Other);
        // Its repeats too, and the letter let go of.
        assert_eq!(watch.hear(E, false, 10, || with_shift), Heard::Other);
    }

    #[test]
    fn a_windows_key_only_the_hook_saw_counts_for_a_moment() {
        let mut watch = watch();
        let near_the_end = u32::MAX - 100;
        watch.hear(WIN, true, near_the_end, || NONE);
        assert_eq!(
            watch.hear(E, true, 200, || NONE),
            Heard::Pressed,
            "the clock started again"
        );
        watch.hear(E, false, 250, || NONE);
        // Let go of on the lock screen, which the hook doesn't see.
        assert_eq!(watch.hear(E, true, 5000, || NONE), Heard::Other);
        watch.hear(WIN, true, 6000, || NONE);
        watch.hear(WIN, false, 6100, || NONE);
        assert_eq!(watch.hear(E, true, 6200, || NONE), Heard::Other);
    }
}
