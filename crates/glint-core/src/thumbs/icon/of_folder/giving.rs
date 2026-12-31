//! Giving one folder an icon, and taking it away again, as *Change Icon* in File Explorer does: the folder's `desktop.ini`
//! says which one it has. So File Explorer shows it too, and it goes wherever the folder goes.

use super::{icon_in, is_named_by_windows};
use crate::fsx::{Unreported, unreported, words};
use crate::{said, textenc};
use glint_model::english;
use glint_model::entries::attr::{DIRECTORY, HIDDEN, ONLINE_ONLY, READONLY, REPARSE_POINT, SYSTEM};
use glint_win::CallError;
use glint_win::files::{attributes, set_attributes};
use glint_win::shell::{item_changed, set_folder_icon};
use glint_win::volumes::NoDiskDialogs;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const INI: &str = "desktop.ini";
/// `FILE_ATTRIBUTE_NORMAL`: none of the others.
const NORMAL: u32 = 0x80;
/// The most bytes of a `desktop.ini` that are kept to be put back. It has a few lines.
const MOST: u64 = 1 << 20;
/// What marks a folder whose `desktop.ini` Windows reads.
const READ: u32 = READONLY | SYSTEM;

/// An icon: the file that it is in, and which one it is there, as Windows counts them: from 0 on, or below 0 by its ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file. It can have environment variables in it, and be a path from the folder.
    pub file: PathBuf,
    /// Which one.
    pub index: i32,
}

/// A folder that can be given an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// The one that it was given, if any.
    pub icon: Option<Place>,
}

/// Why a folder's icon couldn't be changed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The `desktop.ini` couldn't be read or written.
    #[error("{}", words(.0))]
    Disk(#[from] io::Error),
    /// Windows said that it couldn't.
    #[error("{}", .0.message())]
    Windows(#[from] CallError),
    /// Windows said that it did, and nothing was written. It is so in a folder that this account can't write to.
    #[error("{}", said(english!("Windows couldn't write it into the folder"), &[]))]
    NotWritten,
    /// Somebody else changed what the folder's `desktop.ini` says since.
    #[error("{}", said(english!("The folder's look was changed since"), &[]))]
    Changed,
}

/// A change of a folder's icon: what the folder said before, for it to be put back, and since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    folder: PathBuf,
    before: Look,
    since: Look,
}

impl Change {
    /// The folder.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }
}

/// What says how a folder looks.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Look {
    /// The bytes of its `desktop.ini`, and the file's attributes.
    ini: Option<(Arc<[u8]>, u32)>,
    /// Which of [`READ`] the folder has.
    marks: u32,
}

impl Look {
    /// What says how `folder` looks now.
    ///
    /// # Errors
    ///
    /// When it can't be read, or says far more than such a file does.
    fn of(folder: &Path) -> io::Result<Self> {
        let marks = attributes(folder)? & READ;
        let path = folder.join(INI);
        let file = match std::fs::File::open(&path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self { ini: None, marks }),
            Err(error) => return Err(error),
        };
        let mut bytes = Vec::new();
        file.take(MOST + 1).read_to_end(&mut bytes)?;
        if u64::try_from(bytes.len()).is_ok_and(|size| size > MOST) {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        let ini = Some((bytes.into(), attributes(&path)?));
        Ok(Self { ini, marks })
    }

    /// The text of the `desktop.ini`.
    fn text(&self) -> String {
        let bytes = self.ini.as_ref().map(|(bytes, _)| &**bytes).unwrap_or_default();
        textenc::decode(bytes, false).text
    }

    /// The icon that it says the folder has.
    fn icon(&self) -> Option<Place> {
        let text = self.text();
        let (file, index) = icon_in(&text)?;
        let file = file.into();
        Some(Place { file, index })
    }

    /// Whether the folder has `icon`, or none with `None`.
    fn has(&self, icon: Option<&Place>) -> bool {
        self.icon().as_ref() == icon && (icon.is_none() || self.marks != 0)
    }

    /// Gives `folder` this look.
    ///
    /// # Errors
    ///
    /// When the folder can't be written to.
    fn put(&self, folder: &Path) -> io::Result<()> {
        let path = folder.join(INI);
        // Windows doesn't write over a hidden file, or take a read-only one away.
        match set_attributes(&path, NORMAL) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        match &self.ini {
            Some((bytes, marks)) => {
                std::fs::write(&path, bytes)?;
                set_attributes(&path, *marks)?;
            }
            None => match std::fs::remove_file(&path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            },
        }
        let now = attributes(folder)?;
        set_attributes(folder, now & !READ | self.marks)
    }
}

/// What is known of the folder at `path`, when it can be given an icon. A drive, a link and a folder that is only online
/// can't, and Windows' own folders (Documents, Contacts…) keep theirs: without it File Explorer would show a plain folder
/// for good. Reads the disk.
#[must_use]
pub fn of(path: &Path) -> Option<Folder> {
    let _quiet = NoDiskDialogs::on_this_thread();
    path.parent()?;
    let marks = attributes(path).ok()?;
    if marks & DIRECTORY == 0 || marks & ONLINE_ONLY != 0 {
        return None;
    }
    if marks & REPARSE_POINT != 0 && std::fs::symlink_metadata(path).ok()?.is_symlink() {
        return None;
    }
    let is_online = attributes(&path.join(INI)).is_ok_and(|marks| marks & ONLINE_ONLY != 0);
    let look = if is_online { None } else { Look::of(path).ok() }?;
    let icon = look.icon().filter(|_| look.marks != 0);
    (!is_named_by_windows(&look.text())).then_some(Folder { icon })
}

/// Gives `folder` this icon, or with `None` the plain look. `None` comes back when that is what it had already. Reads and
/// writes the disk.
///
/// # Errors
///
/// When the folder can't be read or written to. It is put back as it was then, as far as that goes.
pub fn give(folder: &Path, icon: Option<&Place>) -> Result<Option<Change>, Error> {
    let _quiet = NoDiskDialogs::on_this_thread();
    let before = Look::of(folder)?;
    // An icon in the folder itself is found there when the folder has another name, or is on another PC.
    let icon = icon.map(|icon| Place {
        file: icon.file.strip_prefix(folder).unwrap_or(&icon.file).to_path_buf(),
        index: icon.index,
    });
    if before.has(icon.as_ref()) {
        return Ok(None);
    }
    let given = write(folder, &before, icon.as_ref()).and_then(|()| {
        let since = Look::of(folder)?;
        since.has(icon.as_ref()).then_some(since).ok_or(Error::NotWritten)
    });
    match given {
        Ok(since) => {
            // File Explorer looks again by itself some time.
            unreported(item_changed(folder), Unreported::Cosmetic);
            let folder = folder.to_path_buf();
            Ok(Some(Change { folder, before, since }))
        }
        Err(error) => {
            if Look::of(folder)? != before {
                before.put(folder)?;
            }
            Err(error)
        }
    }
}

/// Has Windows write into `folder`, which looks as `before` says, that it has this icon.
///
/// # Errors
///
/// When the folder can't be written to, as far as Windows says so.
fn write(folder: &Path, before: &Look, icon: Option<&Place>) -> Result<(), Error> {
    let is_utf16 = |bytes: &[u8]| bytes.starts_with(&[0xFF, 0xFE]);
    let is_in_any_script = before.ini.as_ref().is_some_and(|(bytes, _)| is_utf16(bytes));
    if icon.is_some_and(|icon| !icon.file.as_os_str().is_ascii()) && !is_in_any_script {
        // Windows writes in the PC's code page otherwise, which hasn't the letters of every script.
        let text = format!("\u{feff}{}", before.text());
        let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let ini = Some((bytes.into(), HIDDEN | SYSTEM));
        Look { ini, ..before.clone() }.put(folder)?;
    }
    Ok(set_folder_icon(folder, icon.map(|icon| (&*icon.file, icon.index)))?)
}

/// Takes `change` back, and gives what does it again.
///
/// # Errors
///
/// [`Error::Changed`] when the folder's `desktop.ini` says something else by now. Else when it can't be read or written.
pub fn take_back(change: Change) -> Result<Change, Error> {
    let _quiet = NoDiskDialogs::on_this_thread();
    let Change { folder, before, since } = change;
    let bytes = |look: &Look| look.ini.as_ref().map(|(bytes, _)| Arc::clone(bytes));
    if bytes(&Look::of(&folder)?) != bytes(&since) {
        return Err(Error::Changed);
    }
    before.put(&folder)?;
    unreported(item_changed(&folder), Unreported::Cosmetic);
    Ok(Change {
        folder,
        before: since,
        since: before,
    })
}

#[cfg(test)]
mod tests {
    use super::super::FolderIcon;
    use super::super::testing::{folder, mark, write};
    use super::*;
    use crate::archive::extract::testing::Scratch;

    fn place(file: impl Into<PathBuf>, index: i32) -> Place {
        let file = file.into();
        Place { file, index }
    }

    #[test]
    fn a_folder_gets_an_icon_and_is_a_plain_one_again() {
        let scratch = Scratch::new("folder-icon-giving");
        let at = scratch.join("Trip");
        std::fs::create_dir(&at).unwrap();
        assert_eq!(of(&at), Some(Folder { icon: None }));
        assert_eq!(give(&at, None).unwrap(), None, "it has none already");
        let red = place(r"%SystemRoot%\System32\shell32.dll", 3);
        let given = give(&at, Some(&red)).unwrap().expect("it has another look");
        assert_eq!(
            of(&at),
            Some(Folder {
                icon: Some(red.clone())
            })
        );
        assert!(FolderIcon::of(&at).unwrap().is_some(), "it is shown");
        assert_eq!(give(&at, Some(&red)).unwrap(), None, "it has that one already");
        // Undo, redo and undo.
        let again = take_back(given.clone()).unwrap();
        assert_eq!(of(&at), Some(Folder { icon: None }));
        assert!(!at.join(INI).exists());
        assert_eq!(attributes(&at).unwrap() & READ, 0);
        assert_eq!(take_back(again).unwrap(), given);
        assert_eq!(of(&at), Some(Folder { icon: Some(red) }));
        give(&at, None).unwrap().expect("it has another look");
        assert_eq!(of(&at), Some(Folder { icon: None }));
        assert_eq!(FolderIcon::of(&at).unwrap(), None);
    }

    #[test]
    fn what_else_the_file_says_stays() {
        let scratch = Scratch::new("folder-icon-rest");
        let at = scratch.join("Music");
        let lines = "InfoTip=Mine\r\nIconFile=old.ico\r\nIconIndex=0\r\n[ViewState]\r\nFolderType=Music";
        folder(&at, Some(lines));
        let before = std::fs::read(at.join(INI)).unwrap();
        let given = give(&at, Some(&place(r"C:\Icons\new.ico", 0))).unwrap().unwrap();
        let text = Look::of(&at).unwrap().text();
        assert!(
            text.contains("InfoTip=Mine") && text.contains("FolderType=Music"),
            "{text}"
        );
        assert_eq!(of(&at).unwrap().icon, Some(place(r"C:\Icons\new.ico", 0)));
        take_back(given).unwrap();
        assert_eq!(std::fs::read(at.join(INI)).unwrap(), before);
    }

    #[test]
    fn an_icon_can_have_a_name_in_any_script() {
        let scratch = Scratch::new("folder-icon-any-script");
        for lines in [None, Some("InfoTip=Mine")] {
            let at = scratch.join(if lines.is_some() { "with" } else { "without" });
            folder(&at, lines);
            let icon = place(r"C:\图标\أيقونة.ico", 0);
            let given = give(&at, Some(&icon)).unwrap().unwrap();
            assert_eq!(of(&at).unwrap().icon, Some(icon));
            assert_eq!(Look::of(&at).unwrap().text().contains("InfoTip=Mine"), lines.is_some());
            take_back(given).unwrap();
            assert_eq!(of(&at).unwrap().icon, None);
        }
    }

    /// A folder that is renamed, or goes to another PC, takes along the icon that is in it.
    #[test]
    fn an_icon_in_the_folder_is_named_from_there() {
        let scratch = Scratch::new("folder-icon-inside");
        let (at, moved) = (scratch.join("Trip"), scratch.join("Holiday"));
        std::fs::create_dir(&at).unwrap();
        give(&at, Some(&place(at.join("own.ico"), 0))).unwrap().unwrap();
        std::fs::rename(&at, &moved).unwrap();
        assert_eq!(of(&moved).unwrap().icon, Some(place("own.ico", 0)));
    }

    #[test]
    fn a_folder_that_was_changed_since_keeps_its_look() {
        let scratch = Scratch::new("folder-icon-since");
        let at = scratch.join("Trip");
        std::fs::create_dir(&at).unwrap();
        let first = give(&at, Some(&place(r"C:\Icons\a.ico", 0))).unwrap().unwrap();
        give(&at, Some(&place(r"C:\Icons\b.ico", 0))).unwrap().unwrap();
        assert!(matches!(take_back(first), Err(Error::Changed)));
        assert_eq!(of(&at).unwrap().icon, Some(place(r"C:\Icons\b.ico", 0)));
    }

    /// Windows says that it wrote the icon even when it wasn't let.
    #[test]
    fn a_folder_that_cant_be_written_to_says_so_and_stays_as_it_is() {
        let scratch = Scratch::new("folder-icon-denied");
        let at = scratch.join("Trip");
        std::fs::create_dir(&at).unwrap();
        let everyone = "*S-1-1-0";
        crate::testing::icacls(&at, &["/deny", &format!("{everyone}:(WD,AD)")]);
        let given = give(&at, Some(&place(r"C:\Icons\a.ico", 0)));
        crate::testing::icacls(&at, &["/remove:d", everyone]);
        assert!(matches!(given, Err(Error::NotWritten)), "{given:?}");
        assert_eq!(attributes(&at).unwrap() & READ, 0);
    }

    #[test]
    fn drives_files_and_windows_own_folders_are_left_alone() {
        let scratch = Scratch::new("folder-icon-not");
        assert_eq!(of(Path::new(r"C:\")), None);
        assert_eq!(of(&scratch.join("gone")), None);
        let file = scratch.join("a.txt");
        std::fs::write(&file, "a").unwrap();
        assert_eq!(of(&file), None);
        let own = scratch.join("Contacts");
        folder(
            &own,
            Some("LocalizedResourceName=@%SystemRoot%\\system32\\shell32.dll,-21769"),
        );
        assert_eq!(of(&own), None);
        // One that Windows doesn't read has no icon.
        let unread = scratch.join("Unread");
        std::fs::create_dir(&unread).unwrap();
        write(&unread, b"[.ShellClassInfo]\r\nIconResource=a.ico,0\r\n");
        mark(&unread, 0);
        assert_eq!(of(&unread), Some(Folder { icon: None }));
    }
}
