//! What a drop on a place or a folder in the tree does.
//!
//! A pure function from the row to its [`Target`], and from the target and the files being dragged to the
//! words on the drag picture ([`Under`]), so the rules are tested without a window.

use super::rows::Row;
use crate::drops::into_folder;
use crate::explorer::droppable;
use crate::platform::dragdrop::Under;
use glint_model::location::{Location, Place};
use std::path::PathBuf;

/// Where a drop on a row goes.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    /// Into this folder: copied, moved or linked, as the drop says.
    Folder(PathBuf),
    /// The Recycle Bin: the files are recycled, whatever the keys.
    Bin,
}

/// What a drop on `row` would do, or `None` for a row that takes no files: This PC (a title), Recent and
/// Gallery (views, not folders), and a pinned folder in an archive (read-only).
pub(super) fn target_of(row: &Row) -> Option<Target> {
    let place = match row {
        Row::Place(p) => &p.location,
        Row::Folder(f) => &f.location,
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
/// is nothing to do. `name` is the row's name as the person reads it.
pub(super) fn under(row: &Row, name: &str, dragged: &[PathBuf]) -> Option<Under> {
    match target_of(row)? {
        Target::Folder(dest) => dragged
            .iter()
            .any(|path| droppable(path, &dest))
            .then(|| into_folder(name, false)),
        Target::Bin => Some(into_folder(name, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::super::rows::{Folder, Glyph, Label, Place};
    use super::*;
    use glint_model::paths::{GALLERY, RECENT, RECYCLE_BIN};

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
            remote: None,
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
        assert_eq!(target_of(&Row::AddConnection), None);
    }

    #[test]
    fn files_already_in_the_folder_are_refused_and_the_bin_always_moves() {
        let dragged = vec![PathBuf::from("D:\\Work\\a.txt")];
        assert_eq!(under(&folder("D:\\Work"), "Work", &dragged), None, "already there");
        let into = under(&folder("D:\\Other"), "Other", &dragged);
        assert!(matches!(&into, Some(u) if u.name == "Other" && !u.always_move));
        let bin = under(&place(Glyph::RecycleBin, RECYCLE_BIN), "Recycle Bin", &dragged);
        assert!(matches!(&bin, Some(u) if u.always_move));
    }
}
