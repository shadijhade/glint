//! The icons that programs and shortcuts are shown by, as their makers drew them. Glint reads them from the files that
//! have them. Windows would give one at any size asked for, small ones blown up, and a plain one for a program without
//! an icon, with nothing to tell it by. It is only asked for the icon of an app that has no file to read, such as one
//! from the Store.
//!
//! What a shortcut names is only read when it is on this PC: a shortcut can name anything, and showing the folder it is
//! in must not reach out to another computer.

use super::win::icon_of;
use super::{Outcome, Pixels};
use crate::fsx::expand_vars_os;
use crate::textenc;
use file::{Error, Which};
use glint_model::entries::attr::ONLINE_ONLY;
use glint_model::grid::icon_size;
use glint_model::num::nearest_f32;
use glint_win::files::attributes;
use glint_win::shell::Shortcut;
use glint_win::volumes::{DriveType, NoDiskDialogs, drive_type};
use of_folder::FolderIcon;
use picture::LONGEST;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

mod file;
pub(super) mod of_folder;
pub(super) mod of_type;
mod picture;

#[cfg(test)]
pub(super) use picture::testing::png;

/// The most bytes that are read of an internet shortcut or a folder's `desktop.ini`, which have a few lines.
const MOST_OF_AN_INI: u64 = 64 << 10;

/// A kind of file that is shown by an icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Carrier {
    /// A program or a screen saver, which has its icons in it.
    Program,
    /// A shortcut (`.lnk`): its icon is the one it names, or that of the program or the app it starts.
    Shortcut,
    /// An internet shortcut (`.url`), which can name an icon.
    WebLink,
    /// A pointer (`.cur`), or an animated one (`.ani`), which is its own icon.
    Pointer,
}

impl Carrier {
    /// What the file at `path` is, going by its name.
    pub(super) fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?;
        [
            ("exe", Carrier::Program),
            ("scr", Carrier::Program),
            ("lnk", Carrier::Shortcut),
            ("url", Carrier::WebLink),
            ("cur", Carrier::Pointer),
            ("ani", Carrier::Pointer),
        ]
        .into_iter()
        .find_map(|(of, carrier)| extension.eq_ignore_ascii_case(of).then_some(carrier))
    }
}

/// The largest picture of the pointer that `bytes` are the file of, or of the first of an animated one's. `None` when they
/// are of something else.
#[must_use]
pub fn pointer(bytes: &[u8]) -> Option<Pixels> {
    let is_animated = bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"ACON");
    if !is_animated && !bytes.starts_with(&[0, 0, 2, 0]) {
        return None;
    }
    file::read(io::Cursor::new(bytes), Which::Place(0), LONGEST)
        .ok()
        .flatten()
}

/// The icon of the program at `program`, at most `size` pixels on its long side. `None` when it has none, or can't be read.
/// Reading it takes a while: call it off the UI thread.
#[must_use]
pub fn icon_of_program(program: &Path, size: u32) -> Option<Pixels> {
    let _quiet = NoDiskDialogs::on_this_thread();
    of_file(program, Which::Place(0), size).ok().flatten()
}

/// What there is to show for a program or a shortcut.
enum Found {
    Icon(Pixels),
    /// The folder the shortcut leads to.
    Folder,
    /// The file the shortcut leads to, which Windows may have a picture of.
    File,
    Nothing,
}

impl From<Option<Pixels>> for Found {
    fn from(icon: Option<Pixels>) -> Self {
        icon.map_or(Found::Nothing, Found::Icon)
    }
}

/// The icon of the file at `path`, which is a `carrier`, at the size it has in the square of a thumbnail of `size`
/// pixels, or the folder a shortcut leads to. `None` for a shortcut to a file that Windows may have a picture of.
pub(super) fn outcome(carrier: Carrier, path: &Path, size: u32) -> Option<Outcome> {
    let started = Instant::now();
    let _quiet = NoDiskDialogs::on_this_thread();
    let size = icon_size(size);
    let found = match carrier {
        Carrier::Program | Carrier::Pointer => of_file(path, Which::Place(0), size).map(Found::from),
        Carrier::Shortcut => of_shortcut(path, size),
        Carrier::WebLink => of_web_link(path, size).map(Found::from),
    };
    match found {
        Ok(Found::Icon(pixels)) => Some(Outcome::Icon {
            pixels,
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        }),
        Ok(Found::Folder) => Some(Outcome::Folder),
        Ok(Found::File) => None,
        Ok(Found::Nothing) | Err(Error::Broken) => Some(Outcome::Nothing { lasting: true }),
        // In use, say, or on a drive that isn't there now.
        Err(Error::Io(_)) => Some(Outcome::Nothing { lasting: false }),
    }
}

/// What there is to show for the shortcut at `path`: the icon it names, or what it leads to.
///
/// # Errors
///
/// When it or the file its icon is in can't be read.
fn of_shortcut(path: &Path, size: u32) -> Result<Found, Error> {
    let link = Shortcut::new()
        .and_then(|link| link.load(path).map(|()| link))
        .map_err(io::Error::other)?;
    let own = match link.icon() {
        Some((file, index)) => named(&file, index.into(), size),
        None => Ok(None),
    };
    if let Ok(Some(icon)) = own {
        return Ok(Found::Icon(icon));
    }
    let target = expand_vars_os(&link.raw_target().unwrap_or_default());
    if link.leads_to_folder() {
        let icon = on_this_pc(&target).ok().flatten().and_then(|folder| {
            let icon = FolderIcon::of(&folder).ok().flatten()?;
            // What Windows gave a folder of its own shows only where the person has Windows' icons for folders.
            if icon.is_of_windows() { None } else { icon.read(size) }
        });
        return Ok(icon.map_or(Found::Folder, Found::Icon));
    }
    if Carrier::of(Path::new(&target)) == Some(Carrier::Program) {
        return named(&target, Which::Place(0), size).map(Found::from);
    }
    // Nothing else without a path is asked about. A shortcut can lead to any place in the shell, and the code that
    // gives the icon of one, which a program may have put there, would run here.
    if target.is_empty()
        && let Some(app) = link.app()
    {
        return Ok(Found::Icon(icon_of(&app, size).map_err(io::Error::other)?));
    }
    match on_this_pc(&target)? {
        Some(_) => Ok(Found::File),
        None => own.map(Found::from),
    }
}

/// The icon that the internet shortcut at `path` names.
///
/// # Errors
///
/// When it or the file the icon is in can't be read.
fn of_web_link(path: &Path, size: u32) -> Result<Option<Pixels>, Error> {
    match icon_in_link(&ini_text(path)?) {
        Some((file, index)) => named(file.as_ref(), index.into(), size),
        None => Ok(None),
    }
}

/// The file an internet shortcut with this `text` says its icon is in, and which one it is there.
fn icon_in_link(text: &str) -> Option<(&str, i32)> {
    let said = |key| said_in(text, "InternetShortcut", key);
    let index = said("IconIndex").and_then(|index| index.parse().ok());
    Some((said("IconFile")?, index.unwrap_or(0)))
}

/// The text of the INI file at `path`.
///
/// # Errors
///
/// When it can't be read.
fn ini_text(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    opened(path)?.take(MOST_OF_AN_INI).read_to_end(&mut bytes)?;
    Ok(textenc::decode(&bytes, false).text)
}

/// What the `section` of an INI file with this `text` says for `key`, without the quotes round it.
fn said_in<'t>(text: &'t str, section: &str, key: &str) -> Option<&'t str> {
    let mut lines = text.lines().map(str::trim);
    lines.find(|line| {
        let name = line.strip_prefix('[').and_then(|line| line.strip_suffix(']'));
        name.is_some_and(|name| name.eq_ignore_ascii_case(section))
    })?;
    lines
        .take_while(|line| !line.starts_with('['))
        .filter_map(|line| line.split_once('='))
        .find(|(name, _)| name.trim_end().eq_ignore_ascii_case(key))
        .map(|(_, value)| value.trim_start().trim_matches('"'))
}

/// The file that an icon is in which Windows writes as `text`, and which one it is there: a path, in quotes or not, and
/// after a comma its place, or below 0 its ID.
fn place_in(text: &str) -> (&str, i32) {
    let place = text
        .rsplit_once(',')
        .and_then(|(file, index)| Some((file, index.trim().parse().ok()?)));
    let (file, index) = place.unwrap_or((text, 0));
    (file.trim().trim_matches('"'), index)
}

/// Where the file at `path` is, which a shortcut names with any environment variables in it unexpanded. `None` for one
/// that isn't on a drive of this PC, or that would have to be downloaded.
///
/// # Errors
///
/// When it isn't there.
fn on_this_pc(path: &OsStr) -> io::Result<Option<PathBuf>> {
    // With a `\` for each `/`, which some have.
    let path: PathBuf = Path::new(&expand_vars_os(path)).components().collect();
    let [letter, b':', b'\\', ..] = path.as_os_str().as_encoded_bytes() else {
        return Ok(None);
    };
    let drive = format!(r"{}:\", char::from(*letter));
    if drive_type(Path::new(&drive)) == DriveType::Remote {
        return Ok(None);
    }
    not_online(path)
}

/// `path`, unless what is there would have to be downloaded.
///
/// # Errors
///
/// When there is nothing.
fn not_online(path: PathBuf) -> io::Result<Option<PathBuf>> {
    let is_here = attributes(&path)? & ONLINE_ONLY == 0;
    Ok(is_here.then_some(path))
}

/// Icon `which` of the file at `path`, which a shortcut names; `None` too for one that [`on_this_pc`] hasn't.
///
/// # Errors
///
/// When the file can't be read.
fn named(path: &OsStr, which: Which, size: u32) -> Result<Option<Pixels>, Error> {
    match on_this_pc(path)? {
        Some(path) => of_file(&path, which, size),
        None => Ok(None),
    }
}

/// Icon `which` of the program, library or icon file at `path`.
///
/// # Errors
///
/// When the file can't be read.
fn of_file(path: &Path, which: Which, size: u32) -> Result<Option<Pixels>, Error> {
    if let Some(pixels) = file::read(opened(path)?, which, size)? {
        return Ok(Some(pixels));
    }
    match resources_of(path).map(|path| opened(&path)) {
        Some(Ok(resources)) => file::read(resources, which, size),
        _ => Ok(None),
    }
}

/// Opens the file at `path`.
///
/// # Errors
///
/// When it can't be opened, or is a device (a name such as `C:\com1`): reading from one could wait for ever.
fn opened(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

/// Where the icons of the program or library at `path` are if it is one of Windows' own without any: since Windows 10
/// 1903, most of those have them in a file of their own.
fn resources_of(path: &Path) -> Option<PathBuf> {
    let windows = windows_with(path)?;
    let mut name = path.file_name()?.to_os_string();
    name.push(".mun");
    Some(windows.join("SystemResources").join(name))
}

/// Windows' folder, if the file at `path` is in it: one of Windows' own.
fn windows_with(path: &Path) -> Option<PathBuf> {
    let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
    let mut parts = path.components();
    let is_in_it = windows.components().all(|folder| {
        parts
            .next()
            .is_some_and(|part| part.as_os_str().eq_ignore_ascii_case(folder.as_os_str()))
    });
    is_in_it.then_some(windows)
}

#[cfg(test)]
mod tests {
    use super::file::testing::{icon_file, program};
    use super::*;
    use crate::archive::extract::testing::Scratch;

    const RED: [u8; 4] = [255, 0, 0, 255];
    const GREEN: [u8; 4] = [0, 255, 0, 255];

    /// An icon of 256 pixels, all `color`.
    fn icon(color: [u8; 4]) -> [(u8, u16, Vec<u8>); 1] {
        [(0, 32, png(256, color))]
    }

    /// The color of the icon `found`, which fits a thumbnail of 64 pixels.
    fn color(found: Option<Outcome>) -> Option<[u8; 4]> {
        match found {
            Some(Outcome::Icon { pixels, .. }) => {
                assert_eq!((pixels.width, pixels.height), (48, 48));
                let [blue, green, red, alpha] = pixels.bgra.as_chunks::<4>().0[0];
                Some([red, green, blue, alpha])
            }
            Some(Outcome::Nothing { .. }) | None => None,
            other => panic!("{other:?} is no answer about an icon"),
        }
    }

    /// The icon that Glint shows for the file at `path`.
    fn shown(path: &Path) -> Option<[u8; 4]> {
        let carrier = Carrier::of(path).expect("a file that is shown by an icon");
        color(outcome(carrier, path, 64))
    }

    /// Makes a shortcut at `path` to `target`, with an icon of its own if one is given.
    fn make_shortcut(path: &Path, target: &Path, icon: Option<(&Path, i32)>) {
        let link = Shortcut::new().expect("COM makes a shell link object");
        link.set_target(target).expect("it points to the target");
        if let Some((file, index)) = icon {
            link.set_icon(file, index).expect("it names an icon");
        }
        link.save(path).expect("the shortcut is saved");
    }

    #[test]
    fn programs_and_shortcuts_are_told_by_their_names() {
        for (name, carrier) in [
            ("Setup.EXE", Some(Carrier::Program)),
            ("stars.scr", Some(Carrier::Program)),
            ("Notes.lnk", Some(Carrier::Shortcut)),
            ("Game.url", Some(Carrier::WebLink)),
            ("arrow.CUR", Some(Carrier::Pointer)),
            ("wait.ani", Some(Carrier::Pointer)),
            ("code.dll", None),
            ("exe", None),
        ] {
            assert_eq!(Carrier::of(Path::new(name)), carrier, "{name}");
        }
    }

    #[test]
    fn a_program_is_shown_by_its_first_icon() {
        let dir = Scratch::new("icon-program");
        let path = dir.join("two.exe");
        std::fs::write(&path, program(true, &[(1, &icon(RED)), (2, &icon(GREEN))])).expect("it is written");
        assert_eq!(shown(&path), Some(RED));
        std::fs::write(&path, program(true, &[])).expect("it is written");
        assert!(matches!(
            outcome(Carrier::Program, &path, 64),
            Some(Outcome::Nothing { lasting: true })
        ));
        // It may be there the next time.
        let gone = dir.join("gone.exe");
        assert!(matches!(
            outcome(Carrier::Program, &gone, 64),
            Some(Outcome::Nothing { lasting: false })
        ));
    }

    #[test]
    fn a_shortcut_to_a_folder_is_shown_by_a_folder_unless_it_names_an_icon() {
        glint_win::com::sta();
        let dir = Scratch::new("icon-folder");
        // Named like a program: the shortcut notes that it is a folder.
        let folder = dir.join("tools.exe");
        std::fs::create_dir(&folder).expect("it is made");
        let green = dir.join("green.ico");
        std::fs::write(&green, icon_file(&icon(GREEN))).expect("it is written");
        let link = dir.join("it.lnk");
        make_shortcut(&link, &folder, Some((&green, 0)));
        assert_eq!(shown(&link), Some(GREEN));
        make_shortcut(&link, &folder, None);
        std::fs::remove_dir(&folder).expect("it is removed");
        assert!(matches!(outcome(Carrier::Shortcut, &link, 64), Some(Outcome::Folder)));
        // A folder with an icon of its own is told by that here too.
        of_folder::testing::folder(&folder, Some("IconResource=..\\green.ico,0"));
        assert_eq!(shown(&link), Some(GREEN));
    }

    #[test]
    fn a_shortcut_is_shown_by_the_icon_it_names_or_by_its_programs() {
        glint_win::com::sta();
        let dir = Scratch::new("icon-shortcut");
        let (red, green) = (dir.join("red.exe"), dir.join("green.ico"));
        std::fs::write(&red, program(false, &[(1, &icon(RED))])).expect("it is written");
        std::fs::write(&green, icon_file(&icon(GREEN))).expect("it is written");
        let note = dir.join("note.txt");
        std::fs::write(&note, "a note").expect("it is written");
        let slashes = PathBuf::from(green.to_str().expect("its path is Unicode").replace('\\', "/"));
        let link = dir.join("it.lnk");
        let cases: [(&Path, Option<(&Path, i32)>, _); 6] = [
            (&red, None, Some(RED)),
            (&red, Some((&green, 0)), Some(GREEN)),
            (&note, Some((&green, 0)), Some(GREEN)),
            (&note, Some((&slashes, 0)), Some(GREEN)),
            // The icon it names is gone.
            (&red, Some((&red, 7)), Some(RED)),
            (&note, None, None),
        ];
        for (target, icon, expected) in cases {
            make_shortcut(&link, target, icon);
            assert_eq!(shown(&link), expected, "{} with {icon:?}", target.display());
        }
        // What it leads to may have a picture in Windows.
        assert!(outcome(Carrier::Shortcut, &link, 64).is_none());
        for gone in ["gone.exe", "gone.png"] {
            make_shortcut(&link, &dir.join(gone), None);
            assert!(matches!(
                outcome(Carrier::Shortcut, &link, 64),
                Some(Outcome::Nothing { lasting: false })
            ));
        }
        // Windows isn't asked about a picture on another computer.
        make_shortcut(&link, Path::new(r"\\localhost\no such share\a.png"), None);
        assert!(matches!(
            outcome(Carrier::Shortcut, &link, 64),
            Some(Outcome::Nothing { lasting: true })
        ));
    }

    #[test]
    fn a_shortcut_can_have_a_variable_in_the_path_of_its_program() {
        glint_win::com::sta();
        let dir = Scratch::new("icon-variable");
        let path = dir.join("it.lnk");
        make_shortcut(&path, Path::new("%ComSpec%"), None);
        let link = Shortcut::new().expect("COM makes a shell link object");
        link.load(&path).expect("it loads");
        assert_eq!(link.raw_target(), Some("%ComSpec%".into()));
        assert!(shown(&path).is_some());
    }

    #[test]
    fn a_shortcut_to_an_app_is_shown_by_the_icon_windows_has_of_it() {
        glint_win::com::sta();
        let link = Shortcut::new().expect("COM makes a shell link object");
        // File Explorer is one of Windows' apps wherever there is a Start menu.
        if link.set_app("Microsoft.Windows.Explorer").is_err() {
            return;
        }
        let dir = Scratch::new("icon-app");
        let path = dir.join("it.lnk");
        link.save(&path).expect("the shortcut is saved");
        // There is nothing in its corner.
        assert_eq!(shown(&path), Some([0; 4]));
    }

    #[test]
    fn an_internet_shortcut_is_shown_by_the_icon_it_names() {
        let dir = Scratch::new("icon-link");
        let green = dir.join("green.ico");
        std::fs::write(&green, icon_file(&icon(GREEN))).expect("it is written");
        let link = dir.join("a game.url");
        let write = |icon: &str| {
            let text = format!("[InternetShortcut]\r\nURL=steam://rungameid/1\r\nIconIndex=0\r\nIconFile={icon}\r\n");
            std::fs::write(&link, text).expect("it is written");
        };
        write(&green.display().to_string());
        assert_eq!(shown(&link), Some(GREEN));
        write("https://example.com/favicon.ico");
        assert!(matches!(
            outcome(Carrier::WebLink, &link, 64),
            Some(Outcome::Nothing { lasting: true })
        ));
    }

    #[test]
    fn the_icon_an_internet_shortcut_names_is_read_from_its_text() {
        let text =
            "[DEFAULT]\nIconFile=no.ico\n[internetshortcut]\nurl=x\niconfile = \"C:\\a b\\c.dll\" \niconindex= -7\n";
        assert_eq!(icon_in_link(text), Some((r"C:\a b\c.dll", -7)));
        let other = "[InternetShortcut]\nURL=x\n[Other]\nIconFile=C:\\no.ico";
        assert_eq!(icon_in_link(other), None);
        assert_eq!(icon_in_link("IconFile=C:\\no.ico"), None);
        assert_eq!(
            icon_in_link("[InternetShortcut]\nIconFile=C:\\a.ico\nIconIndex=first"),
            Some((r"C:\a.ico", 0))
        );
    }

    /// A share that answers no one takes many seconds to say so: none of these is asked.
    #[test]
    fn what_a_shortcut_names_is_only_read_on_this_pc() {
        let started = Instant::now();
        for path in [
            r"\\192.0.2.1\share\x.ico",
            r"\\?\UNC\192.0.2.1\share\x.ico",
            r"\\?\C:\Windows\explorer.exe",
            r"\\.\pipe\x",
            "//192.0.2.1/share/x.ico",
            "file://192.0.2.1/share/x.ico",
            "https://example.com/x.ico",
            "explorer.exe",
            "C:explorer.exe",
            "",
        ] {
            let found = named(path.as_ref(), Which::Place(0), 48);
            assert!(matches!(found, Ok(None)), "{path}");
        }
        assert!(started.elapsed().as_secs() < 2, "nobody was asked");
        // A device isn't a file that ends.
        assert!(named(r"C:\nul".as_ref(), Which::Place(0), 48).is_err());
    }

    #[test]
    fn windows_own_programs_show_their_icons() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows says where it is"));
        for size in [16, 64, 256] {
            let found = of_file(&windows.join("explorer.exe"), Which::Place(0), size);
            let pixels = found.expect("it is read").expect("it has an icon");
            assert_eq!((pixels.width, pixels.height), (size, size));
            let (pixels, _) = pixels.bgra.as_chunks::<4>();
            assert!(pixels.iter().any(|pixel| pixel[3] == 0) && pixels.iter().any(|pixel| pixel[3] == 255));
        }
        // This library's icons are in a file beside it, or in it in older versions.
        let found = named(r"%SystemRoot%\System32\shell32.dll".as_ref(), Which::Place(3), 48);
        assert!(found.expect("it is read").is_some());
    }

    #[test]
    fn only_windows_own_files_have_their_icons_elsewhere() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows says where it is"));
        let other_case = windows.to_str().expect("its path is Unicode").to_uppercase();
        assert_eq!(
            resources_of(&Path::new(&other_case).join(r"System32\mstsc.exe")),
            Some(windows.join(r"SystemResources\mstsc.exe.mun"))
        );
        assert_eq!(resources_of(Path::new(r"D:\Tools\mstsc.exe")), None);
    }
}
