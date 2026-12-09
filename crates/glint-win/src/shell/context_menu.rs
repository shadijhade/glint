//! The shell's right-click menu of items: showing it, and running its verbs.

use super::ShellItems;
use crate::error::{CallError, Named};
use crate::menu::PopupMenu;
use crate::subclass::{self, Message, Next, Subclass};
use crate::window::{Hwnd, Point};
use glint_num::size_u32;
use std::cell::RefCell;
use std::ffi::CStr;
use std::ops::BitOr;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{
    BHID_SFUIObject, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_NORMAL, CMIC_MASK_CONTROL_DOWN, CMIC_MASK_PTINVOKE,
    CMIC_MASK_SHIFT_DOWN, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, GCS_VERBW, IContextMenu, IContextMenu2,
    IContextMenu3, SEE_MASK_NOASYNC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM,
    WM_MENUCHAR,
};
use windows::core::{Interface, PCSTR, PCWSTR, PSTR};

/// The command ids the shell may give its items.
const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
/// Strings in the command info are UTF-16 too (`SEE_MASK_UNICODE`; the crate doesn't name it for menus).
const CMIC_MASK_UNICODE: u32 = 0x0000_4000;

thread_local! {
    /// The menu open on this thread, for its submenus that fill themselves in as they open.
    static OPEN: RefCell<Option<(Option<IContextMenu3>, Option<IContextMenu2>)>> = const { RefCell::new(None) };
}

/// The shell's right-click menu of items.
#[derive(Clone, Debug)]
pub struct ContextMenu(IContextMenu);

/// What the shell puts in a menu besides its usual items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuItems(u32);

impl MenuItems {
    /// The usual items only.
    pub const NORMAL: Self = Self(CMF_NORMAL);
    /// Rename, which the shell adds only when the caller can rename items.
    pub const RENAME: Self = Self(CMF_CANRENAME);
    /// The items File Explorer adds while Shift is held, such as Copy as path.
    pub const EXTENDED: Self = Self(CMF_EXTENDEDVERBS);
}

impl BitOr for MenuItems {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// An item chosen in a menu that [`ContextMenu::choose`] showed.
#[derive(Debug)]
pub struct Chosen {
    offset: usize,
    at: Point,
    /// The popup menu the item was chosen in, which lasts until the item has run.
    popup: PopupMenu,
}

impl ContextMenu {
    /// The menu of `items`, as the shell makes it.
    ///
    /// # Errors
    ///
    /// When the shell can't make it.
    pub fn of(items: &ShellItems) -> Result<Self, CallError> {
        // SAFETY: a method of a live array, with no bind context and the id of a handler.
        unsafe { items.get().BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject) }
            .map(Self)
            .named("IShellItemArray::BindToHandler")
    }

    /// Runs `verb` as choosing it in the menu does, for `owner`. With `wait` it returns once the verb has done its
    /// work. A verb that shows a window needs a single-threaded apartment.
    ///
    /// # Errors
    ///
    /// When the menu has no such verb, or the verb fails.
    pub fn invoke(&self, owner: Option<Hwnd>, verb: &CStr, wait: bool) -> Result<(), CallError> {
        let popup = PopupMenu::new()?;
        // Some handlers set themselves up only when they fill a menu, even for a verb run by name. A menu they can't
        // fill shows as the verb's failure.
        // SAFETY: a method of the menu, given a live popup menu and numbers.
        let _ = unsafe { self.0.QueryContextMenu(popup.handle(), 0, FIRST, LAST, CMF_NORMAL) };
        let info = CMINVOKECOMMANDINFO {
            cbSize: size_u32::<CMINVOKECOMMANDINFO>(),
            // CMIC_MASK_NOASYNC, the same bit as SEE_MASK_NOASYNC.
            fMask: if wait { SEE_MASK_NOASYNC } else { 0 },
            hwnd: owner.map(Hwnd::get).unwrap_or_default(),
            lpVerb: PCSTR(verb.as_ptr().cast()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: a method of the menu, given `info`, whose verb is a NUL-terminated string that outlives the call.
        unsafe { self.0.InvokeCommand(&raw const info) }.named("IContextMenu::InvokeCommand")
    }

    /// Shows the menu, with `items`, at `at` in `owner`'s client area, and waits for a choice: `None` when the menu
    /// closed without one. While the menu is up, the shell gets `owner`'s messages for the submenus that fill
    /// themselves in as they open (Send to, Open with, apps' own), which works only for a window of this thread.
    ///
    /// # Errors
    ///
    /// When Windows can't make the menu, or the shell can't fill it.
    pub fn choose(&self, owner: Hwnd, at: Point, items: MenuItems) -> Result<Option<Chosen>, CallError> {
        let popup = PopupMenu::new()?;
        // SAFETY: a method of the menu, given a live popup menu and numbers.
        unsafe { self.0.QueryContextMenu(popup.handle(), 0, FIRST, LAST, items.0) }
            .ok()
            .named("IContextMenu::QueryContextMenu")?;
        // A point that can't be put on the screen is used as it is.
        let at = owner.client_to_screen(at).unwrap_or(at);
        OPEN.set(Some((self.0.cast().ok(), self.0.cast().ok())));
        // Without the subclass the menu still works, less its submenus that fill themselves in.
        let _ = subclass::add::<Forward>(owner);
        // SAFETY: a live popup menu and a window handle that Windows checks, with no rectangle to keep clear.
        let chosen = unsafe {
            TrackPopupMenuEx(
                popup.handle(),
                (TPM_RETURNCMD | TPM_RIGHTBUTTON).0,
                at.x,
                at.y,
                owner.get(),
                None,
            )
        }
        .0
        .cast_unsigned();
        subclass::remove::<Forward>(owner);
        OPEN.set(None);
        Ok((chosen >= FIRST).then(|| Chosen {
            offset: (chosen - FIRST) as usize,
            at,
            popup,
        }))
    }

    /// The chosen item's verb in lower case, the same in every language ("rename", "delete", "properties"…), when it
    /// has one.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "a verb is a name such as `open`, which is text"
    )]
    pub fn verb(&self, chosen: &Chosen) -> Option<String> {
        let mut name = [0u16; 128];
        // SAFETY: `name` is 128 UTF-16 units long and the call is told so (`GCS_VERBW` counts in those); the `PSTR`
        // cast is the parameter's type.
        unsafe {
            self.0.GetCommandString(
                chosen.offset,
                GCS_VERBW,
                None,
                PSTR(name.as_mut_ptr().cast::<u8>()),
                u32::try_from(name.len()).unwrap_or(u32::MAX),
            )
        }
        .ok()?;
        let len = name.iter().position(|&c| c == 0)?;
        (len > 0).then(|| String::from_utf16_lossy(&name[..len]).to_ascii_lowercase())
    }

    /// Runs the chosen item for `owner` as clicking it does, with Shift and Ctrl down as `shift` and `control` say.
    ///
    /// # Errors
    ///
    /// When the item fails.
    pub fn run(&self, owner: Hwnd, chosen: Chosen, shift: bool, control: bool) -> Result<(), CallError> {
        let Chosen { offset, at, popup } = chosen;
        let mut mask = CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE;
        if shift {
            mask |= CMIC_MASK_SHIFT_DOWN;
        }
        if control {
            mask |= CMIC_MASK_CONTROL_DOWN;
        }
        // The item by its offset, which the shell reads from the verb's place.
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_u32::<CMINVOKECOMMANDINFOEX>(),
            fMask: mask,
            hwnd: owner.get(),
            lpVerb: PCSTR(offset as *const u8),
            lpVerbW: PCWSTR(offset as *const u16),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: at.into(),
            ..Default::default()
        };
        // SAFETY: a method of the menu, given `info`, a local whose two verb fields hold the item's offset, as the call
        // reads a small number there. It is the `EX` form of the structure the call is declared with, which its size
        // and mask say.
        let ran = unsafe { self.0.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>()) }
            .named("IContextMenu::InvokeCommand");
        drop(popup);
        ran
    }
}

/// The subclass on the window a menu is open for, which hands the shell the window's messages for submenus that
/// fill themselves in (Send to, Open with, an app's own, with icons).
struct Forward;

impl Subclass for Forward {
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        let (msg, wparam, lparam) = (message.id(), WPARAM(message.wparam()), LPARAM(message.lparam()));
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            let handled = OPEN.with_borrow(|open| {
                let (third, second) = open.as_ref()?;
                if let Some(menu) = third {
                    let mut result = LRESULT(0);
                    // SAFETY: the menu is the live one `choose` keeps in `OPEN`, on this thread, while its popup is
                    // up. The message is the one Windows gave the subclass, which is still handling it, and `result`
                    // is a local the call writes.
                    return unsafe { menu.HandleMenuMsg2(msg, wparam, lparam, Some(&raw mut result)) }
                        .ok()
                        .map(|()| result.0);
                }
                second.as_ref().and_then(|menu| {
                    // SAFETY: the menu is the live one `choose` keeps in `OPEN`, on this thread, while its popup is
                    // up, and the message is the one Windows gave the subclass, which is still handling it.
                    unsafe { menu.HandleMenuMsg(msg, wparam, lparam) }.ok().map(|()| 0)
                })
            });
            if let Some(result) = handled {
                return result;
            }
        }
        next.pass()
    }

    fn destroyed(_: Hwnd) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_combine_into_the_flags_the_shell_reads() {
        assert_eq!((MenuItems::NORMAL | MenuItems::RENAME).0, CMF_CANRENAME);
        assert_eq!(
            (MenuItems::RENAME | MenuItems::EXTENDED).0,
            CMF_CANRENAME | CMF_EXTENDEDVERBS
        );
        assert_eq!(MenuItems::NORMAL | MenuItems::NORMAL, MenuItems::NORMAL);
    }
}
