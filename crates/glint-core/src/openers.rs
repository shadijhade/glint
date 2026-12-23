//! Open in…: the code editors and terminals found on this PC (VS Code, Cursor, Zed, Antigravity, Windows
//! Terminal, WezTerm, and yazi, which runs in a terminal), each where its installer puts it or on the
//! PATH; and opening a folder or a file in one, the way it takes one.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use glint_model::custom::for_terminal;
use glint_model::english;
use glint_model::paths::into_text;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long discovered editors/terminals stay cached before rescanning PATH.
const CACHE_FOR: Duration = Duration::from_secs(60);

/// The editors and terminals found last, and when.
type Found = Option<(Instant, Vec<Opener>)>;

/// Process-wide, as every menu and the palette ask for the same list.
static CACHED: LazyLock<Mutex<Found>> = LazyLock::new(|| Mutex::new(None));

/// An editor or terminal found on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opener {
    /// The program's identifier, such as "vscode".
    pub id: &'static str,
    /// The program's name as the menu shows it.
    pub name: &'static str,
    /// A terminal (or a program that runs in one): it opens folders, a file's folder for a file.
    pub terminal: bool,
    /// The path of the program's exe.
    pub path: String,
}

/// What Glint looks for: an id, a name, whether it's a terminal, where installers put its program
/// (below %LOCALAPPDATA% or %`ProgramFiles`%), and its file name on the PATH ("" for none).
const KNOWN: &[(&str, &str, bool, &[&str], &str)] = &[
    (
        "vscode",
        "VS Code",
        false,
        &[
            r"%LOCALAPPDATA%\Programs\Microsoft VS Code\Code.exe",
            r"%ProgramFiles%\Microsoft VS Code\Code.exe",
        ],
        "",
    ),
    (
        "cursor",
        "Cursor",
        false,
        &[
            r"%LOCALAPPDATA%\Programs\cursor\Cursor.exe",
            r"%ProgramFiles%\Cursor\Cursor.exe",
        ],
        "",
    ),
    (
        "zed",
        "Zed",
        false,
        &[r"%LOCALAPPDATA%\Programs\Zed\Zed.exe", r"%ProgramFiles%\Zed\Zed.exe"],
        "zed.exe",
    ),
    (
        "antigravity",
        "Antigravity",
        false,
        &[
            r"%LOCALAPPDATA%\Programs\Antigravity IDE\Antigravity IDE.exe",
            r"%LOCALAPPDATA%\Programs\antigravity\Antigravity.exe",
        ],
        "",
    ),
    (
        "wt",
        "Windows Terminal",
        true,
        &[r"%LOCALAPPDATA%\Microsoft\WindowsApps\wt.exe"],
        "wt.exe",
    ),
    (
        "wezterm",
        "WezTerm",
        true,
        &[
            r"%ProgramFiles%\WezTerm\wezterm-gui.exe",
            r"%LOCALAPPDATA%\Programs\WezTerm\wezterm-gui.exe",
        ],
        "wezterm-gui.exe",
    ),
    (
        "yazi",
        "yazi",
        true,
        &[r"%LOCALAPPDATA%\Microsoft\WinGet\Links\yazi.exe"],
        "yazi.exe",
    ),
];

/// `%NAME%` in `path` as this account has it, or None when it isn't set.
fn expand(path: &str) -> Option<PathBuf> {
    let (name, rest) = path.strip_prefix('%')?.split_once('%')?;
    Some(PathBuf::from(std::env::var_os(name)?).join(rest.trim_start_matches('\\')))
}

/// The PATH entries that can be searched: only absolute ones. A relative entry (".", an empty one) would be
/// searched from wherever the app was started.
fn searchable(dirs: &[PathBuf]) -> impl Iterator<Item = &PathBuf> {
    dirs.iter().filter(|dir| dir.is_absolute())
}

/// Where a program is: one of `places`, else `exe` in one of `path_dirs`.
fn find_in(places: &[&str], exe: &str, path_dirs: &[PathBuf]) -> Option<PathBuf> {
    places
        .iter()
        .filter_map(|p| expand(p))
        .chain(
            searchable(path_dirs)
                .filter(|_| !exe.is_empty())
                .map(|dir| dir.join(exe)),
        )
        .find(|p| p.is_file())
}

/// Where a program is: one of `places`, else `exe` in a folder on the PATH.
fn find(places: &[&str], exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = if exe.is_empty() {
        Vec::new()
    } else {
        std::env::split_paths(&path).collect()
    };
    find_in(places, exe, &dirs)
}

/// The editors and terminals on this PC (cached briefly so repeated menu / palette opens avoid rescanning PATH).
///
/// # Errors
///
/// When the task that looks for them fails.
pub async fn openers() -> Result<Vec<Opener>, JoinError> {
    if let Some((at, list)) = CACHED.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
        && at.elapsed() < CACHE_FOR
    {
        return Ok(list.clone());
    }
    spawn_blocking(|| {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path_dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
        let found: Vec<Opener> = KNOWN
            .iter()
            .filter_map(|&(id, name, terminal, places, exe)| {
                // The menus hold an opener's path as text.
                find_in(places, exe, &path_dirs).map(|p| Opener {
                    id,
                    name,
                    terminal,
                    path: into_text(p),
                })
            })
            .collect();
        *CACHED.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), found.clone()));
        found
    })
    .await
}

/// The first editor there is on this PC, for who has named none: the text editor of Windows when it has no other.
pub(crate) async fn editor() -> PathBuf {
    let found = openers().await.unwrap_or_default();
    let editor = found.into_iter().find(|opener| !opener.terminal);
    editor.map_or_else(|| "notepad.exe".into(), |editor| editor.path.into())
}

/// How `opener` (at `exe`) opens `path` (a folder when `dir`): the program and its arguments. A
/// terminal opens a file's folder; yazi runs in Windows Terminal when there is one.
fn command_for(id: &str, exe: &Path, path: &Path, dir: bool, terminal_at: Option<&Path>) -> (PathBuf, Vec<OsString>) {
    let folder = if dir { path } else { path.parent().unwrap_or(path) };
    let (path, folder) = (path.as_os_str(), folder.as_os_str());
    match id {
        "wt" => (exe.into(), vec!["-d".into(), for_terminal(folder)]),
        "wezterm" => (exe.into(), vec!["start".into(), "--cwd".into(), folder.into()]),
        "yazi" => match terminal_at {
            Some(wt) => {
                let [folder, yazi, path] = [folder, exe.as_os_str(), path].map(for_terminal);
                (wt.into(), vec!["-d".into(), folder, yazi, path])
            }
            None => (exe.into(), vec![path.into()]),
        },
        _ => (exe.into(), vec![path.into()]),
    }
}

/// Why something couldn't be opened in an editor or terminal.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The id names none of the programs Glint looks for.
    #[error("{}", said(english!("Glint doesn't know that program."), &[]))]
    Unknown,
    /// The program is no longer where it was found. Holds its name.
    #[error("{}", said(english!("{name} isn't installed anymore."), &[("name", *.0)]))]
    NotInstalled(&'static str),
    /// The program couldn't be started.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", *.name), ("error", &.error.to_string())]))]
    Start {
        /// The program's name.
        name: &'static str,
        /// Why Windows couldn't start it.
        error: io::Error,
    },
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Opens `path` (a folder or a file) in the editor or terminal `id`.
///
/// # Errors
///
/// When `id` is unknown, the program isn't installed or can't be started, or the task fails.
pub async fn open_in(id: String, path: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || {
        let &(_, name, _, places, exe) = KNOWN.iter().find(|k| k.0 == id).ok_or(Error::Unknown)?;
        let at = find(places, exe).ok_or(Error::NotInstalled(name))?;
        let dir = path.is_dir();
        let wt = if id == "yazi" {
            KNOWN
                .iter()
                .find(|k| k.0 == "wt")
                .and_then(|&(_, _, _, places, exe)| find(places, exe))
        } else {
            None
        };
        let (program, args) = command_for(&id, &at, &path, dir, wt.as_deref());
        let mut command = Command::new(program);
        command.args(args);
        // yazi on its own needs a console of its own.
        if id == "yazi" && wt.is_none() {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x10);
        }
        command.spawn().map(drop).map_err(|error| Error::Start { name, error })
    })
    .await?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_path_entry_is_not_searched() {
        // "." and an empty entry resolve against wherever the app was started from.
        let dirs = [PathBuf::from("."), PathBuf::from(""), PathBuf::from(r"C:\Windows")];
        assert_eq!(searchable(&dirs).collect::<Vec<_>>(), [&PathBuf::from(r"C:\Windows")]);
    }

    #[test]
    fn opens_each_the_way_it_takes_it() {
        let (wt, yazi, code) = (
            Path::new(r"C:\wt.exe"),
            Path::new(r"C:\yazi.exe"),
            Path::new(r"C:\Code.exe"),
        );
        let args = |id: &str, exe: &Path, path: &str, dir: bool, terminal: Option<&Path>| {
            command_for(id, exe, Path::new(path), dir, terminal).1
        };
        assert_eq!(
            args("vscode", code, r"C:\Projects\app", true, None),
            [r"C:\Projects\app"]
        );
        assert_eq!(
            args("vscode", code, r"C:\Projects\app\main.rs", false, None),
            [r"C:\Projects\app\main.rs"]
        );
        // A terminal opens a file's folder.
        assert_eq!(
            args("wt", wt, r"C:\Projects\app\main.rs", false, None),
            ["-d", r"C:\Projects\app"]
        );
        assert_eq!(
            args("wezterm", Path::new(r"C:\w.exe"), r"C:\Projects", true, None),
            ["start", "--cwd", r"C:\Projects"]
        );
        // Windows Terminal ended a command at the `;` of a name, and took the rest for another.
        assert_eq!(args("wt", wt, r"C:\a;b", true, None), ["-d", r"C:\a\;b"]);
        assert_eq!(
            args("yazi", yazi, r"C:\a;b\c;d.txt", false, Some(wt)),
            ["-d", r"C:\a\;b", r"C:\yazi.exe", r"C:\a\;b\c\;d.txt"]
        );
        assert_eq!(args("yazi", yazi, r"C:\a;b", true, None), [r"C:\a;b"]);
        // yazi in Windows Terminal when there is one, with the item it opens on.
        assert_eq!(
            command_for("yazi", yazi, Path::new(r"C:\Projects\a.txt"), false, Some(wt)),
            (
                PathBuf::from(r"C:\wt.exe"),
                ["-d", r"C:\Projects", r"C:\yazi.exe", r"C:\Projects\a.txt"]
                    .map(OsString::from)
                    .to_vec()
            )
        );
        assert_eq!(
            command_for("yazi", yazi, Path::new(r"C:\Projects"), true, None).0,
            PathBuf::from(r"C:\yazi.exe")
        );
    }

    #[test]
    fn a_program_opens_a_name_with_an_unpaired_surrogate_whole() {
        let dir = std::env::temp_dir().join(format!("glint-openers-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, folder) = crate::testing::surrogate_names(&dir);
        let inner = dir.join(&folder).join("main.rs");
        std::fs::write(&inner, "fn main() {}").unwrap();
        let (wt, code) = (Path::new(r"C:\wt.exe"), Path::new(r"C:\Code.exe"));
        let args = |id: &str, exe: &Path, path: &Path| command_for(id, exe, path, path.is_dir(), None).1;
        assert_eq!(
            args("vscode", code, &dir.join(&file)),
            [dir.join(&file).into_os_string()]
        );
        assert_eq!(
            args("wt", wt, &inner),
            [OsString::from("-d"), dir.join(&folder).into_os_string()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_programs_where_installers_put_them() {
        assert_eq!(expand(r"%NO_SUCH_VARIABLE_HERE%\x"), None);
        let windir = std::env::var("SystemRoot").unwrap();
        assert_eq!(
            expand(r"%SystemRoot%\System32"),
            Some(PathBuf::from(&windir).join("System32"))
        );
        assert!(find(&[r"%SystemRoot%\notepad.exe"], "").is_some());
        assert!(find(&[r"%SystemRoot%\no-such-program-here.exe"], "").is_none());
        // On the PATH, by its file name.
        assert!(find(&[], "cmd.exe").is_some() && find(&[], "").is_none());
    }

    /// Why an editor or a terminal didn't open something is said in the interface's language; the program's name
    /// and Windows' words go in as they are.
    #[test]
    fn why_a_program_did_not_open_it_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::Unknown,
                Error::NotInstalled("Visual Studio Code"),
                Error::Start {
                    name: "Visual Studio Code",
                    error: io::Error::other("Access is denied."),
                },
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("Visual Studio Code"), "{}", said[1]);
        assert!(said[2].contains("Access is denied."), "{}", said[2]);
    }
}
