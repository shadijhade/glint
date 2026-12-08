//! The shell's right-click menu of items, and running one of its verbs.

use super::ShellItems;
use crate::abi::size_u32;
use crate::error::{CallError, Named};
use crate::menu::PopupMenu;
use crate::window::Hwnd;
use std::ffi::CStr;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu, SEE_MASK_NOASYNC};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCSTR;

/// The shell's right-click menu of items.
#[derive(Clone, Debug)]
pub struct ContextMenu(IContextMenu);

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
        let _ = unsafe { self.0.QueryContextMenu(popup.handle(), 0, 1, 0x7FFF, CMF_NORMAL) };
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
}
