//! File entries: their attributes, sort orders (natural order), matching and filters.

use crate::archives::{is_browsed_ext, is_on_request_ext};
use crate::location::Location;
use crate::paths::into_text;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};

mod filter;
mod sort;
#[cfg(test)]
mod tests;

pub use filter::{
    EntryTest, FactsTest, Span, extensions_kept, has_filter_or_path, has_marks_filter, has_prop_filter, is_filter_term,
    is_marks_term, is_path_term, is_prop_term, matcher, matcher_at, matcher_marks, prop_test, ready_query, terms,
    typed_without,
};
pub use sort::{
    CellOf, FactsOf, FoldersAt, MarkReads, MarksOf, Reads, SizeOf, Sort, SortKey, TakenOf, by_name, entry_order,
    entry_order_by, natural_compare, sort_entries,
};

/// Windows `FILE_ATTRIBUTE_*` bits that Glint reads, and some of Glint's own (Windows doesn't use them).
pub mod attr {
    /// `FILE_ATTRIBUTE_READONLY`.
    pub const READONLY: u32 = 0x1;
    /// `FILE_ATTRIBUTE_HIDDEN`.
    pub const HIDDEN: u32 = 0x2;
    /// `FILE_ATTRIBUTE_SYSTEM`.
    pub const SYSTEM: u32 = 0x4;
    /// The directory bit the listings set on every folder.
    pub const DIRECTORY: u32 = 0x10;
    /// `FILE_ATTRIBUTE_REPARSE_POINT`, set on symbolic links, junctions and cloud placeholders.
    pub const REPARSE_POINT: u32 = 0x400;
    /// `FILE_ATTRIBUTE_OFFLINE`, set when the data isn't available locally.
    pub const OFFLINE: u32 = 0x1000;
    /// In an archive: password-protected.
    pub const ENCRYPTED: u32 = 0x4000;
    /// `FILE_ATTRIBUTE_RECALL_ON_OPEN`, set when opening the file downloads it.
    pub const RECALL_ON_OPEN: u32 = 0x40000;
    /// Cloud files (OneDrive...): always kept on this device.
    pub const PINNED: u32 = 0x80000;
    /// Cloud files: only online, their space freed up.
    pub const UNPINNED: u32 = 0x0010_0000;
    /// `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS`, set when reading the file's data downloads it.
    pub const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    /// Any of the three: the data is only online, and reading it starts a download.
    pub const ONLINE_ONLY: u32 = OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS;
    /// Glint's: a cloud file (OneDrive...) that's synced, or on its way (fsx.rs).
    pub const CLOUD: u32 = 0x0080_0000;
    /// Glint's: a cloud file that isn't in sync yet: changed here, or never uploaded.
    pub const CLOUD_PENDING: u32 = 0x0100_0000;
    /// Glint's: a symbolic link or a junction, which leads to another file or folder (fsx.rs).
    pub const LINK: u32 = 0x0200_0000;
    /// On a phone, a camera or a player: no file on a disk, and copied from there to be opened (see device.rs).
    pub const ON_DEVICE: u32 = 0x0400_0000;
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
    /// The width in pixels.
    pub width: Option<u32>,
    /// The height in pixels.
    pub height: Option<u32>,
    /// Seconds.
    pub duration: Option<f64>,
    /// How many pictures a video shows in 1,000 seconds, as Windows counts them: 29970 is 29.97 a second.
    pub frame_rate: Option<u32>,
    /// As the file has them (filters compare them in lower case).
    pub camera: Option<String>,
    /// The artist from the file's tags.
    pub artist: Option<String>,
    /// The album from the file's tags.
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileEntry {
    /// The name as text, for the screen and the sort: U+FFFD stands for each unpaired surrogate.
    pub name: String,
    /// The path as Windows has it, unpaired surrogates included.
    pub path: PathBuf,
    /// Whether the entry is a folder.
    pub dir: bool,
    /// Bytes.
    pub size: u64,
    /// Last write time, ms since the Unix epoch (0 when unknown).
    pub modified: i64,
    /// The `FILE_ATTRIBUTE_*` bits, with Glint's own from [`attr`].
    pub attrs: u32,
    /// Lowercased name, for sorting and filtering.
    pub lower: String,
    /// Where the extension starts in `lower` (see `ext()`); `NO_EXT` for folders and names without one.
    pub ext_at: u16,
    /// In the Recycle Bin: the folder it was deleted from (`modified` is when).
    pub origin: Option<PathBuf>,
    /// What a file takes up on its disk, once the listing was asked for it.
    pub on_disk: OnDisk,
}

/// What a file takes up on its disk, where that is known. It is kept in the room of a number, as every row of a list has
/// one.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct OnDisk(Option<NonZeroU64>);

impl OnDisk {
    /// Nobody asked, or the place doesn't say: an archive, a phone.
    pub const UNKNOWN: Self = Self(None);

    /// So many bytes.
    #[must_use]
    pub const fn of(bytes: u64) -> Self {
        // One more than it is: a file may take up nothing.
        Self(NonZeroU64::new(bytes.saturating_add(1)))
    }

    /// The bytes, `None` where they aren't known.
    #[must_use]
    pub const fn bytes(self) -> Option<u64> {
        match self.0 {
            Some(kept) => Some(kept.get() - 1),
            None => None,
        }
    }
}

impl std::fmt::Debug for OnDisk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("OnDisk").field(&self.bytes()).finish()
    }
}

impl FileEntry {
    /// Lowercased extension without the dot; "" for folders and names without one. (A slice of `lower`.)
    #[must_use]
    pub fn ext(&self) -> &str {
        self.lower.get(usize::from(self.ext_at)..).unwrap_or("")
    }

    /// The same entry once it is at `path`.
    #[must_use]
    pub fn at(&self, path: PathBuf) -> Self {
        let raw = RawEntry {
            name: path.file_name().unwrap_or_default().to_owned(),
            path: Some(path),
            dir: self.dir,
            size: self.size,
            modified: self.modified,
            attrs: self.attrs,
            origin: self.origin.clone(),
            on_disk: self.on_disk,
        };
        // The path is given, so no folder is joined to the name.
        with_details(raw, "")
    }

    /// In the Recycle Bin: the path the item had, and gets back when it is restored.
    #[must_use]
    pub fn original_path(&self) -> Option<PathBuf> {
        self.origin.as_ref().map(|folder| folder.join(&self.name))
    }
}

/// An entry as the backend sends it; listings leave out the path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RawEntry {
    /// The name as Windows has it.
    pub name: OsString,
    /// The full path, or `None` in a listing, which leaves it out.
    pub path: Option<PathBuf>,
    /// Whether the entry is a folder.
    pub dir: bool,
    /// Bytes.
    pub size: u64,
    /// Last write time in milliseconds since the Unix epoch, 0 when unknown.
    pub modified: i64,
    /// The `FILE_ATTRIBUTE_*` bits, with Glint's own from [`attr`].
    pub attrs: u32,
    /// In the Recycle Bin, the folder the item was deleted from.
    pub origin: Option<PathBuf>,
    /// What a file takes up on its disk.
    pub on_disk: OnDisk,
}

/// Fills in path, lower and ext; an entry without a path is in `dir`. The raw entry's name and paths move into the
/// result, and a name that is valid Unicode becomes the text without a copy.
#[must_use]
pub fn with_details(raw: RawEntry, dir: impl AsRef<Path>) -> FileEntry {
    let path = raw.path.unwrap_or_else(|| child_path(dir.as_ref(), &raw.name));
    let name = into_text(raw.name);
    let lower = name.to_lowercase();
    // A dot at 0 (".gitignore") starts the name, it doesn't start an extension.
    let ext_at = ext_start(&lower, raw.dir);
    FileEntry {
        name,
        path,
        dir: raw.dir,
        size: raw.size,
        modified: raw.modified,
        attrs: raw.attrs,
        lower,
        ext_at,
        origin: raw.origin,
        on_disk: raw.on_disk,
    }
}

/// The path of the item `name` in the folder `dir`, as a listing makes it: joined with the separator
/// `paths::join_path` puts between them, with the units of both as they are.
#[must_use]
pub fn child_path(dir: &Path, name: &OsStr) -> PathBuf {
    // An ASCII byte stands only for itself in an `OsStr`, so the separators are found by their bytes.
    let units = dir.as_os_str().as_encoded_bytes();
    let separator = if matches!(units.last(), Some(b'\\' | b'/')) {
        ""
    } else if units.contains(&b'/') && !units.contains(&b'\\') {
        "/"
    } else {
        "\\"
    };
    let mut path = OsString::with_capacity(units.len() + separator.len() + name.len());
    path.push(dir);
    path.push(separator);
    path.push(name);
    PathBuf::from(path)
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
    /// Where the archive itself is (an archive in an archive included), which the folder's location starts with.
    pub path: Location,
    /// The archive file on disk everything is in (the archive itself, unless archives nest).
    pub outer: PathBuf,
    /// The format's label ("zip", "tar.gz", "disk image"…).
    pub format: &'static str,
    /// Files and folders in the whole archive.
    pub entries: u32,
    /// Its list of entries was already in memory; otherwise it took `read_ms` to read.
    pub cached: bool,
    /// Milliseconds the read took, when it wasn't cached.
    pub read_ms: f64,
}

/// An archive file (on disk or in another archive) Enter opens like a folder: a zip, a 7z... One on a phone opens as
/// any other file there, since it would be read back and forth.
#[must_use]
pub fn is_archive_file(e: &FileEntry) -> bool {
    !e.dir && !is_on_device(e) && is_browsed_ext(e.ext())
}

/// A file that's an archive by another name (a .docx, a .jar...): Enter opens it in its app, "Open as archive"
/// looks inside.
#[must_use]
pub fn is_browsable(e: &FileEntry) -> bool {
    !e.dir && !is_on_device(e) && is_on_request_ext(e.ext())
}

/// Something inside an archive: read-only, and extracted to be opened or copied.
#[must_use]
pub fn is_archived(e: &FileEntry) -> bool {
    e.attrs & attr::IN_ARCHIVE != 0
}

/// On a phone, a camera or a player: copied from there to be opened, and changed there only through Windows' shell.
#[must_use]
pub fn is_on_device(e: &FileEntry) -> bool {
    e.attrs & attr::ON_DEVICE != 0
}

/// No file on a disk, for Windows' file calls and for other apps: in an archive or on a phone. A copy has to be made
/// first.
#[must_use]
pub fn is_off_disk(e: &FileEntry) -> bool {
    is_archived(e) || is_on_device(e)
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

/// In an archive, but can't be extracted: password-protected, or compressed in a way Glint can't read. A file on a disk that
/// Windows encrypts (EFS) has the same bit as the first, and its owner reads it as any other.
#[must_use]
pub fn is_locked(e: &FileEntry) -> bool {
    is_archived(e) && e.attrs & (attr::ENCRYPTED | attr::UNREADABLE) != 0
}

/// A symbolic link or a junction: the file or folder it stands for is somewhere else.
#[must_use]
pub fn is_link(e: &FileEntry) -> bool {
    e.attrs & attr::LINK != 0
}

/// Two files as they stand side by side when they are compared: the older one first, so that what is new is in the
/// other. `one` stays first where the dates don't tell: they are the same, or one isn't known (0).
#[must_use]
pub fn older_first<'a>(one: &'a FileEntry, other: &'a FileEntry) -> (&'a FileEntry, &'a FileEntry) {
    if other.modified > 0 && other.modified < one.modified {
        (other, one)
    } else {
        (one, other)
    }
}

/// Hidden (the Windows attribute).
#[must_use]
pub fn is_hidden(e: &FileEntry) -> bool {
    e.attrs & attr::HIDDEN != 0
}

/// OneDrive-style placeholders: reading them would start a download.
#[must_use]
pub fn is_online_only(e: &FileEntry) -> bool {
    e.attrs & attr::ONLINE_ONLY != 0
}

/// A cloud file's state (OneDrive's, Dropbox's...), as File Explorer's Status column shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloudState {
    /// Changed here and not uploaded yet, or on its way to this device.
    Pending,
    /// Only online, its space freed.
    Online,
    /// Always kept on this device.
    Kept,
    /// Synced and on this device.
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
    (e.attrs & (attr::CLOUD | attr::UNPINNED) != 0).then_some(CloudState::Local)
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
    /// Has no match of the same kind in the other pane.
    Unique,
    /// Modified later than the match in the other pane.
    Newer,
    /// Modified earlier than the match in the other pane.
    Older,
    /// Has the same date as the match but a different size, or is a folder of a different size.
    Differ,
    /// Matches the other pane's item in date and size.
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
