//! What a drop on a place, a folder in the tree, a section's title, a label or a tag does.
//!
//! A function from the row to its [`Target`], and one from the target and the files being dragged to the words on the drag
//! picture ([`Under`]), so the rules are tested without a window.

use super::rows::Row;
use crate::components::dragged_mark::{DraggedMark, markable};
use crate::drops::{self, are_taken, into_folder};
use crate::platform::dragdrop::Under;
use crate::t;
use glint_model::location::{Location, Place};
use glint_model::paths::RECYCLE_BIN;
use glint_model::sidebar::SidebarSection;
use gpui_kit::{App, Pixels, Point};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Where the files that are being dragged are over the sidebar.
///
/// A folder that opens meanwhile puts its rows in under them, and what is at the pointer then isn't what they were brought to.
/// They stay with the row they were over, wherever that is now, until they move on and a person can have seen it. Until then
/// no other row takes them.
#[derive(Default)]
pub(super) struct Over {
    /// Which drag it is ([`drops::serial`]).
    drag: usize,
    /// The row they are over ([`Row::key`]), and where they are.
    row: Option<(String, Point<Pixels>)>,
    /// When the rows moved under them, while that counts.
    shifted: Option<Instant>,
    /// Another row was brought under them since, and is asked about later.
    asks: bool,
}

impl Over {
    /// Lets go of what was so in another drag.
    fn refresh(&mut self, cx: &App) {
        let drag = drops::serial(cx);
        if self.drag != drag {
            *self = Self {
                drag,
                ..Self::default()
            };
        }
    }

    /// The sidebar has other rows from now on.
    pub(super) fn rows_moved(&mut self, cx: &App) {
        self.refresh(cx);
        self.shifted = Some(cx.background_executor().now());
        self.asks = false;
    }

    /// Whether to ask later about a row that doesn't take them yet: once for each time that the rows moved.
    pub(super) fn asks_later(&mut self) -> bool {
        !std::mem::replace(&mut self.asks, true)
    }

    /// The files are at `at` now, wherever in the window that is.
    pub(super) fn moved_to(&mut self, at: Point<Pixels>, cx: &App) {
        self.refresh(cx);
        let is_away = self.row.as_ref().is_none_or(|(_, there)| drops::is_away(at, *there));
        if is_away && self.shifted.is_some_and(|since| drops::can_be_seen(since, cx)) {
            self.shifted = None;
        }
    }

    /// Whether files at `at` are over the row called `key`, which is under them (`is_under`) or not.
    pub(super) fn is_on(&self, key: &str, at: Point<Pixels>, is_under: bool) -> bool {
        if self.shifted.is_none() {
            return is_under;
        }
        let row = self.row.as_ref().filter(|(row, _)| row == key);
        row.is_some_and(|(_, there)| is_under || !drops::is_away(at, *there))
    }

    /// The row called `key` has them at `at`.
    pub(super) fn stand_on(&mut self, key: &str, at: Point<Pixels>) {
        if self.shifted.is_none() {
            self.row = Some((key.to_owned(), at));
        }
    }

    /// Whether the row they are over may be elsewhere than under them.
    pub(super) fn is_shifted(&self, cx: &App) -> bool {
        self.shifted.is_some() && self.drag == drops::serial(cx)
    }
}

/// Where a drop on a row goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    /// Into this folder: copied, moved or linked, as the drop says. In an archive they are added, if it takes files.
    Folder(PathBuf),
    /// The Recycle Bin: the files are recycled, whatever the keys.
    Bin,
    /// This section of the sidebar: the files are pinned in it, and stay where they are.
    Pins(SidebarSection),
    /// A label or a tag: the files get it, and stay where they are.
    Mark(DraggedMark),
}

/// What a drop on `row` would do, or `None` for a row that takes no files: Recent and Gallery (views, not folders), a
/// pinned file but for a zip or a 7z (a program opens them: `Sidebar::opens_in`), and a section's title but for two:
/// Pinned, and Quick access, which File Explorer pins to and which is there before anything is pinned. A label and a tag
/// are only asked while the settings have them take files ([`Sidebar::marks_files`](super::Sidebar::marks_files)).
pub(super) fn target_of(row: &Row) -> Option<Target> {
    let place = match row {
        Row::Place(p) if row.opener().is_none() => &p.location,
        Row::Folder(f) => &f.location,
        Row::Heading {
            section: section @ (SidebarSection::Pinned | SidebarSection::QuickAccess),
            ..
        } => return Some(Target::Pins(*section)),
        Row::Label(label) => return Some(Target::Mark(DraggedMark::label(&label.name, label.color))),
        Row::Tag(tag) => return Some(Target::Mark(DraggedMark::tag(&tag.name))),
        _ => return None,
    };
    match place {
        Location::Place(Place::RecycleBin) => Some(Target::Bin),
        // What is put on a phone goes into one of its storages.
        Location::Device(_) if place.keeper().is_some() => None,
        Location::Disk(folder) | Location::Device(folder) => Some(Target::Folder(folder.clone())),
        Location::Archive { .. } => Some(Target::Folder(place.to_path_buf())),
        Location::Place(_) => None,
    }
}

/// The drag picture's words for dropping `dragged` on `row` named `name`, or `None` where the drop is
/// refused: the row takes nothing, or the files are already there (or are that folder or above it), so there
/// is nothing to do. `name` is the row's name as the person reads it. `pins` is whether there is one among them that can
/// be pinned.
pub(super) fn under(row: &Row, name: &str, dragged: &[PathBuf], pins: bool, cx: &App) -> Option<Under> {
    match target_of(row)? {
        Target::Folder(dest) => are_taken(dragged, &dest, cx).then(|| into_folder(name, &dest, cx)),
        Target::Bin => Some(into_folder(name, Path::new(RECYCLE_BIN), cx)),
        Target::Mark(mark) => markable(dragged, cx).next().map(|_| mark.under()),
        // Nothing is copied or moved, whichever the keys say.
        Target::Pins(section) => pins.then(|| {
            let says = if section == SidebarSection::QuickAccess {
                t!("Pin to Quick access")
            } else {
                t!("Pin to sidebar")
            };
            Under {
                copy: says.to_string(),
                moves: says.to_string(),
                ..Under::default()
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::rows::{Folder, Glyph, Label, Place};
    use super::*;
    use crate::platform::dragdrop::DropPlace;
    use glint_model::paths::{GALLERY, RECENT};
    use gpui_kit::TestAppContext;

    fn place(glyph: Glyph, path: &str) -> Row {
        Row::Place(Place {
            glyph,
            label: Label::Plain("x".into()),
            location: Location::parse(path),
            active: false,
            detail: gpui_kit::SharedString::default(),
            tree: None,
            capacity: None,
            eject: None,
            added: None,
            gutter: false,
            tile: false,
        })
    }

    fn folder(path: &str) -> Row {
        Row::Folder(Folder {
            location: Location::parse(path),
            name: "x".into(),
            has: None,
            depth: 0,
            parent: Location::default(),
            open: false,
            loading: false,
            active: false,
        })
    }

    #[test]
    fn folders_drives_and_the_bin_take_files_and_views_do_not() {
        assert_eq!(
            target_of(&place(Glyph::Folder, "D:\\Work")),
            Some(Target::Folder(PathBuf::from("D:\\Work")))
        );
        assert_eq!(
            target_of(&folder("C:\\Users\\me\\Documents")),
            Some(Target::Folder(PathBuf::from("C:\\Users\\me\\Documents")))
        );
        assert_eq!(target_of(&place(Glyph::RecycleBin, RECYCLE_BIN)), Some(Target::Bin));
        let camera = r"shell:Devices\Pixel 8\Storage\DCIM";
        assert_eq!(
            target_of(&place(Glyph::Folder, camera)),
            Some(Target::Folder(PathBuf::from(camera)))
        );
        assert_eq!(target_of(&place(Glyph::Folder, r"shell:Devices\Pixel 8")), None);
        assert_eq!(target_of(&place(Glyph::Recent, RECENT)), None);
        assert_eq!(target_of(&place(Glyph::Gallery, GALLERY)), None);
        assert_eq!(
            target_of(&place(Glyph::Folder, "D:\\a.zip")),
            Some(Target::Folder(PathBuf::from("D:\\a.zip"))),
            "the files over it tell whether it takes them"
        );
        for file in ["D:\\a.txt", "D:\\a.exe", "D:\\a.rar"] {
            assert_eq!(target_of(&place(Glyph::File, file)), None, "a pinned file is no folder");
        }
        assert_eq!(
            target_of(&place(Glyph::File, "D:\\a.zip")),
            Some(Target::Folder(PathBuf::from("D:\\a.zip"))),
            "but files are added to a zip"
        );
        assert_eq!(target_of(&Row::AddConnection), None);
    }

    #[gpui_kit::test]
    fn the_titles_of_pinned_and_quick_access_pin_what_is_dropped_on_them(cx: &mut TestAppContext) {
        let title = |section| Row::Heading {
            section,
            link: None,
            active: false,
            first: false,
            folded: None,
            tiles: None,
        };
        let dragged = [PathBuf::from("D:\\Work")];
        for (section, words) in [
            (SidebarSection::Pinned, "Pin to sidebar"),
            (SidebarSection::QuickAccess, "Pin to Quick access"),
        ] {
            let row = title(section);
            let says = cx.update(|cx| under(&row, "Pinned", &dragged, true, cx));
            let says = says.expect("it is pinned");
            assert!(
                says.copy == words && says.moves == words && says.place == DropPlace::Aside,
                "nothing is moved: {says:?}"
            );
            let says = cx.update(|cx| under(&row, "Pinned", &dragged, false, cx));
            assert_eq!(says, None, "it isn't there");
        }
        assert_eq!(target_of(&title(SidebarSection::ThisPc)), None);
    }

    #[gpui_kit::test]
    fn files_already_in_the_folder_are_refused_and_the_bin_always_moves(cx: &mut TestAppContext) {
        let dragged = vec![PathBuf::from("D:\\Work\\a.txt")];
        let under = |row: &Row, name: &str| cx.update(|cx| under(row, name, &dragged, false, cx));
        assert_eq!(under(&folder("D:\\Work"), "Work"), None, "already there");
        let into = under(&folder("D:\\Other"), "Other");
        assert!(matches!(&into, Some(u) if u.name == "Other" && u.place == DropPlace::Folder { drive: "D:".into() }));
        let bin = under(&place(Glyph::RecycleBin, RECYCLE_BIN), "Recycle Bin");
        assert!(matches!(&bin, Some(u) if u.place == DropPlace::RecycleBin));
    }
}
