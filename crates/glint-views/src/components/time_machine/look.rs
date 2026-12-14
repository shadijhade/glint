//! Space on a historical row: Quick Look over Time Machine, showing that version of the file.
//!
//! The version is staged first (`glint_core::time_machine::stage_item` copies it out of the shadow copy into a
//! read-only temporary file, off the UI thread) and then shown in the box Quick Look is in ([`Look`]), a dialog of its
//! own, so Time Machine stays where it is underneath. Quick Look proper follows the explorer's selection, which has
//! nothing to do with a file that only exists in the past: here the arrows do nothing, and closing it gives the
//! keyboard back to the row.

use crate::components::preview::look::Look;
use crate::kit::prelude::*;
use glint_model::entries::{RawEntry, with_details};
use glint_model::time_machine::{RestoreSource, TimeEntry};
use std::path::PathBuf;

/// Whether a row's version can be looked at: a file, and one whose content still exists somewhere (a moved
/// file the journal only remembers has none).
pub(super) fn can_look(entry: &TimeEntry) -> bool {
    !entry.dir && !matches!(entry.restore, RestoreSource::UsnMoved { now_path: None, .. })
}

/// Shows the staged file `staged`, which is `entry`'s historical version, in Quick Look over Time Machine.
pub(super) fn open(entry: &TimeEntry, staged: PathBuf, window: &mut Window, cx: &mut App) {
    let file = with_details(
        RawEntry {
            name: entry.name.clone().into(),
            path: Some(staged),
            dir: false,
            size: entry.size,
            modified: entry.modified,
            ..RawEntry::default()
        },
        "",
    );
    let look = cx.new(|cx| Look::new("time-machine-look", &file, window, cx));
    Look::open(&look, look.clone(), |_, _| None, window, cx);
}
