//! Menus: a popup menu of commands.

use crate::error::{CallError, Named};
use crate::message::Window;
use crate::window::Point;
use windows::Win32::Foundation::{LPARAM, POINT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, GetCursorPos, HMENU, MF_STRING, PostMessageW, SetForegroundWindow, TPM_LAYOUTRTL,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_NULL,
};
use windows::core::{HSTRING, Owned};

/// A popup menu, destroyed when dropped.
#[derive(Debug)]
pub struct PopupMenu(Owned<HMENU>);

impl PopupMenu {
    /// An empty menu.
    ///
    /// # Errors
    ///
    /// When Windows won't make the menu.
    pub fn new() -> Result<Self, CallError> {
        // SAFETY: no arguments.
        let menu = unsafe { CreatePopupMenu() }.named("CreatePopupMenu")?;
        // SAFETY: a menu just made, which nothing else owns or destroys.
        Ok(Self(unsafe { Owned::new(menu) }))
    }

    /// Adds an item that says `text` and chooses `command`. Command 0 is taken: it is what [`choose`](Self::choose)
    /// sees when nothing is chosen.
    ///
    /// # Errors
    ///
    /// When Windows won't add the item.
    pub fn append(&mut self, command: usize, text: &str) -> Result<(), CallError> {
        // SAFETY: a menu this owns, and text that lives until the call returns.
        unsafe { AppendMenuW(*self.0, MF_STRING, command, &HSTRING::from(text)) }.named("AppendMenuW")
    }

    /// Shows the menu at `at`, or at the pointer for `None`, and waits for a choice: the command chosen, or `None`
    /// when the menu was closed without one. `right_to_left` lays it out for a right-to-left language.
    ///
    /// The menu belongs to `owner`, which comes to the front first, as only then does a click elsewhere close the
    /// menu. Afterwards `owner` is posted a message that does nothing, which lets the menu close the next time it is
    /// shown. Windows documents both steps for the menu of a tray icon.
    #[must_use]
    pub fn choose(&self, owner: &Window, at: Option<Point>, right_to_left: bool) -> Option<usize> {
        let at = at.unwrap_or_else(pointer);
        let owner = owner.handle().get();
        // SAFETY: Windows checks the handle. Windows may refuse, and then the window stays where it is.
        let _ = unsafe { SetForegroundWindow(owner) };
        let mut flags = TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY;
        if right_to_left {
            flags |= TPM_LAYOUTRTL;
        }
        // SAFETY: a menu this owns and a window of this thread, as a `Window` isn't `Send`; no rectangle to avoid.
        let chosen = unsafe { TrackPopupMenu(*self.0, flags, at.x, at.y, None, owner, None) };
        // SAFETY: `WM_NULL` carries nothing and does nothing. A refused post only leaves the next menu as it was.
        let _ = unsafe { PostMessageW(Some(owner), WM_NULL, WPARAM(0), LPARAM(0)) };
        usize::try_from(chosen.0).ok().filter(|&command| command != 0)
    }
}

/// Where the pointer is on the screen, or the screen's corner when Windows won't say.
fn pointer() -> Point {
    let mut at = POINT::default();
    // SAFETY: a local the call writes. When it fails, `at` stays at the corner.
    let _ = unsafe { GetCursorPos(&raw mut at) };
    at.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::GetMenuItemCount;

    fn count(menu: &PopupMenu) -> i32 {
        // SAFETY: a menu the test made.
        unsafe { GetMenuItemCount(Some(*menu.0)) }
    }

    #[test]
    fn a_menu_takes_its_items_without_being_shown() {
        let mut menu = PopupMenu::new().expect("a menu");
        assert_eq!(count(&menu), 0);
        menu.append(1, "Open Glint").expect("an item");
        menu.append(2, "\u{0627}\u{0641}\u{062A}\u{062D}")
            .expect("an item in Arabic");
        assert_eq!(count(&menu), 2);
    }
}
