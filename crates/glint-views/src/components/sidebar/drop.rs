//! What a drop on a place, a folder in the tree or a section's title does.
//!
//! A pure function from the row to its [`Target`], and from the target and the files being dragged to the
//! words on the drag picture ([`Under`]), so the rules are tested without a window.

use super::rows::Row;
use crate::drops::into_folder;
use crate::explorer::droppable;
use crate::platform::dragdrop::Under;
use crate::t;
use glint_model::location::{Location, Place};
use glint_model::paths::RECYCLE_BIN;
use glint_model::sidebar::SidebarSection;
use std::path::{Path, PathBuf};

/// Where a drop on a row goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    /// Into this folder: copied, moved or linked, as the drop says.
    Folder(PathBuf),
    /// The Recycle Bin: the files are recycled, whatever the keys.
    Bin,
    /// This section of the sidebar: the files are pinned in it, and stay where they are.
    Pins(SidebarSection),
}

/// What a drop on `row` would do, or `None` for a row that takes no files: Recent and Gallery (views, not folders), a
/// pinned folder in an archive (read-only), a pinned file (a program opens them: `Sidebar::opens_in`), and a section's
/// title but for two: Pinned, and Quick access, which File Explorer pins to and which is there before anything is pinned.
pub(super) fn target_of(row: &Row) -> Option<Target> {
    let place = match row {
        Row::Place(p) if !p.is_file() => &p.location,
        Row::Folder(f) => &f.location,
        Row::Heading {
            section: section @ (SidebarSection::Pinned | SidebarSection::QuickAccess),
            ..
        } => return Some(Target::Pins(*section)),
        _ => return None,
    };
    match place {
        Location::Place(Place::RecycleBin) => Some(Target::Bin),
        Location::Disk(folder) => Some(Target::Folder(folder.clone())),
        Location::Place(_) | Location::Archive { .. } => None,
    }
}

/// The drag picture's words for dropping `dragged` on `row` named `name`, or `None` where the drop is
/// refused: the row takes nothing, or the files are already there (or are that folder or above it), so there
/// is nothing to do. `name` is the row's name as the person reads it. `pins` is whether there is one among them that can
/// be pinned.
pub(super) fn under(row: &Row, name: &str, dragged: &[PathBuf], pins: bool) -> Option<Under> {
    match target_of(row)? {
        Target::Folder(dest) => dragged
            .iter()
            .any(|path| droppable(path, &dest))
            .then(|| into_folder(name, &dest)),
        Target::Bin => Some(into_folder(name, Path::new(RECYCLE_BIN))),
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
        assert_eq!(target_of(&place(Glyph::Recent, RECENT)), None);
        assert_eq!(target_of(&place(Glyph::Gallery, GALLERY)), None);
        assert_eq!(
            target_of(&place(Glyph::Folder, "D:\\a.zip")),
            None,
            "an archive is read-only"
        );
        assert_eq!(
            target_of(&place(Glyph::File, "D:\\a.txt")),
            None,
            "a pinned file is no folder"
        );
        assert_eq!(target_of(&Row::AddConnection), None);
    }

    #[test]
    fn the_titles_of_pinned_and_quick_access_pin_what_is_dropped_on_them() {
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
            let says = under(&row, "Pinned", &dragged, true).expect("it is pinned");
            assert!(
                says.copy == words && says.moves == words && says.place == DropPlace::Aside,
                "nothing is moved: {says:?}"
            );
            assert_eq!(under(&row, "Pinned", &dragged, false), None, "it isn't there");
        }
        assert_eq!(target_of(&title(SidebarSection::ThisPc)), None);
    }

    #[test]
    fn files_already_in_the_folder_are_refused_and_the_bin_always_moves() {
        let dragged = vec![PathBuf::from("D:\\Work\\a.txt")];
        let under = |row: &Row, name| under(row, name, &dragged, false);
        assert_eq!(under(&folder("D:\\Work"), "Work"), None, "already there");
        let into = under(&folder("D:\\Other"), "Other");
        assert!(matches!(&into, Some(u) if u.name == "Other" && u.place == DropPlace::Folder { drive: "D:".into() }));
        let bin = under(&place(Glyph::RecycleBin, RECYCLE_BIN), "Recycle Bin");
        assert!(matches!(&bin, Some(u) if u.place == DropPlace::RecycleBin));
    }
}
