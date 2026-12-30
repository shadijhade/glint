//! The pipe protocol between the app and the service. A connection carries one request, a u32 length then a
//! JSON object. The answer is a series of frames, each a u32 length, a kind byte and a payload. Payloads are
//! JSON messages, or a compact binary form for search results and disk-usage maps (thousands of paths per
//! frame).

#![forbid(unsafe_code)]

use crate::filetime::to_unix_ms;
pub use crate::history::Kind;
use crate::{le, wtf8};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
#[cfg(windows)]
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
#[cfg(windows)]
use std::path::PathBuf;

/// Frame kind of a JSON `Message`.
pub const FRAME_JSON: u8 = 1;
/// Frame kind of search results, in the binary form of `encode_hit_raw`.
pub const FRAME_HITS: u8 = 2;
/// Frame kind of a disk-usage map's items, in the binary form of `encode_usage_node`.
pub const FRAME_USAGE: u8 = 3;
/// After a map asked with `since`: each item's size at the mark, as u64s in the map's order.
pub const FRAME_GROWTH: u8 = 4;
/// An item that wasn't there at the mark.
pub const NEW: u64 = u64::MAX;
/// A file written since the mark. Its size at the mark isn't kept.
pub const WRITTEN: u64 = u64::MAX - 1;
/// Larger requests are refused before they are read.
pub const MAX_REQUEST: usize = 1 << 20;
/// The longest frame a reader accepts, in bytes, the kind included in its u32 length.
pub const MAX_FRAME: usize = 64 << 20;
/// The most a frame's payload may hold, so that the length a reader checks stays within `MAX_FRAME`.
pub const MAX_FRAME_PAYLOAD: usize = MAX_FRAME - 1;
/// How many bytes come before a frame's payload, its u32 length and its kind.
pub const FRAME_HEAD: usize = 5;

/// A request, which is the one JSON object a connection carries.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Request {
    /// The service's version and the state of each volume.
    Status,
    /// A name search. With `wtf8`, the hits' paths come in WTF-8, unpaired surrogates included. Without it, or
    /// from an older service, which ignores it, they come in UTF-8 with U+FFFD for each.
    Search {
        /// What to search for and where.
        #[serde(flatten)]
        search: SearchRequest,
        /// Whether hit paths are sent in WTF-8.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Folder sizes: the folder's total and that of each folder in it. With `count`, also the number of files
    /// and folders below it, and with `on_disk`, also what they take up on the disk. An older service ignores both and
    /// sends neither. `wide` is the path in UTF-16 units, which names a folder whose name isn't valid Unicode as it is. An
    /// older service ignores it and goes by `path`.
    Sizes {
        /// The folder's path as text.
        path: String,
        /// Whether to count the files and folders below it too.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        count: bool,
        /// Whether to say what they take up on the disk too ([`Sizes::on_disk`]).
        #[serde(default, rename = "onDisk", skip_serializing_if = "std::ops::Not::not")]
        on_disk: bool,
        /// The folder's path in UTF-16 units. `None` goes by `path`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wide: Option<Vec<u16>>,
    },
    /// A disk-usage map: the biggest files and folders below a folder, a few levels deep. With `wtf8`, the names
    /// come in WTF-8, as for `Search`.
    Usage {
        /// What to map.
        #[serde(flatten)]
        usage: UsageRequest,
        /// Whether names are sent in WTF-8.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Everything directly inside a folder that Windows keeps the user out of. Answered with hit frames, as for
    /// a search, then Done. `wide` names the folder as for `Sizes`, and `wtf8` asks for WTF-8 as for `Search`.
    List {
        /// The folder's path as text.
        path: String,
        /// The folder's path in UTF-16 units. `None` goes by `path`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wide: Option<Vec<u16>>,
        /// Whether names are sent in WTF-8.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Renames, moves and deletions on the indexed drives, newest first.
    History(HistoryRequest),
    /// An installed copy of Glint other than the Microsoft Store's declares that it uses the service, so the service
    /// stays when the Store copy that installed it is removed (store.rs), or the portable copies (portable.rs).
    /// Answered with the status. An older service closes the pipe.
    Claim,
    /// A portable copy of Glint declares that it uses the service, which stays as long as one of those does when it
    /// goes with them (portable.rs). Answered with the status. An older service closes the pipe.
    Portable {
        /// The full path of the copy's program.
        program: String,
    },
    /// A newer service build to replace this one (update.rs). Carries its signature (the text of a .sig file)
    /// and is followed by `size` bytes of the executable. Answered with Updating, then the service restarts
    /// into it. An older service closes the pipe.
    Update {
        /// The text of the executable's .sig file.
        signature: String,
        /// How many bytes of the executable follow the request.
        size: u64,
    },
    /// Every tag on the indexed drives with its item count (Tags). An older service closes the pipe.
    Tags,
    /// Windows' shadow copies of every volume (shadow.rs), answered with Snapshots. VSS lists them only for an
    /// administrator. An older service closes the pipe.
    Snapshots,
    /// Every label and tag on the indexed drives with its item count, and the number of items with a comment
    /// (Marks): of the items a search of every drive with these `hidden` and `exclude` finds, as for `Search`. An
    /// older service closes the pipe, and one from 0.23 or before ignores both and counts every item.
    Marks {
        /// Count hidden items and what is in hidden folders too. A request without it, from an app of 0.23 or
        /// before, counts them, as such a service did.
        #[serde(default = "counts_hidden")]
        hidden: bool,
        /// Names or globs whose items, with everything inside them, aren't counted (fd's --exclude).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        exclude: Vec<String>,
    },
    /// The marked items directly inside a folder, with their names and marks but never a comment's text
    /// (`MarksIn`). An older service closes the pipe.
    MarksIn {
        /// The folder's path as text.
        path: String,
    },
}

/// What `Request::Marks` means without `hidden`: hidden items are counted.
const fn counts_hidden() -> bool {
    true
}

/// What to list from the history of renames, moves and deletions.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRequest {
    /// Only what has this in a path (any case); empty for everything.
    pub query: String,
    /// Only what happened since then (Unix ms).
    pub since: i64,
    /// At most this many (10,000 at most).
    pub max: u32,
}

/// The answer to a history request.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAnswer {
    /// The matching events, newest first.
    pub events: Vec<HistoryEvent>,
    /// More matched than were sent.
    pub limited: bool,
    /// When the oldest event kept happened (Unix ms, 0 when there's none): how far back it goes.
    pub oldest: i64,
    /// The service's time, in ms.
    pub elapsed: f64,
}

/// One rename, move or deletion, or a burst of deletions, as the service reports it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEvent {
    /// Unix ms.
    pub time: i64,
    /// What happened.
    pub kind: Kind,
    /// Whether it is a folder.
    pub dir: bool,
    /// Where it was (for something in the Recycle Bin, its place there).
    pub path: String,
    /// Where it went (renamed, moved, recycled, restored).
    pub to: Option<String>,
    /// For something in the Recycle Bin: where it was before.
    pub was: Option<String>,
    /// Where it is now, if it's still there (it may have moved on since).
    pub now: Option<String>,
    /// A folder deleted with what was in it: how many items went with it. A burst: how many more
    /// were deleted in the folder `path`.
    pub items: u32,
    /// Whether this stands for many deletions in the folder `path`.
    pub burst: bool,
}

/// A name search.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    /// The terms to match against names, as `NameMatcher` reads them.
    pub query: String,
    /// Folders to search below (each with its subfolders), e.g. `C:\Users\me` or `D:\`.
    pub roots: Vec<String>,
    /// Include hidden files and folders.
    pub hidden: bool,
    /// Names or globs to skip, with everything inside them (fd's --exclude).
    pub exclude: Vec<String>,
    /// The most hits to send. `None` or 0 asks for the service's own limit.
    pub max_results: Option<usize>,
    /// How the matches are found and ordered.
    #[serde(flatten)]
    pub matching: SearchMatching,
    /// What the answer holds.
    #[serde(flatten)]
    pub answer: SearchAnswer,
}

/// How a search finds and orders its matches. Each option is omitted from the request when off, and an older
/// service ignores it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchMatching {
    /// When nothing matches as typed, search again allowing typos (`NameMatcher::near`). Done then reports
    /// `fuzzy`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fuzzy: bool,
    /// The best `max_results` matches across all drives, best first (`Tree::search_ranked`), instead of the first
    /// matches in index order, drive by drive.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rank: bool,
}

/// What a search answer holds beyond the matching names. Each option is omitted from the request when off, and
/// an older service ignores it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchAnswer {
    /// Plain words match tags and comments as well as names. Such a hit records how it was found
    /// ([`HIT_BY_COMMENT`], [`HIT_BY_TAG`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub marks: bool,
    /// Only the number of matches is wanted, for example a saved search's count in the sidebar. No hits are
    /// built or sent, and Done carries the count up to `max_results` (`limited` beyond it). An older service
    /// sends the hits too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub count_only: bool,
}

/// A disk-usage map of one folder.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UsageRequest {
    /// The folder to map.
    pub path: String,
    /// How many levels down to go: 1 is only what's right inside the folder.
    pub depth: u32,
    /// The most items to send. The largest are sent with their folders. The rest count only in their folders'
    /// sizes.
    pub max_items: u32,
    /// Growth since this time (Unix ms). Each item's size at the daily mark closest to it is sent too
    /// (`FRAME_GROWTH`). A service older than marks omits it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// Size everything by what it takes up on the disk, without growth. An older service ignores this, which its
    /// summary shows ([`UsageSummary::on_disk`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_disk: bool,
}

/// One JSON payload of an answer.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Message {
    /// The service's status.
    Status(Status),
    /// Sent first for a search. Lists the roots the index answers for and those it can't, such as non-NTFS
    /// or not yet indexed drives and folders behind a junction. The app searches those another way.
    Plan {
        /// The roots the index answers for.
        indexed: Vec<String>,
        /// The roots it doesn't answer for.
        skipped: Vec<String>,
    },
    /// The search is complete. `elapsed` is the service's time in milliseconds. `fuzzy` is set when nothing
    /// matched as typed and the results are close matches, which the search must have requested.
    Done {
        /// How many matches were found, up to the request's `max_results`.
        count: u64,
        /// Whether more matched than `max_results`.
        limited: bool,
        /// The service's time, in ms.
        elapsed: f64,
        /// Whether the matches are close matches rather than the terms as typed.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fuzzy: bool,
    },
    /// A folder's size and the sizes of the folders in it.
    Sizes(Sizes),
    /// Follows a disk-usage map's frame.
    Usage(UsageSummary),
    /// The answer to a history request.
    History(HistoryAnswer),
    /// An update was taken: the service stops, and comes back as this version.
    Updating {
        /// The version the service restarts as.
        version: String,
    },
    /// Every tag, most used first, with how many items have it.
    Tags {
        /// Each tag and the number of items that have it.
        tags: Vec<(String, u64)>,
    },
    /// Windows' shadow copies, newest first.
    Snapshots {
        /// The shadow copies, newest first.
        snapshots: Vec<crate::shadow::Snapshot>,
    },
    /// Every label and every tag, most used first, with how many items have it, and how many have a comment.
    Marks(MarkCounts),
    /// A folder's marked children.
    MarksIn {
        /// The marked items directly inside the folder.
        items: Vec<MarkedChild>,
    },
    /// The request failed.
    Error {
        /// What went wrong, as text.
        message: String,
    },
}

/// The service's version and the state of each volume.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// The service's version.
    pub version: String,
    /// The state of each indexed volume.
    pub volumes: Vec<VolumeStatus>,
}

/// How far one volume's index has come.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum VolumeState {
    /// The drive is being read, `progress` of `progress_total` records so far.
    #[default]
    Scanning,
    /// The index answers.
    Ready,
    /// Reading the drive failed, and `error` says why.
    Error,
    /// A state that a later service reports and this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl VolumeState {
    /// The state as the protocol names it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scanning => "scanning",
            Self::Ready => "ready",
            Self::Error => "error",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for VolumeState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Where one volume's index came from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum VolumeSource {
    /// Nowhere yet, while the drive is being read. The protocol sends it as "".
    #[default]
    #[serde(rename = "")]
    NotYet,
    /// The drive itself: its MFT, or its folders on ReFS.
    Scan,
    /// The snapshot saved when the service last stopped.
    Snapshot,
    /// A source that a later service reports and this build doesn't know.
    #[serde(other)]
    Unknown,
}

impl VolumeSource {
    /// The source as the protocol names it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotYet => "",
            Self::Scan => "scan",
            Self::Snapshot => "snapshot",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for VolumeSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The index state of one volume.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VolumeStatus {
    /// Drive, e.g. "C:".
    pub volume: String,
    /// How far the index has come.
    pub state: VolumeState,
    /// How many files the index holds.
    pub files: u64,
    /// How many folders the index holds.
    pub folders: u64,
    /// Bytes the index of this volume takes in memory.
    pub memory: u64,
    /// Where the index came from, once it is ready.
    pub source: VolumeSource,
    /// How long building the index took, in ms.
    pub build_ms: f64,
    /// Records read so far while scanning, of `progress_total`.
    pub progress: u64,
    /// What `progress` counts up to.
    pub progress_total: u64,
    /// When the last change from the journal was applied (Unix ms), 0 if none yet.
    pub updated: i64,
    /// What failed, when `state` is [`VolumeState::Error`].
    pub error: Option<String>,
}

/// Whether the service knows what the files of a drive take up on it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OnDisk {
    /// It is reading that, from the first time an app asks for it. An app asks again a little later.
    Reading,
    /// It does, and the answer goes by it.
    Known,
}

/// What a folder and the folders directly inside it take up on the disk.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum SizesOnDisk {
    /// Not known yet, as for [`OnDisk::Reading`].
    Reading,
    /// A file with several names in a folder is counted there once.
    Known {
        /// Everything below the folder, in bytes.
        total: u64,
        /// Everything below each folder right inside it, in the order of [`Sizes::sizes`].
        sizes: Vec<u64>,
    },
}

/// A folder's total size and the size of each folder directly inside it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sizes {
    /// The folder's path as text.
    pub path: String,
    /// Everything below the folder, in bytes.
    pub total: u64,
    /// Folder name → bytes, for each folder right inside it.
    pub sizes: Vec<(String, u64)>,
    /// The service's time, in ms.
    pub elapsed: f64,
    /// The files and the folders below it, all the way down (`Tree::count_below`), when asked with
    /// `count`; a service from before leaves them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    /// The folders below it, all the way down, when asked with `count`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<u64>,
    /// What they take up on the disk, when asked with `on_disk`; a service from before leaves it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disk: Option<SizesOnDisk>,
}

/// The totals that follow a disk-usage map's frame.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    /// The mapped folder's path as text.
    pub path: String,
    /// Everything below the folder, in bytes.
    pub total: u64,
    /// Items in the map, the folder itself included.
    pub items: u64,
    /// Whether the map was cut short, by smaller items left out or by a frame's size; they still count in their
    /// folders' sizes.
    pub limited: bool,
    /// The service's time, in ms.
    pub elapsed: f64,
    /// For a map asked with `since`: the mark its items' earlier sizes are from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<GrowthSummary>,
    /// For a map asked with `on_disk`: whether it goes by that, or is empty because the service is still reading it. A
    /// service from before leaves it out and answers with the files' own sizes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_disk: Option<OnDisk>,
}

/// The mark that a disk-usage map's earlier sizes are from.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GrowthSummary {
    /// When the mark was taken (Unix ms).
    pub since: i64,
    /// The oldest mark folders can be compared with: how far back growth goes.
    pub oldest: i64,
    /// The whole drive's total at the mark.
    pub drive_then: u64,
    /// The whole drive's total now.
    pub drive_now: u64,
}

/// A disk-usage map as the service sends it, its names text ([`UsageMap`]) or as the disk has them
/// (`UsageMapOf<OsString>`, from `decode_usage_names`).
#[derive(Debug, Clone, PartialEq)]
pub struct UsageMapOf<N> {
    /// The items, the mapped folder first.
    pub nodes: Vec<UsageNodeOf<N>>,
    /// Each node's size at the mark (NEW, WRITTEN), when asked for and known.
    pub previous: Option<Vec<u64>>,
    /// The totals that follow the items.
    pub summary: UsageSummary,
}

/// A disk-usage map whose names are text, with U+FFFD for each unpaired surrogate.
pub type UsageMap = UsageMapOf<String>;

/// One item of a disk-usage map, its name text ([`UsageNode`]) or the bytes the service sends (WTF-8 for a
/// request with `wtf8`). The folder mapped comes first; each item's folder comes before it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageNodeOf<N> {
    /// Where the folder it's in is in the map; `NO_PARENT` for the folder mapped.
    pub parent: u32,
    /// The item's name.
    pub name: N,
    /// Whether it is a folder.
    pub dir: bool,
    /// Files: their size. Folders: everything below them.
    pub size: u64,
    /// Last write time, Unix milliseconds (0 when unknown).
    pub modified: i64,
    /// `FILE_ATTRIBUTE_*` bits.
    pub attrs: u32,
}

/// An item of a disk-usage map whose name is text, with U+FFFD for each unpaired surrogate.
pub type UsageNode = UsageNodeOf<String>;

/// The `parent` of the mapped folder, which has no folder above it in the map.
pub const NO_PARENT: u32 = u32::MAX;

/// The answer to Marks. Sent as `{"type":"marks","labels":…,"tags":…,"comments":…}`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkCounts {
    /// Every label's name, most used first, with how many items have it.
    pub labels: Vec<(String, u64)>,
    /// Every tag with its item count, most used first.
    pub tags: Vec<(String, u64)>,
    /// How many items have a comment.
    pub comments: u64,
}

/// One marked item directly inside a folder (`MarksIn`). It carries the label and tags, but for a comment only
/// whether one exists. The service never sends comment text. The app reads it from the file with the user's
/// rights.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkedChild {
    /// The item's name, without its folder.
    pub name: String,
    /// The label's name ("" for none).
    #[serde(default)]
    pub label: String,
    /// The item's tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// It has a comment.
    #[serde(default)]
    pub comment: bool,
}

/// Flags in a hit's first byte besides bit 0 (a folder): found by its comment, or by a tag, in a search with
/// `marks`. Older `decode_hits` read bit 0 alone, so an older app is unaffected.
pub const HIT_BY_COMMENT: u8 = 2;
/// Found by one of its tags (or its label).
pub const HIT_BY_TAG: u8 = 4;

/// A search result, its path text ([`Hit`]) or as the disk has it (`HitOf<PathBuf>`, from `decode_path_hits`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HitOf<P> {
    /// The hit's path.
    pub path: P,
    /// Whether it is a folder.
    pub dir: bool,
    /// Files: their size. Folders: everything below them.
    pub size: u64,
    /// Last write time, Unix milliseconds (0 when unknown).
    pub modified: i64,
    /// `FILE_ATTRIBUTE_*` bits.
    pub attrs: u32,
    /// 0 for a hit found by its name, else [`HIT_BY_COMMENT`], [`HIT_BY_TAG`] or both (a search with `marks`).
    pub by: u8,
}

/// A search result whose path is text, with U+FFFD for each unpaired surrogate.
pub type Hit = HitOf<String>;

/// FILETIME (100 ns since 1601) to Unix milliseconds, with 0 for a FILETIME of 0 or less, which holds no time.
#[must_use]
pub fn unix_ms(filetime: i64) -> i64 {
    to_unix_ms(filetime).unwrap_or(0)
}

/// Appends one hit: flags, attributes, size, modified, then the path as length-prefixed UTF-8.
#[cfg(test)]
pub fn encode_hit(out: &mut Vec<u8>, hit: &Hit) {
    encode_hit_raw(
        out,
        hit.path.as_bytes(),
        hit.dir,
        hit.attrs,
        hit.size,
        hit.modified,
        hit.by,
    );
}

/// Appends one hit from borrowed fields without allocating a `Hit { path: String }`. The `path` is UTF-8, or
/// WTF-8 for a request with `wtf8` (`wire_name`). Returns false, with nothing appended, when the path is too long
/// for its 16-bit length.
pub fn encode_hit_raw(out: &mut Vec<u8>, path: &[u8], dir: bool, attrs: u32, size: u64, modified: i64, by: u8) -> bool {
    // A path too long for its 16-bit length, such as a deep \\?\ folder, is left out. Cut mid-character it
    // would make the app drop the whole batch.
    let Ok(len) = u16::try_from(path.len()) else {
        return false;
    };
    out.push(u8::from(dir) | by & (HIT_BY_COMMENT | HIT_BY_TAG));
    out.extend_from_slice(&attrs.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&modified.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(path);
    true
}

/// A name or path from the index, in WTF-8, as a request asks for it. With `wtf8` it is sent as it is. Without,
/// it is sent as UTF-8 with U+FFFD for each unpaired surrogate, since an app from before drops a whole frame that
/// holds a name that isn't UTF-8.
#[must_use]
pub fn wire_name(name: &[u8], wtf8: bool) -> Cow<'_, [u8]> {
    if wtf8 {
        return Cow::Borrowed(name);
    }
    match wtf8::lossy(name) {
        Cow::Borrowed(text) => Cow::Borrowed(text.as_bytes()),
        Cow::Owned(text) => Cow::Owned(text.into_bytes()),
    }
}

impl Message {
    /// An error message carrying the text of `why`.
    pub fn error(why: &(impl ToString + ?Sized)) -> Self {
        Message::Error {
            message: why.to_string(),
        }
    }
}

/// Why a frame's payload doesn't decode. The text names the payload, such as "search results" or "disk-usage map".
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    /// The payload ends inside an item.
    #[error("{0} cut short")]
    CutShort(&'static str),
    /// A name that should be UTF-8 isn't.
    #[error("a name in the {0} isn't UTF-8")]
    NotUtf8(&'static str),
    /// A name that should be WTF-8 isn't.
    #[error("a name in the {0} isn't WTF-8")]
    NotWtf8(&'static str),
    /// An item before the folder it's in, or in a file.
    #[error("disk-usage map out of order")]
    OutOfOrder,
}

/// What `DecodeError` names hit frames by.
const HITS: &str = "search results";
/// What `DecodeError` names a map's frame by.
const MAP: &str = "disk-usage map";

/// Reads search results written by `encode_hit` back.
///
/// # Errors
///
/// `CutShort` when `bytes` end inside a hit, and `NotUtf8` when a path isn't UTF-8.
pub fn decode_hits(bytes: &[u8]) -> Result<Vec<Hit>, DecodeError> {
    decode_hits_as(bytes, |path| {
        String::from_utf8(path.to_vec()).map_err(|_| DecodeError::NotUtf8(HITS))
    })
}

/// Reads search results back with each path as the disk has it, from WTF-8 (a request with `wtf8`) or from the
/// UTF-8 that a service from before sends.
///
/// # Errors
///
/// `CutShort` when `bytes` end inside a hit, and `NotWtf8` when a path isn't WTF-8.
#[cfg(windows)]
pub fn decode_path_hits(bytes: &[u8]) -> Result<Vec<HitOf<PathBuf>>, DecodeError> {
    decode_hits_as(bytes, |path| {
        wtf8::to_os_string(path)
            .map(PathBuf::from)
            .ok_or(DecodeError::NotWtf8(HITS))
    })
}

/// Reads search results back, each path made from its bytes by `path_of`.
///
/// # Errors
///
/// `CutShort` when `bytes` end inside a hit, and any error from `path_of`.
fn decode_hits_as<P>(
    mut bytes: &[u8],
    path_of: impl Fn(&[u8]) -> Result<P, DecodeError>,
) -> Result<Vec<HitOf<P>>, DecodeError> {
    let mut hits = Vec::with_capacity(bytes.len() / 64);
    let bad = || DecodeError::CutShort(HITS);
    while !bytes.is_empty() {
        if bytes.len() < 23 {
            return Err(bad());
        }
        let len = u16::from_le_bytes([bytes[21], bytes[22]]) as usize;
        let path = bytes.get(23..23 + len).ok_or_else(bad)?;
        hits.push(HitOf {
            dir: bytes[0] & 1 != 0,
            by: bytes[0] & (HIT_BY_COMMENT | HIT_BY_TAG),
            attrs: le::u32_at(bytes, 1).ok_or_else(bad)?,
            size: le::u64_at(bytes, 5).ok_or_else(bad)?,
            modified: le::i64_at(bytes, 13).ok_or_else(bad)?,
            path: path_of(path)?,
        });
        bytes = &bytes[23 + len..];
    }
    Ok(hits)
}

/// Appends one map item: its folder's place, flags, attributes, size, modified, then the name as
/// length-prefixed UTF-8, or WTF-8 for a request with `wtf8` (`wire_name`).
pub fn encode_usage_node<N: AsRef<[u8]>>(out: &mut Vec<u8>, node: &UsageNodeOf<N>) {
    out.extend_from_slice(&node.parent.to_le_bytes());
    out.push(u8::from(node.dir));
    out.extend_from_slice(&node.attrs.to_le_bytes());
    out.extend_from_slice(&node.size.to_le_bytes());
    out.extend_from_slice(&node.modified.to_le_bytes());
    // Cut between characters, because a name cut inside one would make the app drop the whole map.
    let name = wtf8::truncated(node.name.as_ref(), usize::from(u16::MAX));
    #[expect(clippy::cast_possible_truncation, reason = "truncated to u16::MAX just above")]
    let len = name.len() as u16;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(name);
}

/// Reads a map back, checking it's a tree: the folder mapped first, every other item after the
/// folder it's in.
///
/// # Errors
///
/// `CutShort` when `bytes` end inside an item, `NotUtf8` when a name isn't UTF-8, and `OutOfOrder` when an item comes
/// before its folder, or in a file.
pub fn decode_usage(bytes: &[u8]) -> Result<Vec<UsageNode>, DecodeError> {
    decode_usage_as(bytes, |name| {
        String::from_utf8(name.to_vec()).map_err(|_| DecodeError::NotUtf8(MAP))
    })
}

/// Reads a map back as `decode_usage` does, with each name as the disk has it, from WTF-8 (a request with
/// `wtf8`) or from the UTF-8 that a service from before sends.
///
/// # Errors
///
/// As `decode_usage`, with `NotWtf8` when a name isn't WTF-8.
#[cfg(windows)]
pub fn decode_usage_names(bytes: &[u8]) -> Result<Vec<UsageNodeOf<OsString>>, DecodeError> {
    decode_usage_as(bytes, |name| wtf8::to_os_string(name).ok_or(DecodeError::NotWtf8(MAP)))
}

/// Reads a map back as `decode_usage` does, each name made from its bytes by `name_of`.
///
/// # Errors
///
/// `CutShort` when `bytes` end inside an item, `OutOfOrder` when an item comes before its folder, or in a file, and
/// any error from `name_of`.
fn decode_usage_as<N>(
    mut bytes: &[u8],
    name_of: impl Fn(&[u8]) -> Result<N, DecodeError>,
) -> Result<Vec<UsageNodeOf<N>>, DecodeError> {
    let mut nodes: Vec<UsageNodeOf<N>> = Vec::new();
    let bad = || DecodeError::CutShort(MAP);
    while !bytes.is_empty() {
        if bytes.len() < 27 {
            return Err(bad());
        }
        let len = u16::from_le_bytes([bytes[25], bytes[26]]) as usize;
        let name = bytes.get(27..27 + len).ok_or_else(bad)?;
        let node = UsageNodeOf {
            parent: le::u32_at(bytes, 0).ok_or_else(bad)?,
            dir: bytes[4] & 1 != 0,
            attrs: le::u32_at(bytes, 5).ok_or_else(bad)?,
            size: le::u64_at(bytes, 9).ok_or_else(bad)?,
            modified: le::i64_at(bytes, 17).ok_or_else(bad)?,
            name: name_of(name)?,
        };
        let placed = match nodes.get(node.parent as usize) {
            Some(folder) => folder.dir,
            None => nodes.is_empty() && node.parent == NO_PARENT && node.dir,
        };
        if !placed {
            return Err(DecodeError::OutOfOrder);
        }
        nodes.push(node);
        bytes = &bytes[27 + len..];
    }
    Ok(nodes)
}

/// The sizes in the order of the map's items, as little-endian u64s, for a `FRAME_GROWTH` frame.
#[must_use]
pub fn encode_growth(previous: &[u64]) -> Vec<u8> {
    previous.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// Reads a frame of earlier sizes (`encode_growth`).
///
/// # Errors
///
/// `CutShort` when `bytes` isn't a whole number of sizes.
pub fn decode_growth(bytes: &[u8]) -> Result<Vec<u64>, DecodeError> {
    let (words, rest) = bytes.as_chunks::<8>();
    if !rest.is_empty() {
        return Err(DecodeError::CutShort("earlier sizes"));
    }
    Ok(words.iter().map(|w| u64::from_le_bytes(*w)).collect())
}

/// The u32 length field that starts a request or a frame of `len` bytes, refused when a reader would not
/// take it.
///
/// # Errors
///
/// `InvalidInput` when `len` is longer than a reader accepts or doesn't fit in a u32.
fn frame_len(len: usize) -> io::Result<u32> {
    if len > MAX_FRAME {
        // A reader refuses it, so it is never written.
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a frame longer than a reader accepts",
        ));
    }
    u32::try_from(len).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a frame is longer than 4 GB"))
}

/// Writes one frame: its length, its `kind`, then the `payload`.
///
/// # Errors
///
/// `InvalidInput` when the frame is longer than `MAX_FRAME`, which a reader refuses, and any error from writing
/// to `w`.
pub fn write_frame<W: Write + ?Sized>(w: &mut W, kind: u8, payload: &[u8]) -> io::Result<()> {
    let len = frame_len(payload.len() + 1)?;
    let mut frame = Vec::with_capacity(FRAME_HEAD + payload.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.push(kind);
    frame.extend_from_slice(payload);
    w.write_all(&frame)
}

/// Writes a frame whose first [`FRAME_HEAD`] bytes were reserved for the length and kind header, avoiding a
/// full-payload copy.
///
/// # Errors
///
/// `InvalidInput` when `buf` is shorter than the header, and otherwise as `write_frame`.
pub fn write_frame_with_head<W: Write + ?Sized>(w: &mut W, kind: u8, buf: &mut [u8]) -> io::Result<()> {
    if buf.len() < FRAME_HEAD {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a frame is shorter than its header",
        ));
    }
    let len = frame_len(buf.len() - 4)?;
    buf[0..4].copy_from_slice(&len.to_le_bytes());
    buf[4] = kind;
    w.write_all(buf)
}

/// Writes `message` as a JSON frame. When the message is longer than a reader accepts, it writes an error
/// message saying so instead, which is small.
///
/// # Errors
///
/// Any error from encoding it, or as `write_frame`.
pub fn write_message<W: Write + ?Sized>(w: &mut W, message: &Message) -> io::Result<()> {
    let json = serde_json::to_vec(message).map_err(io::Error::other)?;
    if json.len() > MAX_FRAME_PAYLOAD {
        // The app reads a closed pipe as the service not running, so it is told the answer was too big instead.
        let too_big = Message::Error {
            message: format!("The answer is too big to send ({} bytes)", json.len()),
        };
        let json = serde_json::to_vec(&too_big).map_err(io::Error::other)?;
        return write_frame(w, FRAME_JSON, &json);
    }
    write_frame(w, FRAME_JSON, &json)
}

/// The first buffer a frame's payload gets; each after it doubles, as far as the frame's length.
const PAYLOAD_STEP: usize = 1 << 20;

/// The next frame, or None once the other side has finished.
///
/// # Errors
///
/// Any error from reading `r`, `UnexpectedEof` among them when the connection ends inside a frame's head, and
/// `InvalidData` when a frame's length is 0 or more than `max`.
pub fn read_frame<R: Read + ?Sized>(r: &mut R, max: usize) -> io::Result<Option<(u8, Vec<u8>)>> {
    // The length (which counts the kind) and the kind from the head first; then the payload straight into its
    // buffer, not shifted down a byte after (a search's batch of hits is hundreds of KB).
    // Nothing at all is the other side's clean end, but a head cut short is a broken connection, which
    // read_exact reports as UnexpectedEof instead of it reading as an end.
    let mut head = [0u8; FRAME_HEAD];
    let got = r.read(&mut head)?;
    if got == 0 {
        return Ok(None);
    }
    r.read_exact(&mut head[got..])?;
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    if len == 0 || len > max {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame of {len} bytes"),
        ));
    }
    // The buffer grows as the payload arrives, doubling but never past the frame's length: a length alone (up to
    // `max`) gets at most twice what came, or a step, and a frame that comes whole ends in a buffer its own size.
    let want = len - 1;
    let mut payload = Vec::new();
    while payload.len() < want {
        let have = payload.len();
        let next = want.min(have + have.max(PAYLOAD_STEP));
        payload.reserve_exact(next - have);
        payload.resize(next, 0);
        r.read_exact(&mut payload[have..])?;
    }
    Ok(Some((head[4], payload)))
}

/// Writes `request` as its length and JSON.
///
/// # Errors
///
/// `InvalidInput` when it is longer than `MAX_REQUEST`, which a reader refuses, and any other error from
/// encoding it or writing to `w`.
pub fn write_request<W: Write + ?Sized>(w: &mut W, request: &Request) -> io::Result<()> {
    let json = serde_json::to_vec(request).map_err(io::Error::other)?;
    if json.len() > MAX_REQUEST {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "request too large"));
    }
    let mut frame = frame_len(json.len())?.to_le_bytes().to_vec();
    frame.extend_from_slice(&json);
    w.write_all(&frame)
}

/// Reads a request written by `write_request`.
///
/// # Errors
///
/// `InvalidData` when the request is too large or isn't a request, and any error from reading `r`.
pub fn read_request<R: Read + ?Sized>(r: &mut R) -> io::Result<Request> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_REQUEST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "request too large"));
    }
    let mut json = vec![0u8; len];
    r.read_exact(&mut json)?;
    serde_json::from_slice(&json).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests;
