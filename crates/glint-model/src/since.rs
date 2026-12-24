//! What changed in a folder while it was closed.

use crate::entries::FileEntry;
use std::path::PathBuf;

/// Back sooner than this, a person knows what was there.
const AWAY_MS: i64 = 10 * 60 * 1000;
/// The most files worth pointing at.
const MOST: usize = 200;

/// The files of a folder that were written to since it was last open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangedSince {
    /// When it was last open, in Unix milliseconds.
    pub last: i64,
    /// The files, in the order they are listed in.
    pub files: Vec<PathBuf>,
}

/// Those of the files among `shown`, all that a folder shows, that were written to after it was `last` open. `None` where
/// that says nothing: it was open a moment before `now`, or it is no file, or all of them, or too many to go through.
///
/// A file that is copied or moved there keeps the time it was written, so it may be new and not be told of.
pub fn changed_since<'a>(shown: impl IntoIterator<Item = &'a FileEntry>, last: i64, now: i64) -> Option<ChangedSince> {
    if last <= 0 || now.saturating_sub(last) < AWAY_MS {
        return None;
    }
    let mut unchanged = false;
    let mut files = Vec::new();
    for entry in shown.into_iter().filter(|entry| !entry.dir) {
        // A time that is still to come is from a clock that was wrong.
        if entry.modified <= last || entry.modified > now {
            unchanged = true;
        } else if files.len() == MOST {
            return None;
        } else {
            files.push(entry.path.clone());
        }
    }
    (unchanged && !files.is_empty()).then_some(ChangedSince { last, files })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, with_details};

    const HOUR: i64 = 60 * 60 * 1000;
    const NOW: i64 = 1_000 * HOUR;
    const LAST: i64 = NOW - HOUR;

    fn entry(name: &str, dir: bool, modified: i64) -> FileEntry {
        let raw = RawEntry {
            name: name.into(),
            dir,
            modified,
            ..RawEntry::default()
        };
        with_details(raw, "C:\\a")
    }

    fn names(shown: &[FileEntry], last: i64) -> Option<Vec<String>> {
        let changed = changed_since(shown, last, NOW)?;
        assert_eq!(changed.last, last);
        let names = changed.files.iter().filter_map(|path| path.file_name());
        Some(names.map(|name| name.display().to_string()).collect())
    }

    #[test]
    fn the_files_written_to_since_the_folder_was_open_are_told_of() {
        let shown = [
            entry("folder", true, NOW - 1),
            entry("old.txt", false, LAST),
            entry("new.txt", false, LAST + 1),
            entry("later.txt", false, NOW),
            entry("wrong clock.txt", false, NOW + HOUR),
        ];
        assert_eq!(
            names(&shown, LAST),
            Some(vec!["new.txt".to_string(), "later.txt".to_string()])
        );
        assert_eq!(names(&shown, NOW - AWAY_MS + 1), None, "it was open a moment ago");
        assert_eq!(names(&shown, 0), None, "it was never open");
        assert_eq!(
            names(&shown[..2], LAST),
            None,
            "a folder's own time says little of what is in it"
        );
        assert_eq!(names(&shown[2..4], LAST), None, "all of them changed");
    }

    #[test]
    fn too_many_files_to_go_through_are_not_told_of() {
        let mut shown = vec![entry("old.txt", false, LAST)];
        shown.extend((0..MOST).map(|n| entry(&format!("{n}.txt"), false, NOW)));
        assert_eq!(names(&shown, LAST).map(|names| names.len()), Some(MOST));
        shown.push(entry("one more.txt", false, NOW));
        assert_eq!(names(&shown, LAST), None);
    }
}
