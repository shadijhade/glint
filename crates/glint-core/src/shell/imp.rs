//! The calls into Windows behind this module's operations.

pub(super) mod clipboard;
mod cloud;
mod command;
mod copy_engine;
pub(super) mod drag;
mod drives;
mod open;
pub(super) mod pictures;
mod running;

use super::Error;
pub(super) use clipboard::{
    clear_clipboard, clipboard_content, clipboard_files, clipboard_files_on_devices, clipboard_kind, clipboard_paths,
    set_clipboard_files,
};
pub(super) use cloud::set_cloud_pin;
pub(crate) use command::find_program;
pub(super) use command::run_custom_command;
pub(super) use copy_engine::{file_op, is_the_path, loose_name, parent_is};
pub(crate) use copy_engine::{in_front, item as shell_item};
pub(super) use drag::{drop_on, start_drag};
pub(super) use drives::{eject_drive, mount_disk_image, mounts_by_default};
use glint_win::com::Sta;
use glint_win::shell::{ContextMenu, ShellItems};
use glint_win::window::Hwnd;
pub(super) use open::{open_item, open_terminal, open_with, run_as_admin, show_properties, windows_share};
pub(super) use pictures::{Copied, rotate_image, set_desktop_wallpaper};
pub(super) use running::show_running;
use std::ffi::CStr;
use std::path::PathBuf;

/// Runs `f` on a fresh single-threaded COM apartment, which the shell's dialogs need.
///
/// # Errors
///
/// When COM can't be initialized on the thread, or `f` panics.
pub fn in_sta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    crate::named_thread("shell-sta", move || {
        let _apartment = Sta::enter()?;
        Ok(f())
    })
    .join()
    .map_err(|_| Error::Panicked)?
}

/// Runs one of the shell's own verbs on `paths` (in one folder) as their right-click menu does:
/// Share and Eject aren't in the registry, so `ShellExecute` can't find them. With `wait`, it returns
/// once the verb has done its work. A verb that shows a window needs a single-threaded apartment.
///
/// # Errors
///
/// When the items or the verb can't be found, or the verb fails.
fn context_verb(owner: isize, paths: &[PathBuf], verb: &CStr, wait: bool) -> Result<(), Error> {
    if paths.is_empty() {
        return Err(Error::ItemsNotFound);
    }
    let menu = ContextMenu::of(&ShellItems::from_paths(paths)?)?;
    Ok(menu.invoke(Some(Hwnd::from_raw(owner)), verb, wait)?)
}
