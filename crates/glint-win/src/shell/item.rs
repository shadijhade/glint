//! Items in the shell's namespace, and their names.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use std::ffi::OsString;
use std::path::Path;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN};
use windows::core::HSTRING;

/// An item in the shell's namespace, such as a file, a folder or a drive.
#[derive(Clone, Debug)]
pub struct ShellItem(IShellItem);

impl ShellItem {
    /// The item at `path`.
    ///
    /// # Errors
    ///
    /// When Windows can't make an item of the path, as when nothing is there.
    pub fn from_path(path: &Path) -> Result<Self, CallError> {
        // SAFETY: the path lives until the call returns, and no bind context is passed.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>) }
            .map(Self)
            .named("SHCreateItemFromParsingName")
    }

    /// The item as windows-rs takes it.
    pub(crate) fn get(&self) -> &IShellItem {
        &self.0
    }
}

/// The name of kind `kind` that `item` has, with every unit of it, even an unpaired surrogate. `None` when the item has
/// no such name.
pub(crate) fn display_name(item: &IShellItem, kind: SIGDN) -> Option<OsString> {
    // SAFETY: a method of a live item. The name it gives is a string ending in a zero that `CoTaskMemAlloc` allocated
    // and hands over, which `CoTaskString` frees once.
    let name = unsafe { CoTaskString::new(item.GetDisplayName(kind).ok()?) };
    Some(name.to_os_string())
}
