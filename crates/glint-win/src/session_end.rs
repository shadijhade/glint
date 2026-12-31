//! The end of a Windows session: a shutdown, a restart or a sign-out. Windows asks every window first, and one that isn't
//! ready can hold it up.

use crate::subclass::{self, Message, Next, Refused, Subclass};
use crate::window::Hwnd;
use std::cell::RefCell;
use windows::Win32::System::Shutdown::{ShutdownBlockReasonCreate, ShutdownBlockReasonDestroy};
use windows::Win32::UI::WindowsAndMessaging::WM_QUERYENDSESSION;
use windows::core::HSTRING;

/// The longest reason that Windows takes (`MAX_STR_BLOCKREASON`, with the zero at its end), in UTF-16 units.
const LONGEST: usize = 255;

thread_local! {
    /// The windows of this thread that hold the end of the session up.
    static HOLDING: RefCell<Vec<Hwnd>> = const { RefCell::new(Vec::new()) };
}

/// Has `window`, a window of the calling thread, hold the end of the session up because of `reason`, a short sentence, or
/// no longer when there is none. Windows shows the reason, or the beginning of a very long one, with the app's name, and the
/// person goes back to the app or ends the session all the same.
///
/// # Errors
///
/// When the window isn't one of the calling thread's, or is gone.
pub fn hold(window: Hwnd, reason: Option<&str>) -> Result<(), Refused> {
    let Some(reason) = reason else {
        let was_holding = HOLDING.with_borrow_mut(|holding| {
            let before = holding.len();
            holding.retain(|one| *one != window);
            holding.len() < before
        });
        if was_holding {
            subclass::remove::<Asked>(window);
            // SAFETY: Windows checks the handle.
            let _ = unsafe { ShutdownBlockReasonDestroy(window.get()) };
        }
        return Ok(());
    };
    subclass::add::<Asked>(window)?;
    HOLDING.with_borrow_mut(|holding| {
        if !holding.contains(&window) {
            holding.push(window);
        }
    });
    // Without a reason Windows names the app alone.
    // SAFETY: Windows checks the handle, and copies the text before the call returns.
    let _ = unsafe { ShutdownBlockReasonCreate(window.get(), &HSTRING::from(cut(reason))) };
    Ok(())
}

/// As much of `reason` as Windows takes.
fn cut(reason: &str) -> &str {
    let mut long = 0;
    let past = reason.char_indices().find(|(_, letter)| {
        long += letter.len_utf16();
        long > LONGEST
    });
    past.map_or(reason, |(at, _)| reason.split_at(at).0)
}

/// Answers Windows' question for a window that holds the end of the session up.
struct Asked;

impl Subclass for Asked {
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        if message.id() == WM_QUERYENDSESSION {
            0
        } else {
            next.pass()
        }
    }

    fn destroyed(window: Hwnd) {
        HOLDING.with_borrow_mut(|holding| holding.retain(|one| *one != window));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{AppMessage, Procedure, Window};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    /// Leaves every message to Windows.
    struct Quiet;

    impl Procedure for Quiet {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    #[test]
    fn the_session_ends_only_once_nothing_holds_it_up() {
        let window = Window::hidden::<Quiet>("GlintSessionEndTest", "session end test").expect("a hidden window");
        let window = window.handle();
        let may_end = || {
            let nothing = (Some(WPARAM(0)), Some(LPARAM(0)));
            // SAFETY: a window of this thread, and the message carries no pointers.
            unsafe { SendMessageW(window.get(), WM_QUERYENDSESSION, nothing.0, nothing.1) }.0 != 0
        };
        assert!(may_end());
        hold(window, None).expect("nothing is held");
        assert!(may_end());
        hold(window, Some("notes.txt isn't saved")).expect("a window of this thread");
        assert!(!may_end());
        hold(window, Some("two files aren't saved")).expect("another reason");
        assert!(!may_end());
        hold(window, None).expect("they are saved");
        assert!(may_end());
        assert!(HOLDING.with_borrow(Vec::is_empty));
    }

    #[test]
    fn a_very_long_reason_is_cut_between_two_letters() {
        assert_eq!(cut("notes.txt"), "notes.txt");
        let long = "a".repeat(LONGEST);
        assert_eq!(cut(&long), long);
        assert_eq!(cut(&format!("{long}b")), long);
        // Two units each, and no half of one.
        assert_eq!(cut(&"😀".repeat(200)), "😀".repeat(LONGEST / 2));
    }
}
