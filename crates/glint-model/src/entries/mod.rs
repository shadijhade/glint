//! File entries: their attributes, sort orders (natural order), matching and filters, and the decoder for
//! the binary listing format the core writes (`encode_listing` and `encode_items` in fsx.rs).

use crate::archives::{is_browsed_ext, is_on_request_ext};
use crate::paths::join_path;
use serde::{Deserialize, Serialize};

mod filter;
mod sort;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub use filter::prop_test_now;
pub use filter::{
    EntryTest, FactsTest, has_filter_or_path, has_marks_filter, has_prop_filter, matcher, matcher_at, matcher_marks,
    prop_test, terms,
};
#[cfg(test)]
pub use sort::merge_sorted;
pub use sort::{
    FactsOf, MarkReads, MarksOf, Reads, SizeOf, Sort, SortKey, TakenOf, by_name, entry_order, entry_order_by,
    natural_compare, sort_entries,
};

/// Windows `FILE_ATTRIBUTE`_* bits the explorer cares about, and some of Glint's own (Windows doesn't use them).
pub mod attr {
    pub const READONLY: u32 = 0x1;
    pub const HIDDEN: u32 = 0x2;
    pub const SYSTEM: u32 = 0x4;
    /// The directory bit the listings set on every folder.
    pub const DIRECTORY: u32 = 0x10;
    pub const REPARSE_POINT: u32 = 0x400;
    pub const OFFLINE: u32 = 0x1000;
    /// In an archive: password-protected.
    pub const ENCRYPTED: u32 = 0x4000;
    pub const RECALL_ON_OPEN: u32 = 0x40000;
    /// Cloud files (OneDrive...): always kept on this device.
    pub const PINNED: u32 = 0x80000;
    /// Cloud files: only online, their space freed up.
    pub const UNPINNED: u32 = 0x0010_0000;
    pub const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    /// Glint's: a cloud file (OneDrive...) that's synced, or on its way (fsx.rs).
    pub const CLOUD: u32 = 0x0080_0000;
    /// Glint's: a cloud file that isn't in sync yet: changed here, or never uploaded.
    pub const CLOUD_PENDING: u32 = 0x0100_0000;
    /// In the Recycle Bin: its path is its file there, its `origin` the folder it was deleted from (see recycle.rs).
    pub const RECYCLED: u32 = 0x0800_0000;
    /// Compressed with a method Glint can't read.
    pub const UNREADABLE: u32 = 0x1000_0000;
    /// In a zip or 7z archive: read-only, and extracted to be opened (see archive/tree.rs).
    pub const IN_ARCHIVE: u32 = 0x4000_0000;
    /// Listed from instant search's index, in a folder Windows keeps closed to this account: read-only, and it
    /// can't be opened (see index.rs).
    pub const CLOSED: u32 = 0x8000_0000;
}

/// What the Date taken sort and property filters (width:, taken:, artist:...) read of a photo, video or song.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaFacts {
    /// Milliseconds since the Unix epoch.
    pub taken: Option<i64>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Seconds.
    pub duration: Option<f64>,
    /// As the file has them (filters compare them in lower case).
    pub camera: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// `FileEntry::ext_at` of an entry with no extension.
pub const NO_EXT: u16 = u16::MAX;

/// Where the extension of a lowercased name starts: after its last dot, unless the dot starts the name
/// (".gitignore") or the entry is a folder. `NO_EXT` when there is none or the offset doesn't fit.
#[must_use]
pub fn ext_start(lower: &str, dir: bool) -> u16 {
    match lower.rfind('.') {
        Some(dot) if !dir && dot > 0 => u16::try_from(dot + 1).ok().filter(|&at| at != NO_EXT).unwrap_or(NO_EXT),
        _ => NO_EXT,
    }
}

/// One file or folder in a listing.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub dir: bool,
    /// Bytes.
    pub size: u64,
    /// Last write time, ms since the Unix epoch (0 when unknown).
    pub modified: i64,
    pub attrs: u32,
    /// Lowercased name, for sorting and filtering.
    pub lower: String,
    /// Where the extension starts in `lower` (see `ext()`); `NO_EXT` for folders and names without one.
    pub ext_at: u16,
    /// In the Recycle Bin: the folder it was deleted from (`modified` is when).
    pub origin: Option<String>,
}

impl FileEntry {
    /// Lowercased extension without the dot; "" for folders and names without one. (A slice of `lower`.)
    #[must_use]
    pub fn ext(&self) -> &str {
        self.lower.get(usize::from(self.ext_at)..).unwrap_or("")
    }
}

/// An entry as the backend sends it; listings leave out the path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawEntry {
    pub name: String,
    pub path: Option<String>,
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
    pub attrs: u32,
    pub origin: Option<String>,
}

/// Fills in path, lower and ext. The raw entry's strings move into the result, so nothing is copied.
#[must_use]
pub fn with_details(raw: RawEntry, dir: &str) -> FileEntry {
    let path = raw.path.unwrap_or_else(|| join_path(dir, &raw.name));
    let lower = raw.name.to_lowercase();
    // A dot at 0 (".gitignore") starts the name, it doesn't start an extension.
    let ext_at = ext_start(&lower, raw.dir);
    FileEntry {
        name: raw.name,
        path,
        dir: raw.dir,
        size: raw.size,
        modified: raw.modified,
        attrs: raw.attrs,
        lower,
        ext_at,
        origin: raw.origin,
    }
}

/// A file entry from a name (a trailing `/` makes it a folder), in `C:\x`, for the tests.
#[cfg(test)]
pub(crate) fn entry(name: &str) -> FileEntry {
    let (name, dir) = name.strip_suffix('/').map_or((name, false), |n| (n, true));
    with_details(
        RawEntry {
            name: name.into(),
            dir,
            ..RawEntry::default()
        },
        "C:\\x",
    )
}

/// Where a folder in an archive is: the archive opened like a folder.
#[derive(Clone, Debug, PartialEq)]
pub struct InArchive {
    /// The archive's own path (an archive in an archive included), the start of the folder's.
    pub path: String,
    /// The archive file on disk everything is in (the same, unless archives nest).
    pub outer: String,
    /// The format's label ("zip", "tar.gz", "disk image"…).
    pub format: &'static str,
    /// Files and folders in the whole archive.
    pub entries: u32,
    /// Its list of entries was already in memory; otherwise it took `read_ms` to read.
    pub cached: bool,
    pub read_ms: f64,
}

/// An archive file (on disk or in another archive) Enter opens like a folder: a zip, a 7z...
#[must_use]
pub fn is_archive_file(e: &FileEntry) -> bool {
    !e.dir && is_browsed_ext(e.ext())
}

/// A file that's an archive by another name (a .docx, a .jar...): Enter opens it in its app, "Open as archive"
/// looks inside.
#[must_use]
pub fn is_browsable(e: &FileEntry) -> bool {
    !e.dir && is_on_request_ext(e.ext())
}

/// Something inside an archive: read-only, and extracted to be opened or copied.
#[must_use]
pub fn is_archived(e: &FileEntry) -> bool {
    e.attrs & attr::IN_ARCHIVE != 0
}

/// Listed from the index, in a folder Windows keeps closed to this account: read-only, and it can't be opened.
#[must_use]
pub fn is_closed(e: &FileEntry) -> bool {
    e.attrs & attr::CLOSED != 0
}

/// In the Recycle Bin: restored, or deleted for good, but not opened or changed where it is.
#[must_use]
pub fn is_recycled(e: &FileEntry) -> bool {
    e.attrs & attr::RECYCLED != 0
}

/// In an archive, but can't be extracted: password-protected, or compressed in a way Glint can't read.
#[must_use]
pub fn is_locked(e: &FileEntry) -> bool {
    e.attrs & (attr::ENCRYPTED | attr::UNREADABLE) != 0
}

/// Hidden (the Windows attribute).
#[must_use]
pub fn is_hidden(e: &FileEntry) -> bool {
    e.attrs & attr::HIDDEN != 0
}

/// OneDrive-style placeholders: reading them would start a download.
#[must_use]
pub fn is_online_only(e: &FileEntry) -> bool {
    e.attrs & (attr::OFFLINE | attr::RECALL_ON_OPEN | attr::RECALL_ON_DATA_ACCESS) != 0
}

/// A cloud file's state (OneDrive's, Dropbox's...), as File Explorer's Status column shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudState {
    Pending,
    Online,
    Kept,
    Local,
}

/// The cloud state of an entry, or `None` when it isn't a cloud file.
#[must_use]
pub fn cloud_state(e: &FileEntry) -> Option<CloudState> {
    if e.attrs & attr::CLOUD_PENDING != 0 {
        return Some(CloudState::Pending);
    }
    // Online only, or on its way here when it's to be kept on this device.
    if is_online_only(e) {
        return Some(if e.attrs & attr::PINNED != 0 {
            CloudState::Pending
        } else {
            CloudState::Online
        });
    }
    if e.attrs & attr::PINNED != 0 {
        return Some(CloudState::Kept);
    }
    if e.attrs & (attr::CLOUD | attr::UNPINNED) != 0 {
        Some(CloudState::Local)
    } else {
        None
    }
}

/// In a cloud-synced folder (OneDrive...): synced, on its way, or kept on this device or only online.
#[must_use]
pub fn is_cloud_file(e: &FileEntry) -> bool {
    cloud_state(e).is_some()
}

/// How an item in one pane differs from the matching name in the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffStatus {
    Unique,
    Newer,
    Older,
    Differ,
    Same,
}

/// Compares an item in one pane with the matching name in the other pane (`other`). Allows a 2-second timestamp
/// tolerance for FAT/archive rounding when sizes match.
#[must_use]
pub fn compare_entries(
    own: &FileEntry,
    other: Option<&FileEntry>,
    own_dir_size: Option<u64>,
    other_dir_size: Option<u64>,
) -> DiffStatus {
    let Some(other) = other.filter(|o| o.dir == own.dir) else {
        return DiffStatus::Unique;
    };
    if own.dir {
        return match (own_dir_size, other_dir_size) {
            (Some(a), Some(b)) if a != b => DiffStatus::Differ,
            _ => DiffStatus::Same,
        };
    }
    if own.modified > 0 && other.modified > 0 && own.modified.abs_diff(other.modified) > 2000 {
        return if own.modified > other.modified {
            DiffStatus::Newer
        } else {
            DiffStatus::Older
        };
    }
    if own.size != other.size {
        return DiffStatus::Differ;
    }
    DiffStatus::Same
}
