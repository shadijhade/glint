//! Items opened as File Explorer opens them, with a picked app, or as administrator. Also an item's Properties and
//! Share windows, and a terminal in a folder.

use super::super::{Error, reached};
use super::{context_verb, in_sta};
use glint_model::custom::for_terminal;
use glint_model::cut::after_prefix;
use glint_model::paths::into_text;
use glint_win::shell::device::is_on_device;
use glint_win::shell::drag::DataObject;
use glint_win::shell::{ShellItems, Shortcut, open};
use glint_win::window::Hwnd;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, ERROR_PATH_NOT_FOUND,
};

/// Shows the Properties dialog of `paths`, one for all of them, which may go on using the calling thread: one with a
/// single-threaded apartment that handles its messages and lasts.
///
/// # Errors
///
/// Why a share that they are on can't be opened, or that one of several is gone, or `Error::NoProperties` when Windows
/// can't show the dialog.
pub(crate) fn show_properties(owner: isize, paths: Vec<PathBuf>) -> Result<(), Error> {
    if paths.iter().any(|path| is_on_device(path)) {
        // Windows' extension for devices has a dialog of its own.
        return context_verb(owner, &paths, c"properties", false);
    }
    let paths = reached(paths)?;
    let shown = match paths.as_slice() {
        [path] => open::properties(Some(Hwnd::from_raw(owner)), path),
        several => open::shared_properties(&DataObject::of(&ShellItems::from_paths(several)?)?).is_ok(),
    };
    if shown { Ok(()) } else { Err(Error::NoProperties) }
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
    in_sta(move || match open::as_admin(Some(Hwnd::from_raw(owner)), &path) {
        // Declined at Windows' approval prompt.
        Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.into()),
        _ => Ok(()),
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

/// The process creation flag that gives a program a console of its own.
pub(super) const CREATE_NEW_CONSOLE: u32 = 0x10;

/// Opens Windows Terminal in `path`, or a Command Prompt where it isn't installed.
///
/// # Errors
///
/// When neither can be started.
pub(crate) fn open_terminal(path: &Path) -> Result<(), Error> {
    if in_wsl(path).iter_mut().any(|command| command.spawn().is_ok()) {
        return Ok(());
    }
    let mut terminal = Command::new("wt.exe");
    if terminal.arg("-d").arg(for_terminal(path.as_os_str())).spawn().is_ok() {
        return Ok(());
    }
    Command::new("cmd.exe")
        .current_dir(path)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(Error::Terminal)
}

/// The commands that open a terminal at a WSL2 path (`\\wsl.localhost\Ubuntu\...`) in its Linux distribution, in the
/// order they are tried; none for any other path.
fn in_wsl(path: &Path) -> Vec<Command> {
    // The prefix and the distribution's name are read from the text. The path itself goes to the commands.
    let text = into_text(path);
    let rest = after_prefix(&text, r"\\wsl.localhost\").or_else(|| after_prefix(&text, r"\\wsl$\"));
    let distro = rest.and_then(|rest| rest.split('\\').next()).unwrap_or_default();
    if distro.is_empty() {
        return Vec::new();
    }
    let mut terminal = Command::new("wt.exe");
    terminal
        .arg("-d")
        .arg(for_terminal(path.as_os_str()))
        .args(["wsl.exe", "-d", distro]);
    let mut console = Command::new("wsl.exe");
    console
        .args(["-d", distro, "--cd"])
        .arg(path)
        .creation_flags(CREATE_NEW_CONSOLE);
    vec![terminal, console]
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

#[cfg(test)]
mod tests {
    use super::in_wsl;
    use std::ffi::OsStr;
    use std::path::Path;

    #[test]
    fn a_wsl_folder_reaches_its_terminal_with_every_unit_of_its_path() {
        let home = Path::new(r"\\wsl.localhost\Ubuntu\home");
        let path = home.join(crate::testing::name_with("a;b", 0xD800, "c"));
        let commands = in_wsl(&path);
        let args: Vec<Vec<&OsStr>> = commands.iter().map(|c| c.get_args().collect()).collect();
        let [d, cd, wsl, ubuntu] = ["-d", "--cd", "wsl.exe", "Ubuntu"].map(OsStr::new);
        // Windows Terminal would end its command at the semicolon.
        let in_terminal = home.join(crate::testing::name_with(r"a\;b", 0xD800, "c"));
        assert_eq!(
            args,
            [
                vec![d, in_terminal.as_os_str(), wsl, d, ubuntu],
                vec![d, ubuntu, cd, path.as_os_str()]
            ]
        );
        assert!(in_wsl(Path::new(r"C:\Users")).is_empty());
    }
}
