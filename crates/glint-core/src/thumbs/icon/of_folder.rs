//! The icon that a folder was given in Windows, by a person (Properties, Customize, Change Icon) or by a program, such as
//! OneDrive: the folder's `desktop.ini` says where it is.
//!
//! It is found by File Explorer's rules, and read as every other icon is: nothing of a program that has it runs. It is read
//! on this PC only, or where the folder is itself: showing a folder must not reach out to another computer.

use super::file::Which;
use super::{Pixels, ini_text, not_online, of_file, on_this_pc, place_in, said_in, windows_with};
use crate::fsx::expand_vars_os;
use glint_model::entries::attr::{ONLINE_ONLY, READONLY, REPARSE_POINT, SYSTEM};
use glint_win::files::attributes;
use glint_win::volumes::NoDiskDialogs;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// The section of a `desktop.ini` that says how its folder looks.
const SECTION: &str = ".ShellClassInfo";

/// The icon that a folder was given: where it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FolderIcon {
    file: PathBuf,
    which: Which,
    /// When the file was changed last. An icon that is drawn anew there is another one.
    changed: Option<SystemTime>,
}

impl FolderIcon {
    /// The icon that the folder at `path` was given. `None` where File Explorer shows a plain folder, and for the ones that
    /// Windows makes itself (Contacts, Saved Games…): nobody chose their icons, so they look as every other folder does.
    ///
    /// # Errors
    ///
    /// When the folder isn't there, or can't be read now.
    pub fn of(path: &Path) -> io::Result<Option<Self>> {
        let _quiet = NoDiskDialogs::on_this_thread();
        // Windows reads a folder's desktop.ini only when it is read-only or a system one. In one that is only online, this
        // would download it, and a link can lead to another computer.
        let marks = attributes(path)?;
        if marks & (READONLY | SYSTEM) == 0 || marks & ONLINE_ONLY != 0 {
            return Ok(None);
        }
        if marks & REPARSE_POINT != 0 && std::fs::symlink_metadata(path)?.is_symlink() {
            return Ok(None);
        }
        let ini = match not_online(path.join("desktop.ini")) {
            Ok(Some(ini)) => ini,
            Ok(None) => return Ok(None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let text = ini_text(&ini)?;
        let Some((name, index)) = icon_in(&text) else {
            return Ok(None);
        };
        // Without the file the folder is a plain one in File Explorer too.
        let Some(file) = named_by(path, name).ok().flatten() else {
            return Ok(None);
        };
        if index < 0 && is_named_by_windows(&text) && windows_with(&file).is_some() {
            return Ok(None);
        }
        let changed = std::fs::metadata(&file).and_then(|file| file.modified()).ok();
        Ok(Some(Self {
            file,
            which: index.into(),
            changed,
        }))
    }

    /// The one at the place `index` of `file`, for a test: nothing is read for it.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn in_file(file: &str, index: i32) -> Self {
        Self {
            file: file.into(),
            which: index.into(),
            changed: None,
        }
    }

    /// The icon, at most `size` pixels on its long side. `None` when its file has no such icon, or can't be read. Reading it
    /// takes a while: call it off the UI thread.
    #[must_use]
    pub fn read(&self, size: u32) -> Option<Pixels> {
        let _quiet = NoDiskDialogs::on_this_thread();
        of_file(&self.file, self.which, size).ok().flatten()
    }
}

/// The file that a `desktop.ini` with this `text` says its folder's icon is in, and which one it is there. What came with
/// Windows Vista goes before what is older, even if there is no such file, and the older one has to say both.
fn icon_in(text: &str) -> Option<(&str, i32)> {
    let said = |key| said_in(text, SECTION, key);
    let (file, index) = match said("IconResource") {
        Some(place) => place_in(place),
        None => (said("IconFile")?, said("IconIndex")?.parse().ok()?),
    };
    (!file.is_empty()).then_some((file, index))
}

/// Whether a `desktop.ini` with this `text` has its folder's name from Windows, in the person's language: `@`, a library and
/// where it is there. Windows' own folders do.
fn is_named_by_windows(text: &str) -> bool {
    said_in(text, SECTION, "LocalizedResourceName").is_some_and(|name| name.starts_with('@'))
}

/// Where the file is that the `desktop.ini` of `folder` calls `name`, which can be a path from there. `None` for one that is
/// neither on a drive of this PC nor on the one the folder is on, or that would have to be downloaded.
///
/// # Errors
///
/// When it isn't there.
fn named_by(folder: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let file: PathBuf = folder.join(expand_vars_os(name.as_ref())).components().collect();
    if drive_of(&file) == drive_of(folder) {
        not_online(file)
    } else {
        on_this_pc(file.as_os_str())
    }
}

/// The drive or the share that `path` is on.
fn drive_of(path: &Path) -> Option<OsString> {
    match path.components().next() {
        Some(Component::Prefix(drive)) => Some(drive.as_os_str().to_ascii_lowercase()),
        _ => None,
    }
}

/// Folders with a `desktop.ini`, for the tests.
#[cfg(test)]
pub(in crate::thumbs) mod testing {
    use super::*;
    use glint_win::files::set_attributes;

    /// Makes the folder at `path`, with a `desktop.ini` that says `lines` of it, if any, and marks it as Windows does.
    pub(in crate::thumbs) fn folder(path: &Path, lines: Option<&str>) {
        std::fs::create_dir_all(path).expect("it is made");
        if let Some(lines) = lines {
            write(path, format!("[.ShellClassInfo]\r\n{lines}\r\n").as_bytes());
        }
        mark(path, READONLY);
    }

    /// Writes the `desktop.ini` of the folder at `path`.
    pub(in crate::thumbs) fn write(path: &Path, ini: &[u8]) {
        std::fs::write(path.join("desktop.ini"), ini).expect("it is written");
    }

    /// Gives the folder at `path` the `marks` among its attributes.
    pub(in crate::thumbs) fn mark(path: &Path, marks: u32) {
        const DIRECTORY: u32 = glint_model::entries::attr::DIRECTORY;
        set_attributes(path, DIRECTORY | marks).expect("it is marked");
    }
}

#[cfg(test)]
mod tests {
    use super::super::file::testing::{icon_file, program};
    use super::super::png;
    use super::testing::{folder, mark, write};
    use super::*;
    use crate::archive::extract::testing::Scratch;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    /// The color of the icon of the folder at `path`, all of which is one.
    fn color(path: &Path) -> Option<[u8; 4]> {
        let pixels = FolderIcon::of(path).expect("the folder is read")?.read(48)?;
        assert_eq!((pixels.width, pixels.height), (48, 48));
        let [blue, green, red, alpha] = pixels.bgra.as_chunks::<4>().0[0];
        Some([red, green, blue, alpha])
    }

    /// A folder for a test, with a red and a green icon in `two.exe` and a green one in `my icon.ico`.
    fn scratch(name: &str) -> Scratch {
        let dir = Scratch::new(name);
        let icon = |color| [(0, 32, png(256, color))];
        let both = program(true, &[(7, &icon(RED)), (8, &icon(GREEN))]);
        std::fs::write(dir.join("two.exe"), both).expect("it is written");
        std::fs::write(dir.join("my icon.ico"), icon_file(&icon(GREEN))).expect("it is written");
        dir
    }

    /// What File Explorer showed for folders like these on Windows 11.
    #[test]
    fn a_folders_icon_is_the_one_file_explorer_shows() {
        let dir = scratch("folder-icon");
        let there = dir.display();
        for (name, lines, expected) in [
            ("place", format!("IconResource={there}\\two.exe,1"), Some(GREEN)),
            ("id", format!("IconResource={there}\\two.exe,-7"), Some(RED)),
            ("first", format!("IconResource={there}\\two.exe"), Some(RED)),
            (
                "quotes",
                format!("IconResource=\"{there}\\my icon.ico\",0"),
                Some(GREEN),
            ),
            (
                "spaces",
                format!("  iconresource =  {there}\\my icon.ico , 0 "),
                Some(GREEN),
            ),
            ("above", "IconResource=..\\my icon.ico,0".to_owned(), Some(GREEN)),
            ("slashes", "IconResource=../my icon.ico,0".to_owned(), Some(GREEN)),
            ("older", "IconFile=..\\two.exe\r\nIconIndex=1".to_owned(), Some(GREEN)),
            ("no index", "IconFile=..\\two.exe".to_owned(), None),
            (
                "both",
                "IconFile=..\\two.exe\r\nIconIndex=0\r\nIconResource=..\\my icon.ico,0".to_owned(),
                Some(GREEN),
            ),
            (
                "gone",
                "IconFile=..\\two.exe\r\nIconIndex=0\r\nIconResource=C:\\no such\\a.ico,0".to_owned(),
                None,
            ),
            ("no such icon", format!("IconResource={there}\\two.exe,5"), None),
            // Not one of Windows' libraries, but a file in the folder.
            ("by its name", "IconResource=shell32.dll,41".to_owned(), None),
            ("other", "InfoTip=My own folder".to_owned(), None),
            ("empty", "IconResource=".to_owned(), None),
        ] {
            let path = dir.join(name);
            folder(&path, Some(&lines));
            assert_eq!(color(&path), expected, "{name}");
        }
        let without = dir.join("without");
        folder(&without, None);
        assert_eq!(color(&without), None);
        assert!(
            FolderIcon::of(&dir.join("not there")).is_err(),
            "that says nothing of it"
        );
    }

    #[test]
    fn an_icon_is_looked_for_in_a_read_only_or_a_system_folder() {
        let dir = scratch("folder-icon-marks");
        let path = dir.join("mine");
        folder(&path, Some("IconResource=..\\my icon.ico,0"));
        assert_eq!(color(&path), Some(GREEN));
        mark(&path, SYSTEM);
        assert_eq!(color(&path), Some(GREEN));
        mark(&path, 0);
        assert_eq!(color(&path), None);
    }

    /// What a link leads to can be on another computer, and File Explorer shows a plain folder for it.
    #[test]
    fn a_link_doesnt_have_the_icon_of_the_folder_it_leads_to() {
        let dir = scratch("folder-icon-link");
        let (path, link) = (dir.join("mine"), dir.join("link"));
        folder(&path, Some("IconResource=..\\my icon.ico,0"));
        glint_win::files::make_junction(&link, &path).expect("a junction");
        mark(&link, READONLY);
        assert_eq!(color(&link), None);
        assert_eq!(color(&path), Some(GREEN));
    }

    #[test]
    fn a_desktop_ini_can_be_in_utf_16_and_name_a_file_in_any_script() {
        let dir = scratch("folder-icon-script");
        let icon = std::fs::read(dir.join("my icon.ico")).expect("it is read");
        std::fs::write(dir.join("أيقونة.ico"), icon).expect("it is written");
        let path = dir.join("عملي");
        folder(&path, None);
        let ini = "\u{feff}[.ShellClassInfo]\r\nIconResource=..\\أيقونة.ico,0\r\n";
        let wide: Vec<u8> = ini.encode_utf16().flat_map(u16::to_le_bytes).collect();
        write(&path, &wide);
        assert_eq!(color(&path), Some(GREEN));
    }

    #[test]
    fn windows_own_folders_look_as_every_other_one_until_an_icon_is_chosen_for_them() {
        let dir = scratch("folder-icon-windows");
        let path = dir.join("Contacts");
        let name = "LocalizedResourceName=@%CommonProgramFiles%\\system\\wab32res.dll,-10100";
        let library = "%SystemRoot%\\system32\\imageres.dll";
        folder(&path, Some(&format!("{name}\r\nIconResource={library},-181")));
        assert_eq!(FolderIcon::of(&path).expect("it is read"), None);
        // What Windows writes for one that a person picks from the same library.
        folder(&path, Some(&format!("{name}\r\nIconResource={library},5")));
        assert!(FolderIcon::of(&path).expect("it is read").is_some());
        // A folder of the person's own can have the icon that Windows has for Contacts.
        folder(&path, Some(&format!("IconResource={library},-181")));
        let icon = FolderIcon::of(&path).expect("it is read").expect("it has one");
        assert!(icon.read(48).is_some());
    }

    #[test]
    fn an_icon_that_is_drawn_anew_in_its_file_is_another_one() {
        let dir = scratch("folder-icon-anew");
        let path = dir.join("mine");
        folder(&path, Some("IconResource=..\\my icon.ico,0"));
        let icon = || FolderIcon::of(&path).expect("it is read").expect("it has one");
        let first = icon();
        assert_eq!(first, icon());
        let file = std::fs::File::options().write(true).open(dir.join("my icon.ico"));
        let later = SystemTime::now() + std::time::Duration::from_mins(1);
        file.expect("it opens").set_modified(later).expect("it is dated");
        assert_ne!(first, icon());
    }

    /// A share that answers no one takes many seconds to say so.
    #[test]
    fn an_icon_on_another_computer_is_only_read_where_the_folder_is() {
        let dir = scratch("folder-icon-far");
        let started = std::time::Instant::now();
        for name in [
            r"\\192.0.2.1\share\a.ico",
            "//192.0.2.1/share/a.ico",
            r"\\?\UNC\192.0.2.1\share\a.ico",
        ] {
            assert!(matches!(named_by(&dir, name), Ok(None)), "{name}");
        }
        assert!(started.elapsed().as_secs() < 2, "nobody was asked");
        let drive = |path: &str| drive_of(Path::new(path));
        assert_eq!(drive(r"\\Server\Share\Photos"), drive(r"\\server\share\icons\a.ico"));
        assert_ne!(drive(r"\\server\share\Photos"), drive(r"\\server\other\a.ico"));
        assert_ne!(drive(r"\\server\share\Photos"), drive(r"C:\a.ico"));
    }
}
