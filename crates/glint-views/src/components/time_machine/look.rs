//! Space on a historical row: Quick Look over Time Machine, showing that version of the file.
//!
//! The version is staged first (`glint_core::time_machine::stage_item` copies it out of the shadow copy into a
//! read-only temporary file, off the UI thread) and then shown in the box Quick Look is in ([`Look`]), a dialog of its
//! own, so Time Machine stays where it is underneath. Quick Look proper follows the explorer's selection, which has
//! nothing to do with a file that only exists in the past: here the arrows do nothing, and closing it gives the
//! keyboard back to the row.

use crate::components::preview::look::Look;
use crate::kit::prelude::*;
use glint_core::time_machine::Staged;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::time_machine::{RestoreSource, TimeEntry};

/// Whether a row's version can be looked at: a file, and one whose content still exists somewhere (a moved
/// file the journal only remembers has none).
pub(super) fn can_look(entry: &TimeEntry) -> bool {
    !entry.dir && !matches!(entry.restore, RestoreSource::UsnMoved { now_path: None, .. })
}

/// `staged` as a file to preview, under `entry`'s name.
fn file_of(entry: &TimeEntry, staged: Staged) -> FileEntry {
    let raw = RawEntry {
        name: entry.name.clone().into(),
        path: Some(staged.path),
        dir: false,
        size: staged.size,
        modified: entry.modified,
        ..RawEntry::default()
    };
    with_details(raw, "")
}

/// Shows the staged file `staged`, which is `entry`'s historical version, in Quick Look over Time Machine.
pub(super) fn open(entry: &TimeEntry, staged: Staged, window: &mut Window, cx: &mut App) {
    let file = file_of(entry, staged);
    let look = cx.new(|cx| Look::new("time-machine-look", &file, window, cx));
    Look::open(&look, look.clone(), |_, _| None, window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::choose::{Body, View, choose};
    use glint_model::time_machine::EntryDelta;

    /// The journal knows no size of what it remembers, and a file without any is previewed as an empty one.
    #[test]
    fn a_photo_the_journal_remembers_is_a_photo() {
        let entry = TimeEntry {
            name: "photo.jpg".into(),
            dir: false,
            size: 0,
            modified: 0,
            delta: EntryDelta::Deleted,
            restore: RestoreSource::UsnMoved {
                now_path: Some(r"C:\now\photo.jpg".into()),
                was_path: r"C:\was\photo.jpg".into(),
            },
        };
        assert!(can_look(&entry));
        let staged = Staged {
            path: r"C:\now\photo.jpg".into(),
            size: 10,
        };
        assert_eq!(choose(&file_of(&entry, staged), View::File), Body::Picture);
    }
}
