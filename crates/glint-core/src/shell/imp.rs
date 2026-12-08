//! The calls into Windows behind this module's operations.

pub(super) mod clipboard;
mod cloud;
mod copy_engine;
pub(super) mod drag;
mod drives;
mod open;
pub(super) mod pictures;
mod track;

use super::Error;
pub use clipboard::{clear_clipboard, clipboard_content, clipboard_files, set_clipboard_files};
pub use cloud::set_cloud_pin;
pub use copy_engine::file_op;
pub use drag::start_drag;
pub use drives::{eject_drive, mount_disk_image, mounts_by_default};
use glint_model::num::size_u32;
pub use open::{open_item, open_terminal, open_with, run_as_admin, show_properties, windows_share};
pub use pictures::{rotate_image, set_desktop_wallpaper};
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize, IBindCtx,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SEE_MASK_NOASYNC, SHCreateShellItemArrayFromIDLists};
use windows::core::HSTRING;

fn hwnd(owner: isize) -> HWND {
    HWND(owner as *mut _)
}

/// Runs `f` on a fresh single-threaded COM apartment, which the shell's dialogs need.
///
/// # Errors
///
/// When COM can't be initialized on the thread, or `f` panics.
pub fn in_sta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    // SAFETY: COM is initialized on this new thread and, once that has succeeded, uninitialized on it after `f`,
    // which is all else the thread does.
    crate::named_thread("shell-sta", move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = f();
        CoUninitialize();
        Ok(result)
    })
    .join()
    .map_err(|_| Error::Panicked)?
}

/// Runs one of the shell's own verbs on `paths` (in one folder) as their right-click menu does:
/// Share and Eject aren't in the registry, so `ShellExecute` can't find them. With `wait`, it returns
/// once the verb has done its work.
///
/// # Safety
/// Must be called on a thread where COM is initialized, in a single-threaded apartment when the verb shows a
/// window; `owner` must be zero or a window handle.
///
/// # Errors
///
/// When the items or the verb can't be found, or the verb fails.
unsafe fn context_verb(owner: isize, paths: &[PathBuf], verb: &std::ffi::CStr, wait: bool) -> Result<(), Error> {
    // SAFETY: COM calls on this thread's apartment; the ID lists made here are freed before this returns, and
    // `verb` is NUL-terminated.
    unsafe {
        use windows::Win32::UI::Shell::{BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu};
        use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL};
        use windows::core::PCSTR;

        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .collect();
        let result = (|| -> Result<(), Error> {
            if pidls.is_empty() || pidls.iter().any(|p| p.is_null()) {
                return Err(Error::ItemsNotFound);
            }
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p.cast_const()).collect();
            let menu: IContextMenu = SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject))?;
            let popup = CreatePopupMenu()?;
            let _ = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL);
            let info = CMINVOKECOMMANDINFO {
                cbSize: size_u32::<CMINVOKECOMMANDINFO>(),
                // CMIC_MASK_NOASYNC, the same bit as SEE_MASK_NOASYNC.
                fMask: if wait { SEE_MASK_NOASYNC } else { 0 },
                hwnd: hwnd(owner),
                lpVerb: PCSTR(verb.as_ptr().cast()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let invoked = menu.InvokeCommand(&raw const info);
            let _ = DestroyMenu(popup);
            Ok(invoked?)
        })();
        for pidl in pidls {
            if !pidl.is_null() {
                ILFree(Some(pidl.cast_const()));
            }
        }
        result
    }
}
