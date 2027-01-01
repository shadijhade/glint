//! Windows shell integration: copy, move, delete and rename through `IFileOperation` (Explorer's own
//! engine, so progress, conflicts, Recycle Bin and permission prompts behave exactly like Explorer),
//! opening files as a double-click there does, the file clipboard shared with Explorer, Properties,
//! Open with and the terminal.

use crate::host::Window;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::remote::smb::{self, Refusal};
use file_op::inner;
use glint_model::custom::{CustomCommand, Target};
use glint_model::paths::into_text;
use glint_win::shell::drag::DropEffect;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thread::ShellThread;

mod clipboard;
mod copy_small;
mod error;
mod file_op;
mod imp;
mod move_by_rename;
mod pasted;
pub mod progress;
mod restore;
#[cfg(test)]
mod tests;
pub(crate) mod thread;
mod without_streams;

pub use crate::avif::is_one as is_avif;
pub(crate) use clipboard::png_of;
pub use clipboard::{
    Clip, ClipboardFiles, ClipboardMode, clipboard_clear, clipboard_get_files, clipboard_kind, clipboard_paste_file,
    clipboard_paths, clipboard_set_files, clipboard_set_picture,
};
pub use error::{Error, WindowsError};
pub(crate) use file_op::inner::same_volume;
pub use file_op::{Back, Confirmation, Deleting, Done, FileOp, Mover, Performed, file_op};
pub(crate) use file_op::{recycle, transfer};
pub use imp::in_sta;
pub use imp::pictures::{Decoded, decoded, decoded_size};
pub(crate) use imp::{find_program, in_front, shell_item};
pub use restore::Taken;

pub(crate) fn owner(window: &Window) -> isize {
    window.hwnd().map_or(0, |h| h.0 as isize)
}

/// Runs `f` on the UI thread, which owns the window and has COM set up.
///
/// # Errors
///
/// When the window can't run it on the UI thread, or the thread ends before answering.
pub(crate) async fn on_main<T, F>(window: &Window, f: F) -> Result<T, Error>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    // Awaited, not waited for on a pool thread: a dialog on the UI thread (a drag, Windows' menu) can stay up long.
    let (tx, rx) = tokio::sync::oneshot::channel();
    window.run_on_main_thread(move || {
        let _ = tx.send(f());
    })?;
    Ok(rx.await?)
}

/// Explorer's Properties dialog for `paths`, one for all of them, from a thread that isn't the UI's: where a share doesn't
/// answer, Windows takes most of a minute to find the item. The thread lasts, as the dialog may go on using it.
///
/// # Errors
///
/// When Windows doesn't let Glint into a share that they are on, or can't show the dialog.
pub async fn show_properties(window: Window, paths: Vec<PathBuf>) -> Result<(), Error> {
    let owner = owner(&window);
    let (tell, told) = tokio::sync::oneshot::channel();
    ShellThread::give(Box::new(move |own| {
        let shown = own
            .map_err(Error::from)
            .and_then(|_| imp::show_properties(owner, paths));
        // Whoever asked may be gone.
        let _ = tell.send(shown);
    }));
    told.await?
}

/// `paths` as they are reached, once Windows is signed in to the shares that they are on and has found the first of each
/// there ([`smb::find`]). Can take most of a minute.
///
/// # Errors
///
/// When a server doesn't answer, or Windows doesn't let this account into a share.
pub(crate) fn reached(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, Refusal> {
    let mut found = HashSet::new();
    let reached = |path: PathBuf| {
        // A share, or a server on its own, is told by its path's text.
        let text = into_text(&path);
        let moved = match smb::place_of(&text) {
            Some(place) if found.insert(place.to_lowercase()) => smb::find(&text)?,
            Some(_) => smb::ensure(&text)?,
            None => None,
        };
        Ok(moved.map_or(path, PathBuf::from))
    };
    paths.into_iter().map(reached).collect()
}

/// [`reached`], for a call on the UI thread, which would stand still while Windows looks for what isn't there.
///
/// # Errors
///
/// As [`reached`].
pub(crate) async fn reach(paths: Vec<PathBuf>) -> Result<Vec<PathBuf>, Error> {
    Ok(spawn_blocking(move || reached(paths)).await??)
}

/// Opens a file as a double-click in File Explorer does: the shell's own default action, from a
/// thread with COM set up and the window as owner, so app-store apps, programs that ask for
/// administrator approval and shortcuts all open as they do there, and a type no app opens yet gets
/// Windows' app picker. A shortcut to a folder comes back as that folder, for the tab to open.
///
/// # Errors
///
/// When Windows can't open the file, or the task fails.
pub async fn open_item(window: Window, path: PathBuf) -> Result<Option<PathBuf>, Error> {
    let owner = owner(&window);
    spawn_blocking(move || imp::open_item(owner, path)).await?
}

/// Brings the open window of the program at `file`, or of the one it is a shortcut to, to the front, as a click on the
/// program's button on the taskbar does. False when there is none, or it can't come: the program is to be started then.
pub async fn show_running(file: PathBuf) -> bool {
    let shown = spawn_blocking(move || in_sta(move || imp::show_running(&file))).await;
    matches!(shown, Ok(Ok(true)))
}

/// Windows' "Open with" app picker.
///
/// # Errors
///
/// When the picker can't be shown, or the task fails.
pub async fn open_with(window: Window, path: PathBuf) -> Result<(), Error> {
    let owner = owner(&window);
    spawn_blocking(move || imp::open_with(owner, path)).await?
}

/// Runs a program or script as administrator, as File Explorer's "Run as administrator" does: Windows
/// asks for approval, and declining it is no error. It starts in the folder it's in.
///
/// # Errors
///
/// When Windows can't start the program, or the task fails.
pub async fn run_as_admin(window: Window, path: PathBuf) -> Result<(), Error> {
    let owner = owner(&window);
    spawn_blocking(move || imp::run_as_admin(owner, path)).await?
}

/// How a drag out of a window ended ([`start_drag`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragOutcome {
    /// The place it was dropped on copied the items.
    Copied,
    /// It moved them.
    Moved,
    /// It made shortcuts to them.
    Linked,
    /// Nothing the drag is told of: it was cancelled, or the place moved the items itself, as File Explorer does into
    /// a folder on the same drive.
    NoEffect,
    /// The button was up before the drag could start, so it never did.
    Released,
}

/// Drags files out of the window (into Explorer, a mail, a chat…) with the shell's own drag data,
/// as Explorer does. Must start while the mouse button is down; resolves once the drop or cancel
/// happens. `allowed` is what the place it is dropped on may do with the files: only
/// [`DropEffect::COPY`] for files extracted from an archive, which are copies anyway.
///
/// # Errors
///
/// When the UI thread can't be reached, or the drag can't start.
pub async fn start_drag(window: Window, paths: Vec<PathBuf>, allowed: DropEffect) -> Result<DragOutcome, Error> {
    let owner = owner(&window);
    on_main(&window, move || imp::start_drag(owner, &paths, allowed)).await?
}

/// Drops `files` on `target` as File Explorer does: a program, or a shortcut to one, opens them. From a thread that
/// lasts, as what takes them may go on using it.
///
/// # Errors
///
/// When an item isn't there any more, or `target` can't open the files.
pub async fn drop_on(target: PathBuf, files: Vec<PathBuf>) -> Result<(), Error> {
    let (tell, told) = tokio::sync::oneshot::channel();
    ShellThread::give(Box::new(move |own| {
        let dropped = own.map_err(Error::from).and_then(|_| imp::drop_on(&target, &files));
        // Whoever asked may be gone.
        let _ = tell.send(dropped);
    }));
    told.await?
}

/// Opens Windows Terminal in `path`, or a Command Prompt where Terminal isn't installed.
///
/// # Errors
///
/// When neither Terminal nor a Command Prompt can be started, or the task fails.
pub async fn open_terminal(path: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || imp::open_terminal(&path)).await?
}

/// Runs a command the person added to the right-click menus on what they chose it for. Whatever it starts is left
/// running.
///
/// # Errors
///
/// When there are too many items for it, its program can't be found or started, or the task fails.
pub async fn run_custom_command(command: CustomCommand, targets: Arc<[Target]>) -> Result<(), Error> {
    spawn_blocking(move || imp::run_custom_command(&command, &targets, None)).await?
}

/// [`run_custom_command`] for a command of the plugin in the folder at `plugin`.
///
/// # Errors
///
/// As [`run_custom_command`].
pub(crate) fn run_plugin_command(command: &CustomCommand, targets: &[Target], plugin: &Path) -> Result<(), Error> {
    imp::run_custom_command(command, targets, Some(plugin))
}

/// Opens the native Windows 11 Share flyout (Nearby Sharing, Phone Link, Outlook, Teams…) for `paths`.
///
/// # Errors
///
/// When a share that the items are on or the UI thread can't be reached, or the flyout can't be shown.
pub async fn windows_share(window: Window, paths: Vec<PathBuf>) -> Result<(), Error> {
    let owner = owner(&window);
    let paths = reach(paths).await?;
    on_main(&window, move || imp::windows_share(owner, &paths)).await?
}

/// Ejects a drive: a USB stick or hard disk made safe to remove, a mounted disc image, a disc. The other drives on a USB
/// hard disk go with it.
///
/// # Errors
///
/// When the drive can't be ejected, or the task fails.
pub async fn eject_drive(window: Window, path: PathBuf) -> Result<(), Error> {
    let owner = owner(&window);
    spawn_blocking(move || imp::eject_drive(owner, &path)).await?
}

/// Mounts a `.iso`, `.img`, `.vhd` or `.vhdx` image as a drive: the drive (`"F:\\"`), if one shows up.
///
/// # Errors
///
/// When the image can't be mounted, or the task fails.
pub async fn mount_disk_image(window: Window, path: PathBuf) -> Result<Option<String>, Error> {
    let owner = owner(&window);
    spawn_blocking(move || imp::mount_disk_image(owner, &path)).await?
}

/// Whether opening a disc or disk image mounts it (Windows' own Mount is its default app).
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn mounts_by_default(path: PathBuf) -> Result<bool, JoinError> {
    spawn_blocking(move || imp::mounts_by_default(&path)).await
}

/// Which way [`set_cloud_pin`] keeps cloud files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinState {
    /// Always keep on this device.
    Keep,
    /// Free up space (online only).
    Free,
    /// Back to automatic: kept until Windows frees up space.
    Auto,
}

/// Cloud files (OneDrive's, iCloud's, Dropbox's) kept as `state` says. Their app does it, told by their attributes.
///
/// # Errors
///
/// [`Error::CloudPin`] when a path's attributes can't be read or set, or when the task fails.
pub async fn set_cloud_pin(paths: Vec<PathBuf>, state: PinState) -> Result<(), Error> {
    spawn_blocking(move || imp::set_cloud_pin(&paths, state)).await?
}

/// Sets `path` as the Windows desktop wallpaper (`SPI_SETDESKWALLPAPER`).
///
/// # Errors
///
/// When Windows doesn't take the wallpaper, or the task fails.
pub async fn set_desktop_wallpaper(path: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || imp::set_desktop_wallpaper(&path)).await?
}

/// Which way [`rotate_image`] turns a picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuarterTurn {
    /// A quarter clockwise ("Rotate right").
    Clockwise,
    /// A quarter counterclockwise ("Rotate left").
    Counterclockwise,
}

/// Turns a picture a quarter, as `turn` says, in place (a JPEG by its EXIF orientation, losslessly).
///
/// # Errors
///
/// When the picture can't be opened, turned or written back, or the task fails.
pub async fn rotate_image(path: PathBuf, turn: QuarterTurn) -> Result<(), Error> {
    spawn_blocking(move || imp::rotate_image(&path, turn)).await?
}
