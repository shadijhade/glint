//! The icon that Windows has for a type of file, as the program that the type belongs to brought it. Glint has pictures
//! of its own for the types it knows, but a person can have Windows' icons for those too ([`icon_of_type`]). All files of
//! any other, such as a game's or a seldom seen program's, are shown by their type's icon, unless Windows makes thumbnails
//! of them.

use super::file::Which;
use super::{Outcome, Pixels, named};
use crate::thumbs::win::makes_thumbnails;
use glint_model::file_types::is_known_name;
use glint_model::grid::icon_size;
use glint_model::num::nearest_f32;
use glint_win::shell::{associations, indirect_string};
use glint_win::volumes::NoDiskDialogs;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// How many types are remembered. A folder has a few, unless a program numbers its files after the dot.
const MOST_TYPES: usize = 500;

/// How Windows shows the files of the types asked about so far, by their extensions with the dot. It holds for the whole
/// run: when another program is chosen for a type, its icon shows at the next start.
static TYPES: Mutex<BTreeMap<String, Shown>> = Mutex::new(BTreeMap::new());

/// How Windows shows the files of a type.
enum Shown {
    /// Each by a picture of what is in it.
    Pictures,
    /// All by one icon.
    Icon(Icon),
}

/// A type's icon.
#[derive(Default)]
struct Icon {
    /// The file that has it, and which one it is there. `None` when Windows has none for the type.
    place: Option<(String, Which)>,
    /// What was read of it, by the size it was asked for at.
    read: BTreeMap<u32, Option<Pixels>>,
}

impl Shown {
    /// Asks Windows about the files with this `extension`.
    fn ask(extension: &str) -> Self {
        if makes_thumbnails(extension) {
            return Self::Pictures;
        }
        let place = associations::default_icon(OsStr::new(extension));
        Self::Icon(Icon {
            place: place.as_deref().and_then(place_of),
            ..Icon::default()
        })
    }
}

impl Icon {
    /// The icon at `size` pixels, or smaller when it is drawn for no such size. It is read once.
    fn at(&mut self, size: u32) -> Option<&Pixels> {
        let Self { place, read } = self;
        let icon = read.entry(size).or_insert_with(|| {
            let (file, which) = place.as_ref()?;
            named(file.as_ref(), *which, size).ok().flatten()
        });
        icon.as_ref()
    }
}

/// The icon that Windows has for the files with this `extension`, in lower case and without its dot, at most `size` pixels on
/// its long side. `None` where it has no more than a plain page for them. Nothing of it is kept, and reading it takes a while:
/// call it off the UI thread.
#[must_use]
pub fn icon_of_type(extension: &str, size: u32) -> Option<Pixels> {
    let _quiet = NoDiskDialogs::on_this_thread();
    let place = associations::default_icon(OsStr::new(&format!(".{extension}")))?;
    let (file, which) = place_of(&place)?;
    named(file.as_ref(), which, size).ok().flatten()
}

/// Whether the file at `path` is shown by the icon of its type, for which nothing of the file itself is needed.
pub(in crate::thumbs) fn is_shown_by(path: &Path) -> bool {
    extension_of(path).is_some_and(|extension| matches!(look_up(&mut types(), extension), Shown::Icon(_)))
}

/// What the file at `path` is shown by when [`is_shown_by`] says so, in the square of a thumbnail of `size` pixels.
pub(in crate::thumbs) fn outcome(path: &Path, size: u32) -> Option<Outcome> {
    let extension = extension_of(path)?;
    let started = Instant::now();
    let _quiet = NoDiskDialogs::on_this_thread();
    let mut types = types();
    let Shown::Icon(icon) = look_up(&mut types, extension) else {
        return None;
    };
    Some(match icon.at(icon_size(size)) {
        Some(pixels) => Outcome::Icon {
            pixels: pixels.clone(),
            ms: nearest_f32(started.elapsed().as_secs_f64() * 1000.0),
        },
        None => Outcome::Nothing { lasting: true },
    })
}

fn types() -> MutexGuard<'static, BTreeMap<String, Shown>> {
    TYPES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How files with this `extension` are shown, which Windows is asked once.
fn look_up(types: &mut BTreeMap<String, Shown>, extension: String) -> &mut Shown {
    if types.len() >= MOST_TYPES && !types.contains_key(&extension) {
        types.clear();
    }
    types
        .entry(extension)
        .or_insert_with_key(|extension| Shown::ask(extension))
}

/// The extension of the file at `path`, in lower case and with its dot, when Glint doesn't know the type.
fn extension_of(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let extension = path.extension()?.to_str()?;
    (!is_known_name(name)).then(|| format!(".{}", extension.to_lowercase()))
}

/// Where an icon is that Windows says as `text`: the path of a file, in quotes or not, and after a comma its place in
/// there, or below 0 its ID; or the name of a picture that an app from the Store has (`@{Package?ms-resource://…}`).
/// `None` for the plain page, which is what a type has that no program has claimed, and where each file has an icon of its
/// own in it (`%1`).
fn place_of(text: &str) -> Option<(String, Which)> {
    if text.starts_with("@{") {
        return Some((indirect_string(text).ok()?, Which::Place(0)));
    }
    let place = text
        .rsplit_once(',')
        .and_then(|(file, index)| Some((file, index.trim().parse::<i32>().ok()?)));
    let (file, index) = place.unwrap_or((text, 0));
    let file = file.trim().trim_matches('"');
    let name = file.rsplit(['\\', '/']).next()?;
    let is_plain = index == 0 && name.eq_ignore_ascii_case("shell32.dll");
    (!name.is_empty() && !file.contains("%1") && !is_plain).then(|| (file.to_owned(), index.into()))
}

#[cfg(test)]
mod tests {
    use super::super::file::testing::{icon_file, program};
    use super::super::picture::testing::png;
    use super::*;
    use crate::archive::extract::testing::Scratch;

    #[test]
    fn an_icons_place_is_read_as_windows_writes_it() {
        for (text, place) in [
            (
                r"C:\Windows\System32\msiexec.exe,0",
                Some((r"C:\Windows\System32\msiexec.exe", Which::Place(0))),
            ),
            (
                r"%SystemRoot%\regedit.exe,1",
                Some((r"%SystemRoot%\regedit.exe", Which::Place(1))),
            ),
            (
                r"C:\Apps\Handler.dll,-221",
                Some((r"C:\Apps\Handler.dll", Which::Id(221))),
            ),
            (
                r"C:\Apps\note book.ico",
                Some((r"C:\Apps\note book.ico", Which::Place(0))),
            ),
            (
                r#""C:\Apps\a, b\app.exe", 20"#,
                Some((r"C:\Apps\a, b\app.exe", Which::Place(20))),
            ),
            (
                r"C:\Apps\a, b\app.exe",
                Some((r"C:\Apps\a, b\app.exe", Which::Place(0))),
            ),
            // What each file has itself, and what is no type's own.
            ("%1", None),
            (r#""%1",0"#, None),
            (r"C:\WINDOWS\system32\shell32.dll,0", None),
            ("shell32.dll", None),
            ("", None),
            (r"C:\Apps\", None),
            (
                "@{No.Such.App_8wekyb3d8bbwe?ms-resource://No.Such.App/Files/Page.png}",
                None,
            ),
        ] {
            let place = place.map(|(file, which)| (file.to_owned(), which));
            assert_eq!(place_of(text), place, "{text}");
        }
        let drawn_by_windows = place_of(r"C:\Windows\System32\shell32.dll,-152");
        assert!(drawn_by_windows.is_some(), "another of the same file is a type's own");
    }

    #[test]
    fn only_a_type_that_glint_does_not_know_is_asked_about() {
        for (name, extension) in [
            ("Match 7.REPLAY", Some(".replay")),
            ("backup.tar.xyz", Some(".xyz")),
            ("photo.jpg", None),
            ("notes.txt", None),
            ("no extension", None),
            (".hidden", None),
        ] {
            assert_eq!(extension_of(Path::new(name)).as_deref(), extension, "{name}");
        }
    }

    #[test]
    fn a_types_icon_is_read_once_for_each_size() {
        let dir = Scratch::new("icon-of-type");
        let icon = |color| [(0, 32, png(256, color))];
        let (red, green) = (icon([255, 0, 0, 255]), icon([0, 255, 0, 255]));
        let app = dir.join("app.exe");
        std::fs::write(&app, program(true, &[(1, &red), (2, &green)])).expect("it is written");
        let mut second = Icon {
            place: place_of(&format!("\"{}\",1", app.display())),
            ..Icon::default()
        };
        let color = |pixels: Option<&Pixels>| pixels.map(|pixels| (pixels.width, pixels.bgra[..4].to_vec()));
        assert_eq!(color(second.at(48)), Some((48, vec![0, 255, 0, 255])));
        // The next file of the type is shown by what was read.
        std::fs::remove_file(&app).expect("it is gone");
        assert_eq!(color(second.at(48)), Some((48, vec![0, 255, 0, 255])));
        assert_eq!(color(second.at(32)), None, "a size not asked for before is read");

        let own = dir.join("type.ico");
        std::fs::write(&own, icon_file(&red)).expect("it is written");
        let mut from_a_file = Icon {
            place: place_of(&own.display().to_string()),
            ..Icon::default()
        };
        assert_eq!(color(from_a_file.at(48)), Some((48, vec![0, 0, 255, 255])));
        assert_eq!(color(Icon::default().at(48)), None, "a type no program has claimed");
    }

    #[test]
    fn windows_has_an_icon_for_a_type_that_glint_knows_too() {
        for size in [16, 48] {
            let icon = icon_of_type("dll", size).expect("every Windows has one for its libraries");
            assert_eq!((icon.width, icon.height), (size, size));
        }
        assert!(
            icon_of_type("glint-test-type", 48).is_none(),
            "the plain page is no type's own"
        );
    }

    #[test]
    fn many_types_are_not_all_remembered() {
        let mut types = BTreeMap::new();
        for n in 0..MOST_TYPES {
            types.insert(format!(".{n}"), Shown::Pictures);
        }
        assert!(
            matches!(look_up(&mut types, ".1".into()), Shown::Pictures),
            "it is one of them"
        );
        assert_eq!(types.len(), MOST_TYPES);
        look_up(&mut types, ".glint-test-type".into());
        assert_eq!(types.len(), 1);
    }
}
