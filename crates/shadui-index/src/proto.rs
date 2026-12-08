//! The pipe protocol between the app and the service. A connection carries one request, a u32 length then a
//! JSON object. The answer is a series of frames, each a u32 length, a kind byte and a payload. Payloads are
//! JSON messages, or a compact binary form for search results and disk-usage maps (thousands of paths per
//! frame).

#![forbid(unsafe_code)]

pub use crate::history::Kind;
use crate::{le, wtf8};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
#[cfg(windows)]
use std::ffi::OsString;
use std::io::{self, Read, Write};
#[cfg(windows)]
use std::path::PathBuf;

pub const FRAME_JSON: u8 = 1;
pub const FRAME_HITS: u8 = 2;
pub const FRAME_USAGE: u8 = 3;
/// After a map asked with `since`: each item's size at the mark, as u64s in the map's order.
pub const FRAME_GROWTH: u8 = 4;
/// An item that wasn't there at the mark.
pub const NEW: u64 = u64::MAX;
/// A file written since the mark. Its size at the mark isn't kept.
pub const WRITTEN: u64 = u64::MAX - 1;
/// Larger requests are refused before they are read.
pub const MAX_REQUEST: usize = 1 << 20;
pub const MAX_FRAME: usize = 64 << 20;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Request {
    Status,
    /// A name search. With `wtf8`, the hits' paths come in WTF-8, unpaired surrogates included. Without it, or
    /// from an older service, which ignores it, they come in UTF-8 with U+FFFD for each.
    Search {
        #[serde(flatten)]
        search: SearchRequest,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Folder sizes: the folder's total and that of each folder in it. With `count`, also the number of files
    /// and folders below it. An older service ignores `count` and sends no counts. `wide` is the path in UTF-16
    /// units, which names a folder whose name isn't valid Unicode as it is. An older service ignores it and goes by
    /// `path`.
    Sizes {
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        count: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wide: Option<Vec<u16>>,
    },
    /// A disk-usage map: the biggest files and folders below a folder, a few levels deep. With `wtf8`, the names
    /// come in WTF-8, as for `Search`.
    Usage {
        #[serde(flatten)]
        usage: UsageRequest,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Everything directly inside a folder that Windows keeps the user out of. Answered with hit frames, as for
    /// a search, then Done. `wide` names the folder as for `Sizes`, and `wtf8` asks for WTF-8 as for `Search`.
    List {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wide: Option<Vec<u16>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        wtf8: bool,
    },
    /// Renames, moves and deletions on the indexed drives, newest first.
    History(HistoryRequest),
    /// A copy of Glint other than the Microsoft Store's declares that it uses the service, so the service stays
    /// when the Store copy that installed it is removed (store.rs). Answered with the status. An older service
    /// closes the pipe.
    Claim,
    /// A newer service build to replace this one (update.rs). Carries its signature (the text of a .sig file)
    /// and is followed by `size` bytes of the executable. Answered with Updating, then the service restarts
    /// into it. An older service closes the pipe.
    Update {
        signature: String,
        size: u64,
    },
    /// Every tag on the indexed drives with its item count (Tags). An older service closes the pipe.
    Tags,
    /// Windows' shadow copies of every volume (shadow.rs), answered with Snapshots. VSS lists them only for an
    /// administrator. An older service closes the pipe.
    Snapshots,
    /// Every label and tag on the indexed drives with its item count, and the number of items with a comment
    /// (Marks). An older service closes the pipe.
    Marks,
    /// The marked items directly inside a folder, with their names and marks but never a comment's text
    /// (`MarksIn`). An older service closes the pipe.
    MarksIn {
        path: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRequest {
    /// Only what has this in a path (any case); empty for everything.
    pub query: String,
    /// Only what happened since then (Unix ms).
    pub since: i64,
    /// At most this many (10,000 at most).
    pub max: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAnswer {
    pub events: Vec<HistoryEvent>,
    /// More matched than were sent.
    pub limited: bool,
    /// When the oldest event kept happened (Unix ms, 0 when there's none): how far back it goes.
    pub oldest: i64,
    /// The service's time, in ms.
    pub elapsed: f64,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HistoryEvent {
    /// Unix ms.
    pub time: i64,
    pub kind: Kind,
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
    pub burst: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub query: String,
    /// Folders to search below (each with its subfolders), e.g. `C:\Users\me` or `D:\`.
    pub roots: Vec<String>,
    /// Include hidden files and folders.
    pub hidden: bool,
    /// Names or globs to skip, with everything inside them (fd's --exclude).
    pub exclude: Vec<String>,
    pub max_results: Option<usize>,
    #[serde(flatten)]
    pub matching: SearchMatching,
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
    /// The best `max_results` matches across all drives, best first (`Tree::rank`), instead of the first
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

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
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
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Message {
    Status(Status),
    /// Sent first for a search. Lists the roots the index answers for and those it can't, such as non-NTFS
    /// or not yet indexed drives and folders behind a junction. The app searches those another way.
    Plan {
        indexed: Vec<String>,
        skipped: Vec<String>,
    },
    /// The search is complete. `elapsed` is the service's time in milliseconds. `fuzzy` is set when nothing
    /// matched as typed and the results are close matches, which the search must have requested.
    Done {
        count: u64,
        limited: bool,
        elapsed: f64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        fuzzy: bool,
    },
    Sizes(Sizes),
    /// Follows a disk-usage map's frame.
    Usage(UsageSummary),
    History(HistoryAnswer),
    /// An update was taken: the service stops, and comes back as this version.
    Updating {
        version: String,
    },
    /// Every tag, most used first, with how many items have it.
    Tags {
        tags: Vec<(String, u64)>,
    },
    /// Windows' shadow copies, newest first.
    Snapshots {
        snapshots: Vec<crate::shadow::Snapshot>,
    },
    /// Every label and every tag, most used first, with how many items have it, and how many have a comment.
    Marks(MarkCounts),
    /// A folder's marked children.
    MarksIn {
        items: Vec<MarkedChild>,
    },
    Error {
        message: String,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub version: String,
    pub volumes: Vec<VolumeStatus>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct VolumeStatus {
    /// Drive, e.g. "C:".
    pub volume: String,
    /// "scanning", "ready" or "error".
    pub state: String,
    pub files: u64,
    pub folders: u64,
    /// Bytes the index of this volume takes in memory.
    pub memory: u64,
    /// How the index was built: "scan" (the MFT) or "snapshot"; and how long that took, in ms.
    pub source: String,
    pub build_ms: f64,
    /// Records read so far while scanning, of `progress_total`.
    pub progress: u64,
    pub progress_total: u64,
    /// When the last change from the journal was applied (Unix ms), 0 if none yet.
    pub updated: i64,
    pub error: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Sizes {
    pub path: String,
    /// Everything below the folder, in bytes.
    pub total: u64,
    /// Folder name → bytes, for each folder right inside it.
    pub sizes: Vec<(String, u64)>,
    pub elapsed: f64,
    /// The files and the folders below it, all the way down (`Tree::count_below`), when asked with
    /// `count`; a service from before leaves them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folders: Option<u64>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub path: String,
    /// Everything below the folder, in bytes.
    pub total: u64,
    /// Items in the map, the folder itself included.
    pub items: u64,
    /// Whether smaller items were left out (they still count in their folders' sizes).
    pub limited: bool,
    /// The service's time, in ms.
    pub elapsed: f64,
    /// For a map asked with `since`: the mark its items' earlier sizes are from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub growth: Option<GrowthSummary>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GrowthSummary {
    /// When the mark was taken (Unix ms).
    pub since: i64,
    /// The oldest mark folders can be compared with: how far back growth goes.
    pub oldest: i64,
    /// The whole drive's total at the mark, and now.
    pub drive_then: u64,
    pub drive_now: u64,
}

/// A disk-usage map as the service sends it, its names text ([`UsageMap`]) or as the disk has them
/// (`UsageMapOf<OsString>`, from `decode_usage_names`).
#[derive(Debug, Clone, PartialEq)]
pub struct UsageMapOf<N> {
    pub nodes: Vec<UsageNodeOf<N>>,
    /// Each node's size at the mark (NEW, WRITTEN), when asked for and known.
    pub previous: Option<Vec<u64>>,
    pub summary: UsageSummary,
}

/// A disk-usage map whose names are text, with U+FFFD for each unpaired surrogate.
pub type UsageMap = UsageMapOf<String>;

/// One item of a disk-usage map, its name text ([`UsageNode`]) or the bytes the service sends (WTF-8 for a
/// request with `wtf8`). The folder mapped comes first; each item's folder comes before it.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageNodeOf<N> {
    /// Where the folder it's in is in the map; `NO_PARENT` for the folder mapped.
    pub parent: u32,
    pub name: N,
    pub dir: bool,
    /// Files: their size. Folders: everything below them.
    pub size: u64,
    /// Last write time, Unix milliseconds (0 when unknown).
    pub modified: i64,
    pub attrs: u32,
}

/// An item of a disk-usage map whose name is text, with U+FFFD for each unpaired surrogate.
pub type UsageNode = UsageNodeOf<String>;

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
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct MarkedChild {
    pub name: String,
    /// The label's name ("" for none).
    #[serde(default)]
    pub label: String,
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
#[derive(Debug, Clone, PartialEq)]
pub struct HitOf<P> {
    pub path: P,
    pub dir: bool,
    /// Files: their size. Folders: everything below them.
    pub size: u64,
    /// Last write time, Unix milliseconds (0 when unknown).
    pub modified: i64,
    pub attrs: u32,
    /// 0 for a hit found by its name, else [`HIT_BY_COMMENT`], [`HIT_BY_TAG`] or both (a search with `marks`).
    pub by: u8,
}

/// A search result whose path is text, with U+FFFD for each unpaired surrogate.
pub type Hit = HitOf<String>;

/// FILETIME (100 ns since 1601) to Unix milliseconds.
#[must_use]
pub fn unix_ms(filetime: i64) -> i64 {
    if filetime <= 0 {
        0
    } else {
        (filetime - 116_444_736_000_000_000) / 10_000
    }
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
/// WTF-8 for a request with `wtf8` (`wire_name`).
pub fn encode_hit_raw(out: &mut Vec<u8>, path: &[u8], dir: bool, attrs: u32, size: u64, modified: i64, by: u8) {
    // A path too long for its 16-bit length, such as a deep \\?\ folder, is left out. Cut mid-character it
    // would make the app drop the whole batch.
    let Ok(len) = u16::try_from(path.len()) else { return };
    out.push(u8::from(dir) | by & (HIT_BY_COMMENT | HIT_BY_TAG));
    out.extend_from_slice(&attrs.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&modified.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(path);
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
    #[error("{0} cut short")]
    CutShort(&'static str),
    #[error("a name in the {0} isn't UTF-8")]
    NotUtf8(&'static str),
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
    out.extend_from_slice(&u16::try_from(name.len()).unwrap_or(u16::MAX).to_le_bytes());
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

/// A frame's length as the four bytes that start it.
///
/// # Errors
///
/// `InvalidInput` when `len` doesn't fit four bytes.
fn frame_len(len: usize) -> io::Result<u32> {
    u32::try_from(len).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a frame is longer than 4 GB"))
}

/// Writes one frame: its length, its `kind`, then the `payload`.
///
/// # Errors
///
/// `InvalidInput` when the frame is longer than 4 GB, and any error from writing to `w`.
pub fn write_frame<W: Write + ?Sized>(w: &mut W, kind: u8, payload: &[u8]) -> io::Result<()> {
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.extend_from_slice(&frame_len(payload.len() + 1)?.to_le_bytes());
    frame.push(kind);
    frame.extend_from_slice(payload);
    w.write_all(&frame)
}

/// Writes a frame whose first 5 bytes were reserved for the length and kind header, avoiding a full-payload copy.
///
/// # Errors
///
/// As `write_frame`.
pub fn write_frame_with_head<W: Write + ?Sized>(w: &mut W, kind: u8, buf: &mut [u8]) -> io::Result<()> {
    debug_assert!(buf.len() >= 5);
    let len = frame_len(buf.len() - 4)?;
    buf[0..4].copy_from_slice(&len.to_le_bytes());
    buf[4] = kind;
    w.write_all(buf)
}

/// Writes `message` as a JSON frame.
///
/// # Errors
///
/// Any error from encoding it, or as `write_frame`.
pub fn write_message<W: Write + ?Sized>(w: &mut W, message: &Message) -> io::Result<()> {
    write_frame(w, FRAME_JSON, &serde_json::to_vec(message).map_err(io::Error::other)?)
}

/// The first buffer a frame's payload gets; each after it doubles, as far as the frame's length.
const PAYLOAD_STEP: usize = 1 << 20;

/// The next frame, or None once the other side has finished.
///
/// # Errors
///
/// Any error from reading `r`, other than that it ends before a frame starts, and `InvalidData` when a frame's length
/// is 0 or more than `max`.
pub fn read_frame<R: Read + ?Sized>(r: &mut R, max: usize) -> io::Result<Option<(u8, Vec<u8>)>> {
    // The length (which counts the kind) and the kind in one read; then the payload straight into its buffer,
    // not shifted down a byte after (a search's batch of hits is hundreds of KB).
    // A writer never sends a frame of length 0 (it has a kind), so there are always five bytes to read.
    let mut head = [0u8; 5];
    match r.read_exact(&mut head) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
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
/// `InvalidInput` when it is longer than 4 GB, and any other error from encoding it or writing to `w`.
pub fn write_request<W: Write + ?Sized>(w: &mut W, request: &Request) -> io::Result<()> {
    let json = serde_json::to_vec(request).map_err(io::Error::other)?;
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
mod tests {
    use super::*;

    fn search_request() -> Request {
        Request::Search {
            search: SearchRequest {
                query: "*.pdf report".into(),
                roots: vec![r"C:\Users\me".into(), r"D:\".into()],
                hidden: false,
                exclude: vec!["node_modules".into()],
                max_results: Some(50_000),
                matching: SearchMatching::default(),
                answer: SearchAnswer::default(),
            },
            wtf8: false,
        }
    }

    #[test]
    fn requests_round_trip() {
        let request = search_request();
        let mut wire = Vec::new();
        write_request(&mut wire, &request).unwrap();
        assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
        assert!(
            serde_json::to_string(&Request::Status)
                .unwrap()
                .contains(r#""op":"status""#)
        );
        assert_eq!(serde_json::to_string(&Request::Claim).unwrap(), r#"{"op":"claim"}"#);
        let update = Request::Update {
            signature: "c2ln".into(),
            size: 1_368_576,
        };
        assert_eq!(
            serde_json::to_string(&update).unwrap(),
            r#"{"op":"update","signature":"c2ln","size":1368576}"#
        );
        let mut wire = Vec::new();
        write_request(&mut wire, &update).unwrap();
        assert_eq!(read_request(&mut wire.as_slice()).unwrap(), update);
        assert_eq!(
            serde_json::to_string(&Message::Updating {
                version: "0.10.0".into()
            })
            .unwrap(),
            r#"{"type":"updating","version":"0.10.0"}"#
        );
    }

    /// The request crosses the pipe between an app and a service of any two versions: its JSON is fixed.
    #[test]
    fn a_search_request_is_the_same_json_as_always() {
        let all = SearchRequest {
            query: "q".into(),
            roots: vec![r"C:\Users".into(), r"D:\".into()],
            hidden: true,
            exclude: vec!["x".into()],
            max_results: Some(5),
            matching: SearchMatching {
                fuzzy: true,
                rank: true,
            },
            answer: SearchAnswer {
                marks: true,
                count_only: true,
            },
        };
        let all_json = r#"{"query":"q","roots":["C:\\Users","D:\\"],"hidden":true,"exclude":["x"],"maxResults":5,"fuzzy":true,"rank":true,"marks":true,"countOnly":true}"#;
        assert_eq!(serde_json::to_string(&all).unwrap(), all_json);
        assert_eq!(serde_json::from_str::<SearchRequest>(all_json).unwrap(), all);
        let request = Request::Search {
            search: all.clone(),
            wtf8: false,
        };
        assert_eq!(
            serde_json::to_string(&request).unwrap(),
            format!(r#"{{"op":"search",{}"#, all_json.strip_prefix('{').unwrap())
        );

        let defaults = SearchRequest {
            query: String::new(),
            roots: Vec::new(),
            hidden: false,
            exclude: Vec::new(),
            max_results: None,
            matching: SearchMatching::default(),
            answer: SearchAnswer::default(),
        };
        let defaults_json = r#"{"query":"","roots":[],"hidden":false,"exclude":[],"maxResults":null}"#;
        assert_eq!(serde_json::to_string(&defaults).unwrap(), defaults_json);
        assert_eq!(serde_json::from_str::<SearchRequest>(defaults_json).unwrap(), defaults);
        let ranked = SearchRequest {
            matching: SearchMatching {
                rank: true,
                ..defaults.matching
            },
            ..defaults
        };
        assert_eq!(
            serde_json::to_string(&ranked).unwrap(),
            r#"{"query":"","roots":[],"hidden":false,"exclude":[],"maxResults":null,"rank":true}"#
        );
    }

    #[test]
    fn new_search_options_are_left_out_for_older_services() {
        let request = search_request();
        // Without close matches asked for, a request is as a service from before them reads it; with
        // them, an older service reads it too (it ignores what it doesn't know).
        assert!(
            serde_json::to_string(&request)
                .unwrap()
                .ends_with(r#""maxResults":50000}"#)
        );
        let Request::Search { search, .. } = &request else {
            unreachable!()
        };
        let fuzzy = Request::Search {
            search: SearchRequest {
                matching: SearchMatching {
                    fuzzy: true,
                    ..search.matching
                },
                ..search.clone()
            },
            wtf8: false,
        };
        let ranked = Request::Search {
            search: SearchRequest {
                matching: SearchMatching {
                    rank: true,
                    ..search.matching
                },
                ..search.clone()
            },
            wtf8: false,
        };
        assert!(serde_json::to_string(&ranked).unwrap().contains(r#""rank":true"#));
        assert!(
            serde_json::to_string(&fuzzy)
                .unwrap()
                .ends_with(r#""maxResults":50000,"fuzzy":true}"#)
        );
        let newer = r#"{"op":"search","query":"a","roots":[],"hidden":false,"exclude":[],"maxResults":null,"fuzzy":true,"fromLater":1}"#;
        assert!(
            matches!(
                serde_json::from_str::<Request>(newer),
                Ok(Request::Search {
                    search: SearchRequest {
                        matching: SearchMatching { fuzzy: true, .. },
                        ..
                    },
                    wtf8: false,
                })
            ),
            "what a service doesn't know is left"
        );
    }

    #[test]
    fn hits_and_summaries_round_trip_in_frames() {
        assert_eq!(
            serde_json::from_str::<Message>(r#"{"type":"done","count":1,"limited":false,"elapsed":0.5}"#).unwrap(),
            Message::Done {
                count: 1,
                limited: false,
                elapsed: 0.5,
                fuzzy: false
            }
        );

        let hits = vec![
            Hit {
                path: r"C:\Users\me\été.pdf".into(),
                dir: false,
                size: 1 << 40,
                modified: 1_700_000_000_000,
                attrs: 0x20,
                by: 0,
            },
            Hit {
                path: r"D:\Reports".into(),
                dir: true,
                size: 0,
                modified: 0,
                attrs: 0x10,
                by: 0,
            },
        ];
        let mut payload = Vec::new();
        for h in &hits {
            encode_hit(&mut payload, h);
        }
        let mut wire = Vec::new();
        write_frame(&mut wire, FRAME_HITS, &payload).unwrap();
        write_message(
            &mut wire,
            &Message::Done {
                count: 2,
                limited: false,
                elapsed: 1.5,
                fuzzy: true,
            },
        )
        .unwrap();
        let mut reader = wire.as_slice();
        let (kind, payload) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
        assert_eq!((kind, decode_hits(&payload).unwrap()), (FRAME_HITS, hits));
        let (kind, json) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
        assert_eq!(kind, FRAME_JSON);
        assert_eq!(
            serde_json::from_slice::<Message>(&json).unwrap(),
            Message::Done {
                count: 2,
                limited: false,
                elapsed: 1.5,
                fuzzy: true
            }
        );
        assert!(read_frame(&mut reader, MAX_FRAME).unwrap().is_none());
        assert!(decode_hits(&payload[..10]).is_err());
    }

    /// A frame is read as it arrives: its length alone never gets it a buffer that size, one cut short is
    /// `UnexpectedEof` as before, and one too long or without a kind is `InvalidData` before its payload is read.
    #[test]
    fn frames_are_read_as_they_arrive_and_refused_as_before() {
        /// Reads `bytes`, remembering the most it was asked for at once.
        struct Asked<'a> {
            bytes: &'a [u8],
            most: usize,
        }
        impl Read for Asked<'_> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                self.most = self.most.max(buf.len());
                self.bytes.read(buf)
            }
        }
        let frame = |len: usize, payload: &[u8]| {
            let mut wire = u32::try_from(len).unwrap().to_le_bytes().to_vec();
            wire.push(FRAME_HITS);
            wire.extend_from_slice(payload);
            wire
        };
        // 64 MB promised, ten bytes sent.
        let wire = frame(MAX_FRAME, &[7; 10]);
        let mut cut = Asked { bytes: &wire, most: 0 };
        assert_eq!(
            read_frame(&mut cut, MAX_FRAME).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
        assert!(cut.most <= PAYLOAD_STEP, "asked for {} bytes at once", cut.most);
        let mut longer = Asked {
            bytes: &frame(101, &[0; 100]),
            most: 0,
        };
        assert_eq!(
            read_frame(&mut longer, 100).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(longer.most, 5, "only the head was read");
        assert_eq!(
            read_frame(&mut [0u8, 0, 0, 0, FRAME_HITS].as_slice(), MAX_FRAME)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        // Ending before a frame, or inside its head, is the end.
        assert!(read_frame(&mut [0u8; 0].as_slice(), MAX_FRAME).unwrap().is_none());
        assert!(read_frame(&mut [9u8, 0].as_slice(), MAX_FRAME).unwrap().is_none());
        // Longer than a step: all of it, in a buffer its own size (doubling alone would end in one of 4 MiB).
        let big: Vec<u8> = (0..PAYLOAD_STEP * 5 / 2).map(|n| n.to_le_bytes()[0]).collect();
        let wire = frame(big.len() + 1, &big);
        let (kind, payload) = read_frame(&mut wire.as_slice(), MAX_FRAME).unwrap().unwrap();
        assert_eq!((kind, payload.capacity()), (FRAME_HITS, big.len()));
        assert_eq!(payload, big);
    }

    #[test]
    fn usage_requests_round_trip() {
        let request = Request::Usage {
            usage: UsageRequest {
                path: r"C:\".into(),
                depth: 4,
                max_items: 20_000,
                since: None,
            },
            wtf8: false,
        };
        let mut wire = Vec::new();
        write_request(&mut wire, &request).unwrap();
        assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
        // As a service from before growth reads it, with `since` or without.
        assert!(
            serde_json::to_string(&request)
                .unwrap()
                .ends_with(r#""op":"usage","path":"C:\\","depth":4,"maxItems":20000}"#)
        );
        let asked = Request::Usage {
            usage: UsageRequest {
                path: r"C:\".into(),
                depth: 4,
                max_items: 9,
                since: Some(1_700_000_000_000),
            },
            wtf8: false,
        };
        let json = serde_json::to_string(&asked).unwrap();
        assert!(json.contains(r#""since":1700000000000"#), "{json}");
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), asked);
    }

    fn usage_nodes() -> Vec<UsageNode> {
        vec![
            UsageNode {
                parent: NO_PARENT,
                name: String::new(),
                dir: true,
                size: 3 << 40,
                modified: 0,
                attrs: 0x16,
            },
            UsageNode {
                parent: 0,
                name: "Windows".into(),
                dir: true,
                size: 2 << 40,
                modified: 1_700_000_000_000,
                attrs: 0x10,
            },
            UsageNode {
                parent: 0,
                name: "pagefile.sys".into(),
                dir: false,
                size: 1 << 34,
                modified: -1,
                attrs: 0x26,
            },
            UsageNode {
                parent: 1,
                name: "Été\u{1F600}.log".into(),
                dir: false,
                size: 7,
                modified: 5,
                attrs: 0x20,
            },
        ]
    }

    fn encoded_usage(nodes: &[UsageNode]) -> Vec<u8> {
        let mut payload = Vec::new();
        for n in nodes {
            encode_usage_node(&mut payload, n);
        }
        payload
    }

    #[test]
    fn usage_maps_round_trip() {
        let nodes = usage_nodes();
        let payload = encoded_usage(&nodes);
        let growth = GrowthSummary {
            since: 1_700_000_000_000,
            oldest: 1_690_000_000_000,
            drive_then: 2 << 40,
            drive_now: 3 << 40,
        };
        let summary = UsageSummary {
            path: r"C:\".into(),
            total: 3 << 40,
            items: 4,
            limited: true,
            elapsed: 2.5,
            growth: Some(growth),
        };
        let previous = [2 << 40, NEW, 1 << 34, WRITTEN];
        let mut wire = Vec::new();
        write_frame(&mut wire, FRAME_USAGE, &payload).unwrap();
        write_frame(&mut wire, FRAME_GROWTH, &encode_growth(&previous)).unwrap();
        write_message(&mut wire, &Message::Usage(summary.clone())).unwrap();
        let mut reader = wire.as_slice();
        let (kind, payload) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
        assert_eq!((kind, decode_usage(&payload).unwrap()), (FRAME_USAGE, nodes.clone()));
        let (kind, earlier) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
        assert_eq!(
            (kind, decode_growth(&earlier).unwrap()),
            (FRAME_GROWTH, previous.to_vec())
        );
        assert!(decode_growth(&earlier[..9]).is_err());
        let (kind, json) = read_frame(&mut reader, MAX_FRAME).unwrap().unwrap();
        assert_eq!(
            (kind, serde_json::from_slice::<Message>(&json).unwrap()),
            (FRAME_JSON, Message::Usage(summary.clone()))
        );
        assert!(read_frame(&mut reader, MAX_FRAME).unwrap().is_none());
        // A summary without growth reads as one from before it, and the other way round.
        let plain = UsageSummary {
            growth: None,
            ..summary
        };
        let json = serde_json::to_string(&Message::Usage(plain.clone())).unwrap();
        assert!(!json.contains("growth"));
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), Message::Usage(plain));
    }

    #[test]
    fn damaged_usage_maps_are_refused() {
        let nodes = usage_nodes();
        let payload = encoded_usage(&nodes);
        // Damage is refused rather than handed to the UI.
        assert!(decode_usage(&payload[..payload.len() - 1]).is_err());
        assert!(decode_usage(&payload[..20]).is_err());
        let mut orphan = Vec::new();
        encode_usage_node(&mut orphan, &nodes[0]);
        encode_usage_node(
            &mut orphan,
            &UsageNode {
                parent: 1,
                ..nodes[1].clone()
            },
        );
        assert!(decode_usage(&orphan).is_err());
        let mut inside_a_file = Vec::new();
        nodes[..3].iter().for_each(|n| encode_usage_node(&mut inside_a_file, n));
        encode_usage_node(
            &mut inside_a_file,
            &UsageNode {
                parent: 2,
                ..nodes[3].clone()
            },
        );
        assert!(decode_usage(&inside_a_file).is_err());
        let mut rootless = Vec::new();
        encode_usage_node(&mut rootless, &nodes[1]);
        assert!(decode_usage(&rootless).is_err());
        assert_eq!(decode_usage(&[]).unwrap(), []);
    }

    #[test]
    fn history_round_trips() {
        let request = Request::History(HistoryRequest {
            query: "report".into(),
            since: 1,
            max: 100,
        });
        let mut wire = Vec::new();
        write_request(&mut wire, &request).unwrap();
        assert_eq!(read_request(&mut wire.as_slice()).unwrap(), request);
        assert!(serde_json::to_string(&request).unwrap().contains(r#""op":"history""#));
        let moved = HistoryEvent {
            time: 5,
            kind: Kind::Moved,
            dir: false,
            path: r"C:\a.txt".into(),
            to: Some(r"D:\a.txt".into()),
            was: None,
            now: Some(r"D:\a.txt".into()),
            items: 0,
            burst: false,
        };
        let answer = HistoryAnswer {
            events: vec![moved],
            limited: true,
            oldest: 1,
            elapsed: 0.5,
        };
        let json = serde_json::to_string(&Message::History(answer.clone())).unwrap();
        assert!(
            json.contains(r#""type":"history""#) && json.contains(r#""kind":"moved""#),
            "{json}"
        );
        assert_eq!(
            serde_json::from_str::<Message>(&json).unwrap(),
            Message::History(answer)
        );
    }

    /// Sizes with counts and without, between an app and a service of either age.
    #[test]
    fn sizes_are_counted_only_when_asked_and_understood_across_versions() {
        // A service from before reads the request as its own and leaves `count` out.
        #[derive(Deserialize, Debug, PartialEq)]
        #[serde(tag = "op", rename_all = "camelCase")]
        enum Before {
            Sizes { path: String },
        }
        let plain = Request::Sizes {
            path: r"C:\Users".into(),
            count: false,
            wide: None,
        };
        assert_eq!(
            serde_json::to_string(&plain).unwrap(),
            r#"{"op":"sizes","path":"C:\\Users"}"#,
            "as an app from before asked"
        );
        let counted = Request::Sizes {
            path: r"C:\Users".into(),
            count: true,
            wide: None,
        };
        let mut wire = Vec::new();
        write_request(&mut wire, &counted).unwrap();
        assert_eq!(read_request(&mut wire.as_slice()).unwrap(), counted);
        let json = serde_json::to_string(&counted).unwrap();
        assert_eq!(
            serde_json::from_str::<Before>(&json).unwrap(),
            Before::Sizes {
                path: r"C:\Users".into()
            }
        );
        // Its answer has no counts.
        let answer = serde_json::from_str::<Message>(
            r#"{"type":"sizes","path":"C:\\Users","total":5,"sizes":[],"elapsed":0.1}"#,
        )
        .unwrap();
        assert!(matches!(
            answer,
            Message::Sizes(Sizes {
                files: None,
                folders: None,
                total: 5,
                ..
            })
        ));
        let answer = Sizes {
            path: r"C:\Users".into(),
            total: 5,
            sizes: vec![],
            elapsed: 0.1,
            files: Some(3),
            folders: Some(1),
        };
        let json = serde_json::to_string(&Message::Sizes(answer.clone())).unwrap();
        assert!(json.contains(r#""files":3,"folders":1"#), "{json}");
        assert_eq!(serde_json::from_str::<Message>(&json).unwrap(), Message::Sizes(answer));
    }

    #[test]
    fn a_hit_says_how_it_was_found_in_its_first_byte_beside_its_dir_bit() {
        let hit = |dir, by| Hit {
            path: "C:\\a".into(),
            dir,
            size: 7,
            modified: 9,
            attrs: 0x20,
            by,
        };
        let hits = [
            hit(false, HIT_BY_COMMENT),
            hit(true, HIT_BY_TAG),
            hit(false, HIT_BY_COMMENT | HIT_BY_TAG),
            hit(true, 0),
        ];
        let mut bytes = Vec::new();
        for h in &hits {
            encode_hit(&mut bytes, h);
        }
        assert_eq!(decode_hits(&bytes).unwrap(), hits);
        assert_eq!(bytes[27], 1 | HIT_BY_TAG, "a folder found by a tag");
        // A hit by name encodes to the bytes it always did.
        let mut plain = Vec::new();
        encode_hit(&mut plain, &hit(false, 0));
        let mut by_hand = vec![0u8, 0x20, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 4, 0];
        by_hand.extend_from_slice(b"C:\\a");
        assert_eq!(plain, by_hand);
    }

    /// `wtf8` and `wide` cross the pipe between an app and a service of any two versions. Left out when off, a
    /// request is the JSON an app from before sent, and a service from before reads one that has them.
    #[test]
    fn names_as_the_disk_has_them_are_asked_for_only_by_a_newer_app() {
        #[derive(Deserialize, Debug, PartialEq)]
        #[serde(tag = "op", rename_all = "camelCase")]
        enum Before {
            Search(SearchRequest),
            Sizes { path: String },
            Usage(UsageRequest),
            List { path: String },
        }
        let Request::Search { search, .. } = search_request() else {
            unreachable!()
        };
        let usage = UsageRequest {
            path: r"C:\Users".into(),
            depth: 2,
            max_items: 9,
            since: None,
        };
        // "C:\Users\a" and an unpaired surrogate.
        let units: Vec<u16> = r"C:\Users\a".encode_utf16().chain([0xD800]).collect();
        let lossy = String::from_utf16_lossy(&units);
        let cases = [
            (
                Request::Search {
                    search: search.clone(),
                    wtf8: true,
                },
                Before::Search(search.clone()),
            ),
            (
                Request::Usage {
                    usage: usage.clone(),
                    wtf8: true,
                },
                Before::Usage(usage.clone()),
            ),
            (
                Request::Sizes {
                    path: lossy.clone(),
                    count: false,
                    wide: Some(units.clone()),
                },
                Before::Sizes { path: lossy.clone() },
            ),
            (
                Request::List {
                    path: lossy.clone(),
                    wide: Some(units.clone()),
                    wtf8: true,
                },
                Before::List { path: lossy.clone() },
            ),
        ];
        for (request, before) in cases {
            let json = serde_json::to_string(&request).unwrap();
            assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), request, "{json}");
            assert_eq!(serde_json::from_str::<Before>(&json).unwrap(), before, "{json}");
        }
        let asked = Request::List {
            path: lossy.clone(),
            wide: Some(units),
            wtf8: true,
        };
        assert!(
            serde_json::to_string(&asked)
                .unwrap()
                .ends_with(r#""wide":[67,58,92,85,115,101,114,115,92,97,55296],"wtf8":true}"#)
        );
        // Off, they are left out, and what an app from before sends reads as off.
        let plain = Request::List {
            path: r"C:\Users".into(),
            wide: None,
            wtf8: false,
        };
        let json = serde_json::to_string(&plain).unwrap();
        assert_eq!(json, r#"{"op":"list","path":"C:\\Users"}"#);
        assert_eq!(serde_json::from_str::<Request>(&json).unwrap(), plain);
        let usage_json = serde_json::to_string(&Request::Usage { usage, wtf8: false }).unwrap();
        assert!(!usage_json.contains("wtf8"), "{usage_json}");
        let search_json = serde_json::to_string(&Request::Search { search, wtf8: true }).unwrap();
        assert!(
            search_json.ends_with(r#""maxResults":50000,"wtf8":true}"#),
            "{search_json}"
        );
    }

    /// A name that isn't valid Unicode goes to an app from before as UTF-8 with U+FFFD, since a frame that holds a
    /// name that isn't UTF-8 is dropped whole there.
    #[test]
    fn names_go_out_as_utf8_unless_wtf8_is_asked_for() {
        // "C:\a" and an unpaired surrogate.
        let odd = [b"C:\\a".as_slice(), &[0xED, 0xA0, 0x80]].concat();
        assert_eq!(&*wire_name(&odd, true), odd.as_slice());
        assert_eq!(&*wire_name(&odd, false), "C:\\a\u{FFFD}".as_bytes());
        assert!(matches!(wire_name(b"C:\\plain", false), Cow::Borrowed(_)));
        let frame = |path: &[u8]| {
            let mut bytes = Vec::new();
            encode_hit_raw(&mut bytes, path, false, 0x20, 1, 2, 0);
            bytes
        };
        assert_eq!(
            decode_hits(&frame(&wire_name(&odd, true))),
            Err(DecodeError::NotUtf8("search results"))
        );
        assert_eq!(
            decode_hits(&frame(&wire_name(&odd, false))).unwrap()[0].path,
            "C:\\a\u{FFFD}"
        );
    }

    /// A name too long for its 16-bit length is cut between two characters, not inside one, which would make the
    /// whole map unreadable.
    #[test]
    fn a_map_item_with_a_name_too_long_is_cut_between_characters() {
        let name = format!("a{}", "\u{20AC}".repeat(21_845));
        assert_eq!(name.len(), 65_536);
        let node = UsageNode {
            parent: NO_PARENT,
            name,
            dir: true,
            size: 1,
            modified: 0,
            attrs: 0x10,
        };
        let mut payload = Vec::new();
        encode_usage_node(&mut payload, &node);
        let nodes = decode_usage(&payload).unwrap();
        assert_eq!(nodes[0].name.len(), 65_533);
        assert!(node.name.starts_with(&nodes[0].name));
    }

    #[test]
    fn converts_filetimes() {
        assert_eq!(unix_ms(116_444_736_000_000_000), 0);
        assert_eq!(unix_ms(133_000_000_000_000_000), 1_655_526_400_000);
        assert_eq!(unix_ms(0), 0);
    }
}
