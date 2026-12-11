//! Pure data model and diff logic for the Live Folder Time-Machine Scrubber.
//!
//! Unifies Windows' shadow copies (VSS) and the NTFS USN journal into a single timeline of [`Moment`]s and
//! [`TimeEntry`] diffs.

use crate::entries::{FileEntry, natural_compare};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

/// Which history provider produced a [`Moment`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MomentSource {
    /// A Volume Shadow Copy snapshot.
    VssShadow,
    /// A day of changes read from the NTFS USN journal.
    UsnActivity,
}

/// What a [`Moment`] is, which the window names it by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MomentKind {
    /// A shadow copy whose time is VSS's own.
    RestorePoint,
    /// A shadow copy found by its name, whose time is that of its newest entry.
    ShadowCopy,
    /// A day of changes read from the NTFS USN journal.
    JournalDay,
}

impl MomentKind {
    /// The provider that produces moments of this kind.
    #[must_use]
    pub const fn source(self) -> MomentSource {
        match self {
            MomentKind::RestorePoint | MomentKind::ShadowCopy => MomentSource::VssShadow,
            MomentKind::JournalDay => MomentSource::UsnActivity,
        }
    }
}

/// One historical point in time for a folder across all available history providers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moment {
    /// Identifies the moment within its source, so `(source, id)` is unique.
    pub id: String,
    /// Unix milliseconds: when the snapshot was taken, or the journal's last change of its day.
    pub timestamp_ms: i64,
    /// What it is, which also says the provider that produced it.
    pub kind: MomentKind,
    /// A second line about it, such as the drive or the number of changes.
    pub detail: String,
    /// The folder's path inside the snapshot, or `None` for a journal moment.
    pub shadow_path: Option<String>,
}

/// How an entry at a past [`Moment`] compares to the live folder today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EntryDelta {
    /// Matches the live entry.
    Unchanged,
    /// Missing from the live folder.
    Deleted,
    /// Different from the live entry in size or modification time, or in being a folder.
    Modified {
        /// The live entry's size, in bytes.
        now_size: u64,
        /// The live entry's last write time, in milliseconds since the Unix epoch.
        now_modified: i64,
    },
    /// In the live folder but not at that moment.
    AddedSince,
}

/// Where to recover or stage an item from when restoring or comparing against today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreSource {
    /// A path inside a shadow copy.
    ShadowPath(PathBuf),
    /// A journal record of an item that was moved or deleted.
    UsnMoved {
        /// Where the item is now, or `None` when it is gone.
        now_path: Option<PathBuf>,
        /// Where the item was.
        was_path: PathBuf,
    },
}

/// One file or folder as it appeared at a past [`Moment`], paired with its delta vs today.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimeEntry {
    /// The name as listed at that moment.
    pub name: String,
    /// Whether the entry is a folder.
    pub dir: bool,
    /// Bytes at that moment.
    pub size: u64,
    /// Last write time at that moment, in milliseconds since the Unix epoch, 0 when unknown.
    pub modified: i64,
    /// How the entry compares to the live folder.
    pub delta: EntryDelta,
    /// Where to recover it from.
    pub restore: RestoreSource,
}

/// Diffs a historical listing (`then`) against the live folder (`now`), tagging deleted, modified,
/// and unchanged entries using case-insensitive Windows filename matching.
///
/// Deleted and modified entries come before unchanged entries, each group ordered folders-first
/// then naturally by name.
pub fn diff_entries(
    then: &[FileEntry],
    now: &[FileEntry],
    make_restore: impl Fn(&FileEntry) -> RestoreSource,
) -> Vec<TimeEntry> {
    let mut now_by_name: HashMap<String, &FileEntry> = HashMap::with_capacity(now.len());
    for entry in now {
        now_by_name.insert(entry.name.to_lowercase(), entry);
    }

    let mut out = Vec::with_capacity(then.len());
    for old in then {
        let key = old.name.to_lowercase();
        let delta = match now_by_name.get(&key) {
            None => EntryDelta::Deleted,
            Some(cur) if cur.dir != old.dir => EntryDelta::Modified {
                now_size: cur.size,
                now_modified: cur.modified,
            },
            Some(cur) if !old.dir && (cur.size != old.size || (old.modified > 0 && cur.modified != old.modified)) => {
                EntryDelta::Modified {
                    now_size: cur.size,
                    now_modified: cur.modified,
                }
            }
            Some(_) => EntryDelta::Unchanged,
        };
        out.push(TimeEntry {
            name: old.name.clone(),
            dir: old.dir,
            size: old.size,
            modified: old.modified,
            delta,
            restore: make_restore(old),
        });
    }

    out.sort_by(|a, b| {
        delta_rank(&a.delta)
            .cmp(&delta_rank(&b.delta))
            .then_with(|| b.dir.cmp(&a.dir))
            .then_with(|| natural_compare(&a.name, &b.name))
    });
    out
}

fn delta_rank(delta: &EntryDelta) -> u8 {
    match delta {
        EntryDelta::Deleted => 0,
        EntryDelta::Modified { .. } => 1,
        EntryDelta::AddedSince => 2,
        EntryDelta::Unchanged => 3,
    }
}

/// Returns `(deleted, modified, unchanged)` counts for a moment's diffed entries.
#[must_use]
pub fn summarize_entries(entries: &[TimeEntry]) -> (usize, usize, usize) {
    let (mut deleted, mut modified, mut unchanged) = (0usize, 0usize, 0usize);
    for entry in entries {
        match entry.delta {
            EntryDelta::Deleted => deleted += 1,
            EntryDelta::Modified { .. } => modified += 1,
            EntryDelta::Unchanged => unchanged += 1,
            EntryDelta::AddedSince => {}
        }
    }
    (deleted, modified, unchanged)
}

/// Sorts [`Moment`]s newest-first and deduplicates identical `(source, id)` entries.
#[must_use]
pub fn merge_moments(mut moments: Vec<Moment>) -> Vec<Moment> {
    moments.sort_by(|a, b| b.timestamp_ms.cmp(&a.timestamp_ms).then_with(|| a.id.cmp(&b.id)));
    let mut seen: HashSet<(MomentSource, String)> = HashSet::with_capacity(moments.len());
    moments.retain(|m| seen.insert((m.kind.source(), m.id.clone())));
    moments
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, with_details};

    fn entry(name: &str, dir: bool, size: u64, modified: i64) -> FileEntry {
        with_details(
            RawEntry {
                name: name.into(),
                dir,
                size,
                modified,
                ..RawEntry::default()
            },
            r"C:\Proj",
        )
    }

    #[test]
    fn diffs_deleted_modified_and_unchanged_case_insensitively_with_unicode() {
        let then = vec![
            entry("docs", true, 0, 1000),
            entry("Report.pdf", false, 500, 1000),
            entry("تقرير.docx", false, 800, 2000),
            entry("old_notes.txt", false, 120, 1000),
        ];
        let now = vec![
            entry("docs", true, 0, 1000),
            entry("report.pdf", false, 500, 1000),
            entry("تقرير.docx", false, 950, 3000),
            entry("brand_new.md", false, 50, 4000),
        ];
        let diff = diff_entries(&then, &now, |e| RestoreSource::ShadowPath(e.path.clone()));
        assert_eq!(summarize_entries(&diff), (1, 1, 2));
        assert_eq!(diff[0].name, "old_notes.txt");
        assert_eq!(diff[0].delta, EntryDelta::Deleted);
        assert_eq!(diff[1].name, "تقرير.docx");
        assert_eq!(
            diff[1].delta,
            EntryDelta::Modified {
                now_size: 950,
                now_modified: 3000
            }
        );
        assert_eq!(diff[2].name, "docs");
        assert_eq!(diff[2].delta, EntryDelta::Unchanged);
        assert_eq!(diff[3].name, "Report.pdf");
        assert_eq!(diff[3].delta, EntryDelta::Unchanged);
    }

    #[test]
    fn merges_and_deduplicates_moments_newest_first() {
        let m = |id: &str, ts: i64, kind: MomentKind| Moment {
            id: id.into(),
            timestamp_ms: ts,
            kind,
            detail: String::new(),
            shadow_path: None,
        };
        let merged = merge_moments(vec![
            m("c1", 100, MomentKind::RestorePoint),
            m("c2", 300, MomentKind::RestorePoint),
            // The same shadow copy again: one source and one id, whatever its kind.
            m("c1", 100, MomentKind::ShadowCopy),
            m("c3", 200, MomentKind::JournalDay),
            m("c2", 300, MomentKind::JournalDay),
        ]);
        let ids: Vec<(&str, MomentSource)> = merged.iter().map(|x| (x.id.as_str(), x.kind.source())).collect();
        assert_eq!(
            ids,
            [
                ("c2", MomentSource::VssShadow),
                ("c2", MomentSource::UsnActivity),
                ("c3", MomentSource::UsnActivity),
                ("c1", MomentSource::VssShadow),
            ]
        );
    }
}
