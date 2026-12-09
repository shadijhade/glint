//! Items opened as File Explorer opens them, with a picked app, or as administrator. Also an item's Properties and
//! Share windows, and a terminal in a folder.

use super::super::Error;
use super::{context_verb, in_sta};
use glint_model::cut::after_prefix;
use glint_win::shell::{Shortcut, open};
use glint_win::window::Hwnd;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, ERROR_PATH_NOT_FOUND,
};

/// Shows the Properties dialog of `path`.
///
/// # Errors
///
/// `Error::NoProperties` when Windows can't show it.
pub(crate) fn show_properties(owner: isize, path: &str) -> Result<(), Error> {
    if open::properties(Some(Hwnd::from_raw(owner)), Path::new(path)) {
        Ok(())
    } else {
        Err(Error::NoProperties)
    }
}

/// Shows the app picker for `path`.
///
/// # Errors
///
/// When the thread for the dialog can't be made or the dialog fails.
pub(crate) fn open_with(owner: isize, path: PathBuf) -> Result<(), Error> {
    in_sta(move || pick_app(owner, &path))?
}

/// The app picker, which opens the file with what's picked (and can make it the default). It is a window, so it
/// needs a single-threaded apartment, such as `in_sta`'s thread.
///
/// # Errors
///
/// When Windows can't show the picker.
fn pick_app(owner: isize, path: &Path) -> Result<(), Error> {
    match open::with_picked_app(Some(Hwnd::from_raw(owner)), path) {
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.into()),
        _ => Ok(()),
    }
}

/// Opens `path` as a double-click in File Explorer does, and gives the folder of a shortcut to a folder.
///
/// # Errors
///
/// When the thread for it can't be made, or Windows can't open the file.
pub(crate) fn open_item(owner: isize, path: PathBuf) -> Result<Option<PathBuf>, Error> {
    // `in_sta`'s thread is a single-threaded apartment, as the shell's verbs and the app picker need.
    in_sta(move || {
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            && let Some(folder) = shortcut_folder(&path)
        {
            return Ok(Some(folder));
        }
        match open::by_default(Some(Hwnd::from_raw(owner)), &path) {
            Ok(()) => {
                // In Windows' recent items, as File Explorer puts what it opens (Windows leaves it out
                // when it's set not to keep them); not a copy Glint extracted or downloaded to open.
                if !crate::archive::extract::is_ours(&path) {
                    open::add_to_recent(&path);
                }
                Ok(None)
            }
            // Declined, such as an administrator approval.
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) if e.code() == ERROR_NO_ASSOCIATION.to_hresult() => pick_app(owner, &path).map(|()| None),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Err(Error::AccessDenied),
            Err(e)
                if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() || e.code() == ERROR_PATH_NOT_FOUND.to_hresult() =>
            {
                Err(Error::NotFound)
            }
            Err(e) => Err(e.into()),
        }
    })?
}

/// Runs `path` as administrator, from its own folder.
///
/// # Errors
///
/// When the thread for it can't be made, or Windows can't start it (declining the approval isn't an error).
pub(crate) fn run_as_admin(owner: isize, path: PathBuf) -> Result<(), Error> {
    in_sta(move || {
        let folder = path.parent().unwrap_or_else(|| Path::new(""));
        match open::as_admin(Some(Hwnd::from_raw(owner)), &path, folder) {
            // Declined at Windows' approval prompt.
            Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.into()),
            _ => Ok(()),
        }
    })?
}

/// Where a shortcut points, when that's a folder (not a file, nor a place such as This PC). COM must be initialized
/// on this thread.
fn shortcut_folder(path: &Path) -> Option<PathBuf> {
    let link = Shortcut::new().ok()?;
    link.load(path).ok()?;
    let target = PathBuf::from(link.target()?);
    (!target.as_os_str().is_empty() && crate::fsx::stat(&target).is_some_and(|e| e.dir)).then_some(target)
}

/// Opens Windows Terminal in `path`, or a Command Prompt where it isn't installed.
///
/// # Errors
///
/// When neither can be started.
pub(crate) fn open_terminal(path: &Path) -> Result<(), Error> {
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let text: &str = &path.to_string_lossy();
    // WSL2 path (`\\wsl.localhost\Ubuntu\...`): launch the Linux distribution directly at that folder.
    if let Some(rest) = after_prefix(text, r"\\wsl.localhost\").or_else(|| after_prefix(text, r"\\wsl$\")) {
        let distro = rest.split('\\').next().unwrap_or_default();
        if !distro.is_empty() {
            if Command::new("wt.exe")
                .args(["-d", text, "wsl.exe", "-d", distro])
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
            if Command::new("wsl.exe")
                .args(["-d", distro, "--cd", text])
                .creation_flags(CREATE_NEW_CONSOLE)
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
    }
    if Command::new("wt.exe").arg("-d").arg(path).spawn().is_ok() {
        return Ok(());
    }
    Command::new("cmd.exe")
        .current_dir(path)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(Error::Terminal)
}

/// Shows the Windows Share flyout for `paths`.
///
/// # Errors
///
/// When the Share verb can't be found or run.
pub(crate) fn windows_share(owner: isize, paths: &[PathBuf]) -> Result<(), Error> {
    // Share is asked for from the UI thread, a single-threaded apartment, as its window needs.
    context_verb(owner, paths, c"Windows.ModernShare", false)
}
