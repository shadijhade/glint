//! Giving one folder an icon, and taking it away again, as *Change Icon* in File Explorer does: the folder's `desktop.ini`
//! says which one it has. So File Explorer shows it too, and it goes wherever the folder goes. An icon that Glint has drawn
//! for the folder is a hidden file in it ([`Drawn`]), which goes when the folder gets another one.

pub use super::drawn::Drawn;
use super::drawn::icon_file;
use super::{icon_in, is_named_by_windows};
use crate::fsx::{Unreported, unreported, words};
use crate::thumbs::Pixels;
use crate::{said, spawn_or_note, textenc};
use glint_model::english;
use glint_model::entries::attr::{DIRECTORY, HIDDEN, ONLINE_ONLY, READONLY, REPARSE_POINT, SYSTEM};
use glint_win::CallError;
use glint_win::files::{attributes, set_attributes};
use glint_win::shell::{item_changed, set_folder_icon};
use glint_win::volumes::NoDiskDialogs;
use std::io::{self, Read as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_WRITE_ATTRIBUTES};

const INI: &str = "desktop.ini";
/// `FILE_ATTRIBUTE_NORMAL`: none of the others.
const NORMAL: u32 = 0x80;
/// The most bytes of a `desktop.ini`, or of an icon that Glint has drawn, that are kept to be put back. The one has a few
/// lines, and the other is of a few kilobytes.
const MOST: u64 = 1 << 20;
/// What marks a folder whose `desktop.ini` Windows reads.
const READ: u32 = READONLY | SYSTEM;
/// So much later is the date of a folder that looks another way. File Explorer keeps its pictures of folders by their dates:
/// with the same one it would go on showing the picture that it has of what is in the folder. It is the least that exFAT can
/// tell apart, and FAT32 takes its next step for it, 2 seconds.
const HAIR: Duration = Duration::from_millis(10);
/// When File Explorer is told a second time. An open window of it shows a folder as a plain one at first, where it had a
/// picture of what is in it.
const TOLD_AGAIN: Duration = Duration::from_secs(1);

/// An icon: the file that it is in, and which one it is there, as Windows counts them: from 0 on, or below 0 by its ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    /// The file. It can have environment variables in it, and be a path from the folder.
    pub file: PathBuf,
    /// Which one.
    pub index: i32,
}

impl Place {
    /// How the icon looks, where it is one that Glint has drawn for the folder.
    fn drawn(&self) -> Option<Drawn> {
        Drawn::named(self.file.to_str()?).filter(|_| self.index == 0)
    }
}

/// A folder that can be given an icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// The one that it was given, if any.
    pub icon: Option<Place>,
}

impl Folder {
    /// How its icon looks, where Glint has drawn that.
    #[must_use]
    pub fn drawn(&self) -> Option<Drawn> {
        self.icon.as_ref().and_then(Place::drawn)
    }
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
    /// The file in the folder that its icon is in, where Glint has drawn that, and the file's bytes. `None` also where they
    /// weren't read ([`Self::whole`]): then the file is left alone.
    drawn: Option<(PathBuf, Arc<[u8]>)>,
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
        let ini = match read(&path) {
            Ok(bytes) => Some((bytes, attributes(&path)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        Ok(Self {
            ini,
            marks,
            drawn: None,
        })
    }

    /// [`Self::of`], with the icon that Glint has drawn for the folder.
    ///
    /// # Errors
    ///
    /// As [`Self::of`].
    fn whole(folder: &Path) -> io::Result<Self> {
        let look = Self::of(folder)?;
        let icon = look.icon().filter(|icon| icon.drawn().is_some());
        let drawn = icon.and_then(|icon| {
            let bytes = read(&folder.join(&icon.file)).ok()?;
            Some((icon.file, bytes))
        });
        Ok(Self { drawn, ..look })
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

    /// Whether the folder has the icon that Glint has drawn in this `file` of it.
    fn has_drawn(&self, file: &Path) -> bool {
        self.drawn.as_ref().is_some_and(|(drawn, _)| drawn == file)
    }

    /// Gives `folder` this look in the place of the one it has `now`.
    ///
    /// # Errors
    ///
    /// When the folder can't be written to.
    fn put(&self, folder: &Path, now: &Self) -> io::Result<()> {
        if let Some((file, bytes)) = self.drawn.as_ref().filter(|(file, _)| !now.has_drawn(file)) {
            write_over(&folder.join(file), bytes, HIDDEN | SYSTEM)?;
        }
        // File Explorer goes on with what it knows of a `desktop.ini` until Windows itself has written into it. What was in
        // the file, to the byte, is put into it after that.
        unreported(have_written(folder, self.icon().as_ref()), Unreported::Cosmetic);
        let path = folder.join(INI);
        match &self.ini {
            Some((bytes, marks)) => write_over(&path, bytes, *marks)?,
            None => remove(&path)?,
        }
        let marks = attributes(folder)?;
        set_attributes(folder, marks & !READ | self.marks)?;
        self.tidy(folder, now);
        Ok(())
    }

    /// Takes the icon away that Glint had drawn for `folder` when it looked as `before` says, where this look hasn't it.
    fn tidy(&self, folder: &Path, before: &Self) {
        if let Some((file, _)) = before.drawn.as_ref().filter(|(file, _)| !self.has_drawn(file)) {
            unreported(remove(&folder.join(file)), Unreported::Cosmetic);
        }
    }
}

/// The bytes of the file at `path`.
///
/// # Errors
///
/// When it can't be read, or has more than [`MOST`].
fn read(path: &Path) -> io::Result<Arc<[u8]>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MOST + 1).read_to_end(&mut bytes)?;
    if u64::try_from(bytes.len()).is_ok_and(|size| size > MOST) {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(bytes.into())
}

/// Takes the marks from the file at `path`, if there is one: Windows doesn't write over a hidden file, or take a read-only one
/// away.
///
/// # Errors
///
/// When Windows doesn't let it.
fn unmark(path: &Path) -> io::Result<()> {
    match set_attributes(path, NORMAL) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Has the file at `path` hold `bytes`, and gives it these `marks`.
///
/// # Errors
///
/// When it can't be written.
fn write_over(path: &Path, bytes: &[u8], marks: u32) -> io::Result<()> {
    unmark(path)?;
    std::fs::write(path, bytes)?;
    set_attributes(path, marks)
}

/// Removes the file at `path`, if there is one.
///
/// # Errors
///
/// When Windows doesn't let it.
fn remove(path: &Path) -> io::Result<()> {
    unmark(path)?;
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the file called `name` in a folder says how the folder looks, as its `desktop.ini` and an icon that Glint has drawn
/// for it do. It is the folder's own then, and nothing that somebody keeps in it.
#[must_use]
pub fn is_of_the_look(name: &str) -> bool {
    name.eq_ignore_ascii_case(INI) || Drawn::named(name).is_some()
}

/// Has `change` write into `folder`, and gives the folder back the date that it had, but for a [`HAIR`]: nobody worked in
/// it, and a list by date stays as it was. File Explorer is told then.
///
/// # Errors
///
/// What `change` fails with.
fn dated_as_it_was<T>(folder: &Path, change: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    let date = std::fs::metadata(folder).and_then(|folder| folder.modified());
    let changed = change();
    if let Some(date) = date.ok().and_then(|date| date.checked_add(HAIR)) {
        unreported(set_date(folder, date), Unreported::Cosmetic);
    }
    if changed.is_ok() {
        tell(folder);
    }
    changed
}

/// Gives `folder` this date as that of its last change.
///
/// # Errors
///
/// When Windows doesn't let it.
fn set_date(folder: &Path, date: SystemTime) -> io::Result<()> {
    let mut opening = std::fs::OpenOptions::new();
    opening.access_mode(FILE_WRITE_ATTRIBUTES.0);
    opening.custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0);
    opening.open(folder)?.set_modified(date)
}

/// Tells File Explorer that `folder` looks another way, now and [once more](TOLD_AGAIN).
fn tell(folder: &Path) {
    unreported(item_changed(folder), Unreported::Cosmetic);
    let folder = folder.to_path_buf();
    spawn_or_note("folder-icon", move || {
        std::thread::sleep(TOLD_AGAIN);
        unreported(item_changed(&folder), Unreported::Cosmetic);
    });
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
    let before = Look::whole(folder)?;
    // An icon in the folder itself is found there when the folder has another name, or is on another PC.
    let icon = icon.map(|icon| Place {
        file: icon.file.strip_prefix(folder).unwrap_or(&icon.file).to_path_buf(),
        index: icon.index,
    });
    if before.has(icon.as_ref()) {
        return Ok(None);
    }
    dated_as_it_was(folder, || changed(folder, before, icon.as_ref())).map(Some)
}

/// [`give`] for an icon that Glint draws, which `pictures` shows at every size that it has.
///
/// # Errors
///
/// As [`give`].
pub fn draw(folder: &Path, drawn: &Drawn, pictures: &[Pixels]) -> Result<Option<Change>, Error> {
    let _quiet = NoDiskDialogs::on_this_thread();
    let before = Look::whole(folder)?;
    let icon = Place {
        file: drawn.file_name().into(),
        index: 0,
    };
    let is_there = before.has_drawn(&icon.file);
    if is_there && before.has(Some(&icon)) {
        return Ok(None);
    }
    let bytes = icon_file(pictures).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
    let file = folder.join(&icon.file);
    let given = dated_as_it_was(folder, || {
        let given = write_over(&file, &bytes, HIDDEN | SYSTEM).map_err(Error::from);
        let given = given.and_then(|()| changed(folder, before, Some(&icon)));
        if given.is_err() && !is_there {
            unreported(remove(&file), Unreported::Cosmetic);
        }
        given
    });
    given.map(Some)
}

/// Gives `folder`, which looks as `before` says, this icon.
///
/// # Errors
///
/// As [`give`].
fn changed(folder: &Path, before: Look, icon: Option<&Place>) -> Result<Change, Error> {
    let given = write(folder, &before, icon).and_then(|()| {
        let since = Look::whole(folder)?;
        since.has(icon).then_some(since).ok_or(Error::NotWritten)
    });
    match given {
        Ok(since) => {
            since.tidy(folder, &before);
            let folder = folder.to_path_buf();
            Ok(Change { folder, before, since })
        }
        Err(error) => {
            let now = Look::whole(folder)?;
            if now != before {
                before.put(folder, &now)?;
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
        Look { ini, ..before.clone() }.put(folder, before)?;
    }
    Ok(have_written(folder, icon)?)
}

/// Has Windows write into the `desktop.ini` of `folder` which icon it has, or that it has none, and mark the folder for it.
///
/// # Errors
///
/// When Windows says that it couldn't.
fn have_written(folder: &Path, icon: Option<&Place>) -> Result<(), CallError> {
    set_folder_icon(folder, icon.map(|icon| (&*icon.file, icon.index)))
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
    let now = Look::whole(&folder)?;
    if bytes(&now) != bytes(&since) {
        return Err(Error::Changed);
    }
    dated_as_it_was(&folder, || Ok(before.put(&folder, &now)?))?;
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

    /// An icon in one color, as Glint would have drawn it.
    fn drawn(color: u32, sign: Option<&str>) -> (Drawn, Vec<Pixels>) {
        let [blue, green, red, _] = color.to_le_bytes();
        let picture = |side: u32| Pixels {
            width: side,
            height: side,
            bgra: [blue, green, red, 255].repeat(usize::try_from(side * side).expect("it is small")),
        };
        let sign = sign.map(str::to_owned);
        (Drawn { color, sign }, [16, 48].map(picture).to_vec())
    }

    /// A folder that is sorted by its date stays where it was, whichever way its icon is changed, and File Explorer has no
    /// picture yet of one with this date.
    #[test]
    fn a_folder_keeps_its_date_but_for_a_hair() {
        let scratch = Scratch::new("folder-icon-dates");
        let at = scratch.join("Trip");
        std::fs::create_dir(&at).unwrap();
        std::fs::write(at.join("notes.txt"), "a").unwrap();
        let long_ago = SystemTime::now() - Duration::from_hours(24 * 400);
        set_date(&at, long_ago).unwrap();
        let date = || std::fs::metadata(&at).unwrap().modified().unwrap();
        let mut was = date();
        assert!(
            was.elapsed().unwrap() > Duration::from_hours(24 * 399),
            "it is an old one"
        );
        let mut is_a_hair_later = || {
            let before = std::mem::replace(&mut was, date());
            let later = was.duration_since(before).unwrap();
            assert!((HAIR..Duration::from_secs(3)).contains(&later), "{later:?}");
        };
        let (red, pictures) = drawn(0x00ff_0000, Some("star"));
        let first = draw(&at, &red, &pictures).unwrap().expect("it has another look");
        is_a_hair_later();
        let second = give(&at, Some(&place(r"C:\Icons\a.ico", 0))).unwrap().unwrap();
        is_a_hair_later();
        take_back(second).unwrap();
        is_a_hair_later();
        take_back(first).unwrap();
        is_a_hair_later();
        assert_eq!(icons_in(&at), Vec::<String>::new());
    }

    #[test]
    fn what_says_how_a_folder_looks_is_known_by_its_name() {
        for name in [
            "desktop.ini",
            "Desktop.ini",
            ".glint-folder-3b82f6-star.ico",
            ".glint-folder-3b82f6.ico",
        ] {
            assert!(is_of_the_look(name), "{name}");
        }
        for name in ["folder.ico", "desktop.ini.txt", ".glint-marks", ".glint-folder-red.ico"] {
            assert!(!is_of_the_look(name), "{name}");
        }
    }

    /// The names of the files in `folder` that Glint has drawn icons in.
    fn icons_in(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).unwrap();
        let names = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        names.filter(|name| Drawn::named(name).is_some()).collect()
    }

    #[test]
    fn an_icon_that_glint_draws_is_in_the_folder_for_as_long_as_the_folder_has_it() {
        let scratch = Scratch::new("folder-icon-drawn");
        let (at, moved) = (scratch.join("Trip"), scratch.join("Holiday"));
        std::fs::create_dir(&at).unwrap();
        let (red, red_pictures) = drawn(0x00ff_0000, Some("star"));
        let (blue, blue_pictures) = drawn(0x0000_00ff, None);
        let first = draw(&at, &red, &red_pictures).unwrap().expect("it has another look");
        assert_eq!(of(&at).unwrap().drawn(), Some(red.clone()));
        let hidden = attributes(&at.join(red.file_name())).unwrap();
        assert_eq!(hidden & (HIDDEN | SYSTEM), HIDDEN | SYSTEM);
        // It is shown, and goes along with the folder.
        std::fs::rename(&at, &moved).unwrap();
        let shown = FolderIcon::of(&moved).unwrap().and_then(|icon| icon.read(16));
        assert_eq!(shown.as_ref(), red_pictures.first());
        std::fs::rename(&moved, &at).unwrap();
        assert_eq!(draw(&at, &red, &red_pictures).unwrap(), None, "it has that one already");
        // The former one goes, and comes back.
        let second = draw(&at, &blue, &blue_pictures).unwrap().expect("it has another look");
        assert_eq!(icons_in(&at), [blue.file_name()]);
        let again = take_back(second).unwrap();
        assert_eq!(icons_in(&at), [red.file_name()]);
        assert_eq!(of(&at).unwrap().drawn(), Some(red));
        let second = take_back(again).unwrap();
        assert_eq!(
            (of(&at).unwrap().drawn(), icons_in(&at)),
            (Some(blue.clone()), vec![blue.file_name()])
        );
        // It goes with an icon of another file, and with none.
        let other = give(&at, Some(&place(r"C:\Icons\a.ico", 0))).unwrap().unwrap();
        assert_eq!((of(&at).unwrap().drawn(), icons_in(&at)), (None, vec![]));
        take_back(other).unwrap();
        take_back(second).unwrap();
        assert!(take_back(first).is_ok());
        assert_eq!((of(&at), icons_in(&at)), (Some(Folder { icon: None }), vec![]));
        assert!(!at.join(INI).exists());
    }

    /// Somebody who sees hidden files can delete it.
    #[test]
    fn an_icon_that_is_gone_can_be_drawn_again() {
        let scratch = Scratch::new("folder-icon-drawn-gone");
        let at = scratch.join("Trip");
        std::fs::create_dir(&at).unwrap();
        let (red, pictures) = drawn(0x00ff_0000, None);
        draw(&at, &red, &pictures).unwrap().expect("it has another look");
        std::fs::remove_file(at.join(red.file_name())).unwrap();
        assert_eq!(FolderIcon::of(&at).unwrap(), None);
        draw(&at, &red, &pictures).unwrap().expect("its file is there again");
        assert!(FolderIcon::of(&at).unwrap().is_some());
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
        let (red, pictures) = drawn(0x00ff_0000, None);
        let has_drawn = draw(&at, &red, &pictures);
        crate::testing::icacls(&at, &["/remove:d", everyone]);
        assert!(matches!(given, Err(Error::NotWritten)), "{given:?}");
        assert!(matches!(has_drawn, Err(Error::Disk(_))), "{has_drawn:?}");
        assert_eq!(attributes(&at).unwrap() & READ, 0);
        assert_eq!(icons_in(&at), Vec::<String>::new());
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
