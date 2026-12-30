//! Windows' New menu: the kinds of file File Explorer offers to make in a folder (Word, Excel and
//! PowerPoint documents, a zip, Google Drive's documents…), as the PC's apps registered them under a
//! `ShellNew` key, and making one as File Explorer does: a copy of the app's template, an empty file,
//! the bytes the app gave, or the app's own command. Kinds a COM handler makes (shortcuts, libraries)
//! are left out, and so are folders and text documents, which Glint makes itself.

use crate::fsx::{self, expand_vars};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use crate::shell::{self, WindowsError};
use glint_model::english;
use std::io;

/// Why the kinds couldn't be listed, or a new file couldn't be made.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The kind's entry has gone from the registry since the menu listed it.
    #[error("{}", said(english!("Windows doesn't make this kind of file any more."), &[]))]
    NoSuchKind,
    /// The app that makes this kind couldn't be started.
    #[error("{}", said(english!("Its app didn't start: {error}"), &[("error", &.0.to_string())]))]
    StartApp(WindowsError),
    /// The folder couldn't be used, or the file couldn't be made in it.
    #[error(transparent)]
    File(#[from] fsx::Error),
    /// A shell call failed.
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// A file couldn't be made.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A kind of file the New menu makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKind {
    /// Its extension with the dot (".docx"): what `new_file` is asked for.
    pub ext: String,
    /// What the menu says: "Microsoft Word Document".
    pub name: String,
    /// Its icon as File Explorer shows it.
    pub icon: Option<std::sync::Arc<crate::thumbs::Pixels>>,
    /// Its app makes it (with a command of its own), and may open a window to: not renamed right away.
    pub by_app: bool,
}

/// The kinds File Explorer's New menu has on this PC, in its order.
///
/// # Errors
///
/// When the shell's New menu can't be read, or the task fails.
pub async fn new_kinds() -> Result<Vec<NewKind>, Error> {
    Ok(spawn_blocking(|| shell::in_sta(imp::kinds)).await??)
}

/// The kind with extension `ext`, without its icon, whether [`new_kinds`] lists it or not. None for one that [`new_file`]
/// can't make.
pub(crate) fn kind(ext: &str) -> Option<NewKind> {
    imp::kind(ext)
}

/// Makes a file of the kind with extension `ext` in `folder`, named as File Explorer names it ("New
/// Microsoft Word Document.docx", numbered when that's taken): its path. One its app makes is waited
/// for a few seconds: None when it hasn't appeared by then.
///
/// # Errors
///
/// Any error from making the file: see `make`, or from the task that runs it.
pub async fn new_file(folder: String, ext: String) -> Result<Option<String>, Error> {
    spawn_blocking(move || imp::make(&folder, &ext)).await?
}

/// "&Shortcut" → "Shortcut": a menu's text without its access key.
fn without_access_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A command with `%1` (or `%L`) as the new file's path, as File Explorer runs it.
fn with_path(command: &str, path: &str) -> String {
    let command = expand_vars(command);
    if command.contains("%1") || command.contains("%L") || command.contains("%l") {
        command.replace("%1", path).replace("%L", path).replace("%l", path)
    } else {
        format!("{command} \"{path}\"")
    }
}

mod imp {
    use super::{Error, NewKind, with_path, without_access_key};
    use crate::fsx;
    use crate::thumbs::Pixels;
    use glint_model::paths::into_text;
    use glint_win::icon::Icon;
    use glint_win::process::start_in;
    use glint_win::registry;
    use glint_win::shell::{KnownFolder, associations, indirect_string};
    use std::collections::HashSet;
    use std::ffi::{OsStr, OsString};
    use std::io::Write;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Registry::REG_BINARY;
    use windows_registry::{CLASSES_ROOT, CURRENT_USER, Key};

    /// What File Explorer keeps of its New menu after reading every file type, in its order.
    const EXPLORER_LIST: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Discardable\PostSetup\ShellNew";

    fn utf16(data: &[u8]) -> Vec<u16> {
        data.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect()
    }

    /// A registry string's units, up to its first NUL.
    fn wide(data: &[u8]) -> OsString {
        let units = utf16(data);
        OsString::from_wide(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())])
    }

    /// A registry string as text: a `ProgID`, a command, a menu's words or a new file's contents.
    fn text(data: &[u8]) -> String {
        into_text(wide(data))
    }

    fn string(root: &Key, key: &str, name: &str) -> Option<String> {
        registry::get_expanded(root, key, name).map(|value| text(&value.data))
    }

    fn exists(root: &Key, key: &str) -> bool {
        root.open(key).is_ok()
    }

    /// A string such as "@shell32.dll,-30397" as it reads ("New shortcut"); plain text as it is.
    fn indirect(text: &str) -> Option<String> {
        if !text.starts_with('@') {
            return Some(text.to_string());
        }
        indirect_string(text).ok()
    }

    /// Where a file type's New menu entry is: under the type its extension names (`.docx\Word.Document.12\ShellNew`),
    /// or the extension's own.
    fn shell_new(classes: &Key, ext: &str) -> Option<String> {
        let progid = string(classes, ext, "").filter(|p| !p.is_empty() && !p.contains('\\'));
        progid
            .map(|p| format!(r"{ext}\{p}\ShellNew"))
            .into_iter()
            .chain([format!(r"{ext}\ShellNew")])
            .find(|key| exists(classes, key))
    }

    /// The extensions File Explorer's New menu lists: its own list, or (before File Explorer has made
    /// one) every file type with a `ShellNew` key.
    fn listed() -> Vec<String> {
        if let Some(value) = registry::get_expanded(CURRENT_USER, EXPLORER_LIST, "Classes") {
            let names: Vec<String> = utf16(&value.data)
                .split(|&u| u == 0)
                .filter(|s| !s.is_empty())
                // Extensions name registry keys, which are text here.
                .map(|name| into_text(OsString::from_wide(name)))
                .collect();
            if !names.is_empty() {
                return names;
            }
        }
        CLASSES_ROOT
            .keys()
            .into_iter()
            .flatten()
            .filter(|ext| ext.starts_with('.') && shell_new(CLASSES_ROOT, ext).is_some())
            .collect()
    }

    /// How a kind is made.
    enum How {
        Empty,
        Copy(PathBuf),
        Bytes(Vec<u8>),
        Run(String),
    }

    struct Entry {
        name: String,
        /// The new file's name, without its extension: "New Microsoft Word Document".
        item: String,
        how: How,
    }

    /// A template named in a `ShellNew` key: as it is when it's a full path, else in this account's
    /// Templates folder, all accounts', or Windows' `ShellNew` folder.
    fn template(file: &OsStr) -> Option<PathBuf> {
        let named = Path::new(file);
        if named.is_absolute() {
            return named.is_file().then(|| named.to_path_buf());
        }
        let known = |folder: KnownFolder| folder.path().ok();
        let windows = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("ShellNew"));
        [
            known(KnownFolder::Templates),
            known(KnownFolder::CommonTemplates),
            windows,
        ]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(named))
        .find(|p| p.is_file())
    }

    /// What a file type's `ShellNew` key says; None for a kind a COM handler makes, or one whose template is gone.
    fn entry(ext: &str) -> Option<Entry> {
        entry_in(CLASSES_ROOT, ext)
    }

    /// [`entry`], with `classes` for `HKEY_CLASSES_ROOT`.
    fn entry_in(classes: &Key, ext: &str) -> Option<Entry> {
        let key = shell_new(classes, ext)?;
        let get = |name: &str| registry::get_expanded(classes, &key, name);
        if get("Handler").is_some() {
            return None;
        }
        let how = if let Some(command) = string(classes, &key, "Command").filter(|c| !c.trim().is_empty()) {
            How::Run(command)
        } else if let Some(registry::Value { kind, data }) = get("Data") {
            How::Bytes(if kind == REG_BINARY {
                data
            } else {
                text(&data).into_bytes()
            })
        } else if let Some(file) = get("FileName").map(|value| wide(&value.data)).filter(|f| !f.is_empty()) {
            How::Copy(template(&file)?)
        } else if get("NullFile").is_some() {
            How::Empty
        } else {
            return None;
        };
        let read = |name: &str| {
            string(classes, &key, name)
                .and_then(|t| indirect(&t))
                .map(|t| without_access_key(&t))
                .filter(|t| !t.trim().is_empty())
        };
        let friendly = associations::type_name(OsStr::new(ext));
        let name = read("MenuText").or_else(|| friendly.clone())?;
        let item = read("ItemName").or_else(|| friendly.map(|f| format!("New {f}")))?;
        Some(Entry { name, item, how })
    }

    /// A file type's icon, as File Explorer shows it.
    fn icon(ext: &str) -> Option<Arc<Pixels>> {
        let pixels = Icon::of_file_type(OsStr::new(ext))?.pixels()?;
        Some(Arc::new(Pixels {
            width: u32::try_from(pixels.width).ok()?,
            height: u32::try_from(pixels.height).ok()?,
            bgra: pixels.bgra,
        }))
    }

    pub(super) fn kind(ext: &str) -> Option<NewKind> {
        let Entry { name, how, .. } = entry(ext)?;
        Some(NewKind {
            ext: ext.to_owned(),
            name,
            icon: None,
            by_app: matches!(how, How::Run(_)),
        })
    }

    pub(super) fn kinds() -> Vec<NewKind> {
        let mut names = HashSet::new();
        listed()
            .into_iter()
            .filter(|ext| ext.starts_with('.') && !ext.eq_ignore_ascii_case(".txt"))
            .filter_map(|ext| {
                let kind = kind(&ext)?;
                // Two types of one app's (Access's .accdb and .mdb) can share a name: the first is kept.
                names.insert(kind.name.to_lowercase()).then(|| NewKind {
                    icon: icon(&ext),
                    ..kind
                })
            })
            .collect()
    }

    /// Makes the file of the kind with extension `ext` in `folder`.
    ///
    /// # Errors
    ///
    /// When no kind has the extension, `folder` is a read-only archive or the name is invalid, no free name is left,
    /// or the file can't be made.
    pub(super) fn make(folder: &str, ext: &str) -> Result<Option<String>, Error> {
        let entry = entry(ext).ok_or(Error::NoSuchKind)?;
        if crate::archive::is_read_only(folder) {
            return Err(fsx::Error::ReadOnlyArchive.into());
        }
        let name = format!("{}{ext}", entry.item.trim());
        if name.contains(['\\', '/', ':']) {
            return Err(fsx::Error::BadName.into());
        }
        match entry.how {
            How::Empty => Ok(Some(fsx::create_numbered(folder, &name, fsx::NewItem::File)?)),
            How::Copy(template) => written(folder, &name, |file| {
                std::io::copy(&mut std::fs::File::open(&template)?, file).map(|_| ())
            }),
            How::Bytes(bytes) => written(folder, &name, |file| file.write_all(&bytes)),
            How::Run(command) => {
                let path = (1..10_000)
                    .map(|n| Path::new(folder).join(fsx::numbered(&name, fsx::NewItem::File, n)))
                    .find(|p| !p.exists())
                    .ok_or(fsx::Error::NoFreeName)?;
                // A command line is text, and the path is made of text.
                let path = into_text(path);
                run(&with_path(&command, &path), folder)?;
                // Its app makes it, in its own time.
                let until = Instant::now() + Duration::from_secs(4);
                while Instant::now() < until {
                    if Path::new(&path).exists() {
                        return Ok(Some(path));
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Ok(None)
            }
        }
    }

    /// A new file named `name` in `folder` (numbered when that's taken), filled by `fill`: its path. It
    /// goes again if filling it fails.
    ///
    /// # Errors
    ///
    /// When no free name is left or the file can't be made or filled.
    fn written(
        folder: &str,
        name: &str,
        fill: impl Fn(&mut std::fs::File) -> std::io::Result<()>,
    ) -> Result<Option<String>, Error> {
        for n in 1..10_000 {
            let path = Path::new(folder).join(fsx::numbered(name, fsx::NewItem::File, n));
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut created) => {
                    let filled = fill(&mut created);
                    drop(created);
                    return match filled {
                        // Made of text, so the text loses nothing.
                        Ok(()) => Ok(Some(into_text(path))),
                        Err(e) => {
                            fsx::tidy(std::fs::remove_file(&path));
                            Err(e.into())
                        }
                    };
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        Err(fsx::Error::NoFreeName.into())
    }

    /// Runs a command line as File Explorer would, in `folder`, without waiting for it.
    ///
    /// # Errors
    ///
    /// When the command can't be started.
    fn run(command: &str, folder: &str) -> Result<(), Error> {
        start_in(OsStr::new(command), Path::new(folder)).map_err(|e| Error::StartApp(e.into()))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::System::Registry::REG_SZ;

        #[test]
        fn a_template_named_with_an_unpaired_surrogate_is_found_whole() {
            let dir = std::env::temp_dir().join(format!("glint-newmenu-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let template = dir.join(crate::testing::name_with("t", 0xD800, ".glintnew"));
            std::fs::write(&template, "from the template").unwrap();
            let base = format!(r"Software\GlintNewMenuTest-{}", std::process::id());
            let key = format!(r"{base}\.glintnew\ShellNew");
            registry::set_string(&key, "MenuText", "Glint test").unwrap();
            let data = template
                .as_os_str()
                .encode_wide()
                .chain([0])
                .flat_map(u16::to_le_bytes)
                .collect();
            registry::set(&key, "FileName", &registry::Value { kind: REG_SZ, data }).unwrap();
            let how = CURRENT_USER
                .open(&base)
                .ok()
                .and_then(|classes| entry_in(&classes, ".glintnew"))
                .map(|entry| entry.how);
            registry::delete_tree(&base).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
            assert!(matches!(how, Some(How::Copy(ref found)) if *found == template));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_menus_and_commands_as_explorer_does() {
        assert_eq!(without_access_key("&Shortcut"), "Shortcut");
        assert_eq!(without_access_key("Fish && &Chips"), "Fish & Chips");
        let root = std::env::var("SystemRoot").expect("SystemRoot is set");
        assert_eq!(
            expand_vars(r"%SystemRoot%\app.exe %1 %NOT_SET_HERE%"),
            format!(r"{root}\app.exe %1 %NOT_SET_HERE%")
        );
        assert_eq!(
            with_path(r#""%SystemRoot%\a.exe" --new="%1""#, r"D:\x\New.gdoc"),
            format!(r#""{root}\a.exe" --new="D:\x\New.gdoc""#)
        );
        assert_eq!(
            with_path("app.exe /new", r"D:\x\New.db"),
            r#"app.exe /new "D:\x\New.db""#
        );
    }

    #[test]
    #[ignore = "reads this PC's registry"]
    fn lists_this_pcs_kinds() {
        let kinds = shell::in_sta(imp::kinds).unwrap();
        for kind in &kinds {
            println!(
                "{} {} {} icon {}",
                kind.ext,
                kind.name,
                kind.by_app,
                kind.icon.as_ref().map_or(0, |i| i.bgra.len())
            );
        }
        assert!(kinds.iter().all(|k| k.ext.starts_with('.') && !k.name.is_empty()));
    }

    /// Why a new file of a kind couldn't be made is said in the interface's language; Windows' words go in as Windows
    /// gives them.
    #[test]
    fn why_a_new_file_was_not_made_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::NoSuchKind,
                Error::StartApp(WindowsError {
                    code: windows::Win32::Foundation::E_FAIL,
                    message: "Unspecified error".into(),
                }),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[1].contains("Unspecified error"), "{}", said[1]);
    }
}
