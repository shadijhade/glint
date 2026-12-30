//! NTFS file records ("FILE" records of the Master File Table) parsed from raw bytes: what the index
//! needs from each (names and their folders, size, last write time, attributes), plus the data runs
//! that say where the $MFT itself lies.
//!
//! Layouts follow the NTFS on-disk format as documented by the Linux NTFS project (layout.h) and
//! Microsoft's `FILE_RECORD_SEGMENT_HEADER` / `ATTRIBUTE_RECORD_HEADER`. Every offset is bounds-checked:
//! a malformed record is skipped, never trusted.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]
#![cfg_attr(
    not(test),
    deny(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)
)]

use crate::le::{i64_at, u16_at, u32_at, u64_at};
use crate::wtf8::Wtf8Buf;
use glint_query::is_mark;

/// Type code of the `$STANDARD_INFORMATION` attribute.
pub const ATTR_STANDARD_INFORMATION: u32 = 0x10;
/// Type code of the `$ATTRIBUTE_LIST` attribute.
pub const ATTR_ATTRIBUTE_LIST: u32 = 0x20;
/// Type code of the `$FILE_NAME` attribute.
pub const ATTR_FILE_NAME: u32 = 0x30;
/// Type code of the `$DATA` attribute.
pub const ATTR_DATA: u32 = 0x80;
const ATTR_END: u32 = 0xFFFF_FFFF;

/// Flags of a non-resident attribute whose value is compressed, or has parts that no clusters hold. Its header says in a
/// field of its own what the value takes of the volume.
const COMPRESSED_OR_SPARSE: u16 = 0x0001 | 0x8000;

const RECORD_IN_USE: u16 = 0x1;
const RECORD_IS_DIRECTORY: u16 = 0x2;

/// A `$FILE_NAME` in the POSIX namespace, which allows names Win32 and DOS don't.
pub const NAMESPACE_POSIX: u8 = 0;
/// A `$FILE_NAME` in the Win32 namespace, a long name Windows accepts.
pub const NAMESPACE_WIN32: u8 = 1;
/// A `$FILE_NAME` in the DOS namespace, an 8.3 alias of another name.
pub const NAMESPACE_DOS: u8 = 2;
/// A `$FILE_NAME` in both the Win32 and DOS namespaces, so it has no separate alias.
pub const NAMESPACE_WIN32_AND_DOS: u8 = 3;

/// Bits $`STANDARD_INFORMATION` keeps that Windows never reports as file attributes: 0x40000 marks
/// extended attributes (system DLLs have them; in directory listings the same value means "recall
/// on open"), and 0x10000000 and 0x20000000 mark the presence of indexes.
const INTERNAL_ATTRIBUTES: u32 = 0x0004_0000 | 0x1000_0000 | 0x2000_0000;

/// Update sequence arrays protect every 512 bytes of a record, whatever the sector size.
const FIXUP_STRIDE: usize = 512;

/// A volume's layout, as `FSCTL_GET_NTFS_VOLUME_DATA` gives it (volume.rs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    /// Bytes per sector.
    pub bytes_per_sector: u32,
    /// Bytes per cluster.
    pub bytes_per_cluster: u32,
    /// Bytes per file record in the `$MFT`.
    pub record_size: u32,
    /// First cluster of the $MFT.
    pub mft_lcn: u64,
    /// Sectors on the volume.
    pub total_sectors: u64,
}

/// A run of clusters: `lcn` is None for a sparse run (no clusters on disk).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// The run's first cluster, as a logical cluster number.
    pub lcn: Option<u64>,
    /// How many clusters the run covers.
    pub clusters: u64,
}

/// Why an attribute's mapping pairs don't decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunsError {
    /// A run's header or fields are cut short or out of range.
    #[error("malformed data run")]
    Malformed,
    /// A run starts 2^63 clusters or more into the volume, where the running cluster number would overflow: past any
    /// volume's end. Nothing here knows the volume's own size; reading a run past it fails when it is read.
    #[error("data run past any volume's end")]
    PastEnd,
    /// A run starts before the volume's first cluster.
    #[error("data run before the volume start")]
    BeforeStart,
    /// A run has no clusters.
    #[error("empty data run")]
    Empty,
    /// The runs end without their terminating zero byte.
    #[error("unterminated data runs")]
    Unterminated,
}

/// Reads a little-endian number of up to 8 bytes. `fill` sets the bits above them. It is 0, or -1 for a negative
/// number.
fn le_number(bytes: &[u8], fill: i64) -> i64 {
    bytes.iter().rev().fold(fill, |value, &b| (value << 8) | i64::from(b))
}

/// Decodes a non-resident attribute's mapping pairs.
///
/// # Errors
///
/// `Malformed` when a run's header or fields are cut short or out of range, `PastEnd` when a run's start is past any
/// volume's end (2^63 clusters or more in), `BeforeStart` when it is before the volume's first cluster, `Empty` when a
/// run has no clusters, and `Unterminated` when the runs don't end.
pub fn parse_runs(mapping: &[u8]) -> Result<Vec<Run>, RunsError> {
    let mut runs = Vec::new();
    let mut lcn: i64 = 0;
    let mut rest = mapping;
    while let Some((&header, fields)) = rest.split_first() {
        if header == 0 {
            return Ok(runs);
        }
        let (len_size, off_size) = (usize::from(header & 0xF), usize::from(header >> 4));
        if !(1..=8).contains(&len_size) || off_size > 8 {
            return Err(RunsError::Malformed);
        }
        let (length, fields) = fields.split_at_checked(len_size).ok_or(RunsError::Malformed)?;
        let (offset, next) = fields.split_at_checked(off_size).ok_or(RunsError::Malformed)?;
        rest = next;
        let clusters = le_number(length, 0);
        let run = if offset.is_empty() {
            Run {
                lcn: None,
                clusters: clusters.cast_unsigned(),
            }
        } else {
            let negative = offset.last().is_some_and(|&b| b & 0x80 != 0);
            lcn = lcn
                .checked_add(le_number(offset, if negative { -1 } else { 0 }))
                .ok_or(RunsError::PastEnd)?;
            if lcn < 0 {
                return Err(RunsError::BeforeStart);
            }
            Run {
                lcn: Some(lcn.cast_unsigned()),
                clusters: clusters.cast_unsigned(),
            }
        };
        if clusters <= 0 {
            return Err(RunsError::Empty);
        }
        runs.push(run);
    }
    Err(RunsError::Unterminated)
}

/// Undoes the update sequence protection (the last two bytes of every 512 were swapped out for a
/// check value when the record was written). With `strict`, a sector whose check value is missing
/// means a torn or corrupt record and fails the whole record; otherwise such sectors are taken as
/// already fixed up, which is what records read through the file system can look like.
pub fn apply_fixups(record: &mut [u8], strict: bool) -> bool {
    let (Some(offset), Some(count)) = (u16_at(record, 4), u16_at(record, 6)) else {
        return false;
    };
    let (offset, count) = (usize::from(offset), usize::from(count));
    if count < 2 || offset + 2 * count > record.len() || (count - 1) * FIXUP_STRIDE > record.len() {
        return false;
    }
    let check = u16_at(record, offset);
    for i in 1..count {
        let end = i * FIXUP_STRIDE - 2;
        if u16_at(record, end) == check {
            let saved = offset + 2 * i;
            record.copy_within(saved..saved + 2, end);
        } else if strict {
            return false;
        }
    }
    true
}

/// One attribute's header and where its value lies.
#[derive(Debug, Clone, Copy)]
pub struct Attribute<'a> {
    /// The attribute's type code (`ATTR_*`).
    pub kind: u32,
    /// Length of the attribute's own name in UTF-16 units (0 for the default $DATA stream).
    pub name_len: u8,
    /// The name itself, as UTF-16LE bytes.
    pub name: &'a [u8],
    /// Where the attribute's value is.
    pub body: Body<'a>,
}

/// The streams Glint keeps a file's marks in (`file:glint.tags`, `.label`, `.comment`): a resident one is
/// read with the rest of the record. One that isn't, or that has a zero in it, makes the record far.
const TAGS_STREAM: &str = "glint.tags";
const LABEL_STREAM: &str = "glint.label";
const COMMENT_STREAM: &str = "glint.comment";

/// How much of a comment is kept.
pub const COMMENT_KEPT: usize = 4096;
/// How much of a label is kept.
const LABEL_KEPT: usize = 256;

/// Whether an attribute's name (UTF-16LE bytes) is `stream`, without regard to ASCII case: NTFS opens
/// `Glint.Tags` as `glint.tags` and keeps the case it was made with.
fn is_stream(name: &[u8], stream: &str) -> bool {
    let units = name.as_chunks::<2>().0;
    name.len() == 2 * stream.len()
        && units
            .iter()
            .zip(stream.bytes())
            .all(|(&[low, high], s)| high == 0 && low.eq_ignore_ascii_case(&s))
}

/// The stream that holds what is in a file Windows compressed itself (`compact /exe`, Compact OS). The file's own
/// stream then has no clusters.
const PACKED_STREAM: &str = "WofCompressedData";

/// How long the clusters of nearly every NTFS volume are, in bytes.
const USUAL_CLUSTER: u64 = 4096;

/// Whether an attribute's name is one of the marks' streams.
fn is_mark_stream(name: &[u8]) -> bool {
    [TAGS_STREAM, LABEL_STREAM, COMMENT_STREAM]
        .iter()
        .any(|stream| is_stream(name, stream))
}

/// The longest start of `text` that is at most `max` bytes and ends on a character.
fn cut(text: &str, max: usize) -> &str {
    text.split_at(text.floor_char_boundary(max)).0
}

/// A file's label from its label stream: the first line with anything to see in it, trimmed, at most 256 bytes.
pub fn label_text(value: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(value);
    let line = text.lines().map(str::trim).find(|l| is_mark(l))?;
    let line = cut(line, LABEL_KEPT).trim_end();
    is_mark(line).then(|| line.to_string())
}

/// A file's comment from its comment stream: the first 4 KB (a character the cut breaks is dropped), line ends
/// as `\n`, trailing white space trimmed.
#[must_use]
pub fn comment_text(value: &[u8]) -> Option<String> {
    let head = value.get(..COMMENT_KEPT).unwrap_or(value);
    // A cut inside a character leaves an incomplete one at the end: it is dropped, not made a U+FFFD.
    let text = match std::str::from_utf8(head) {
        Ok(text) => text.to_string(),
        Err(e) if e.error_len().is_none() => {
            String::from_utf8_lossy(head.get(..e.valid_up_to()).unwrap_or_default()).into_owned()
        }
        Err(_) => String::from_utf8_lossy(head).into_owned(),
    };
    let text = text.replace("\r\n", "\n");
    // Each byte that isn't UTF-8 became a three-byte U+FFFD: the cap is on what is kept, so it is cut again.
    let text = cut(&text, COMMENT_KEPT).trim_end();
    is_mark(text).then(|| text.to_string())
}

/// A file's tags from its tags stream: one per line, UTF-8, lines with nothing to see in them left out.
pub fn tags_text(value: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(value);
    let tags: Vec<&str> = text.lines().map(str::trim).filter(|t| is_mark(t)).take(64).collect();
    (!tags.is_empty()).then(|| tags.join("\n"))
}

/// The value of an attribute.
#[derive(Debug, Clone, Copy)]
pub enum Body<'a> {
    /// The value is in the record itself.
    Resident(&'a [u8]),
    /// The value is in clusters outside the record.
    NonResident {
        /// The first virtual cluster number the runs map.
        lowest_vcn: u64,
        /// The value's real size in bytes.
        data_size: u64,
        /// The bytes its clusters take of the volume. Like the size, only the first extent says it.
        allocated: u64,
        /// The mapping pairs that locate the clusters, not yet decoded (`parse_runs`).
        runs: &'a [u8],
    },
}

/// The fixed part of a file record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// The record's sequence number, which NTFS bumps when it reuses the record.
    pub seq: u16,
    /// `RECORD_IN_USE` and `RECORD_IS_DIRECTORY` bits.
    pub flags: u16,
    /// Reference to the base record when this is an extension record, else 0.
    pub base: u64,
    attrs_offset: usize,
    used: usize,
}

/// `held` with `more` bytes, for what the parts of a file's data take up.
#[must_use]
pub fn and_more(held: Option<u64>, more: Option<u64>) -> Option<u64> {
    match (held, more) {
        (Some(held), Some(more)) => Some(held.saturating_add(more)),
        (held, more) => held.or(more),
    }
}

impl Header {
    /// Whether the record holds a file or folder.
    #[must_use]
    pub fn in_use(&self) -> bool {
        self.flags & RECORD_IN_USE != 0
    }
    /// Whether the record is a folder.
    #[must_use]
    pub fn dir(&self) -> bool {
        self.flags & RECORD_IS_DIRECTORY != 0
    }
}

/// The header of a record (fixups already applied), if it is one.
#[must_use]
pub fn header(record: &[u8]) -> Option<Header> {
    if record.get(0..4)? != b"FILE" {
        return None;
    }
    let header = Header {
        seq: u16_at(record, 0x10)?,
        flags: u16_at(record, 0x16)?,
        base: u64_at(record, 0x20)?,
        attrs_offset: usize::from(u16_at(record, 0x14)?),
        used: (u32_at(record, 0x18)? as usize).min(record.len()),
    };
    (header.attrs_offset >= 0x30 && header.attrs_offset < header.used).then_some(header)
}

/// The record's attributes in order, stopping at the end marker or anything out of bounds.
pub fn attributes<'a>(record: &'a [u8], header: &Header) -> impl Iterator<Item = Attribute<'a>> + 'a {
    let used = header.used;
    let mut at = header.attrs_offset;
    std::iter::from_fn(move || {
        let kind = u32_at(record, at)?;
        let len = u32_at(record, at + 4)? as usize;
        if kind == ATTR_END || len < 0x18 || at + len > used {
            return None;
        }
        let attr = record.get(at..at + len)?;
        at += len;
        let (non_resident, name_len) = (*attr.get(8)?, *attr.get(9)?);
        let name_at = usize::from(u16_at(attr, 10)?);
        let name = attr.get(name_at..name_at + usize::from(name_len) * 2).unwrap_or(&[]);
        let body = if non_resident == 0 {
            let size = u32_at(attr, 0x10)? as usize;
            let offset = usize::from(u16_at(attr, 0x14)?);
            Body::Resident(attr.get(offset..offset.checked_add(size)?)?)
        } else {
            let runs = usize::from(u16_at(attr, 0x20)?);
            let in_part = u16_at(attr, 0x0C)? & COMPRESSED_OR_SPARSE != 0;
            Body::NonResident {
                lowest_vcn: u64_at(attr, 0x10)?,
                data_size: u64_at(attr, 0x30)?,
                allocated: u64_at(attr, if in_part { 0x40 } else { 0x28 }).unwrap_or(0),
                runs: attr.get(runs..)?,
            }
        };
        Some(Attribute {
            kind,
            name_len,
            name,
            body,
        })
    })
}

/// One $`FILE_NAME`: a name of the file in folder `parent` (a file reference).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName {
    /// File reference of the folder the name is in.
    pub parent: u64,
    /// The name's namespace (`NAMESPACE_*`).
    pub namespace: u8,
    /// The name, unpaired surrogates included.
    pub name: Wtf8Buf,
}

/// Reads a $`FILE_NAME` value. None for a DOS 8.3 alias (the index keeps the long name beside it) and for a value too
/// short for the name it claims. The alias is told apart before anything is decoded: a drive has millions of them
/// and each used to cost two heap allocations to be thrown away.
#[must_use]
pub fn file_name(value: &[u8]) -> Option<FileName> {
    if value.get(0x41) == Some(&NAMESPACE_DOS) {
        return None;
    }
    let len = usize::from(*value.get(0x40)?);
    let namespace = *value.get(0x41)?;
    let raw = value.get(0x42..0x42 + 2 * len)?;
    // One allocation, sized for an all-ASCII name (the usual one). An unpaired surrogate is kept.
    let name = raw
        .as_chunks::<2>()
        .0
        .iter()
        .map(|unit| u16::from_le_bytes(*unit))
        .collect();
    Some(FileName {
        parent: u64_at(value, 0)?,
        namespace,
        name,
    })
}

/// Where a non-resident attribute list's bytes are, when they don't fit in the base record.
#[derive(Debug, Clone, PartialEq)]
pub enum AttributeList {
    /// The list is in the record, as these bytes.
    Resident(Vec<u8>),
    /// The list is in clusters outside the record.
    NonResident {
        /// The clusters that hold the list.
        runs: Vec<Run>,
        /// The list's size in bytes.
        size: u64,
    },
}

/// What the index takes from one record.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Parsed {
    /// The record's sequence number.
    pub seq: u16,
    /// Whether the record is in use.
    pub in_use: bool,
    /// Whether it is a folder.
    pub dir: bool,
    /// Base record reference for an extension record, else 0.
    pub base: u64,
    /// From $`STANDARD_INFORMATION`: last write time and attributes (base records only).
    pub modified: Option<i64>,
    /// `FILE_ATTRIBUTE_*` bits from `$STANDARD_INFORMATION`, without the ones Windows never reports.
    pub attrs: u32,
    /// Names, DOS 8.3 aliases left out.
    pub names: Vec<FileName>,
    /// Size of the unnamed data stream, from its first extent.
    pub size: Option<u64>,
    /// What the file's data takes up on the volume: its unnamed stream, and the one a file has beside it that Windows
    /// compressed itself. None when the record has neither's first extent.
    pub on_disk: Option<u64>,
    /// Where the attribute list is, for a record that has one.
    pub attribute_list: Option<AttributeList>,
    /// Glint's tags, from a resident `glint.tags` stream (one per line).
    pub tags: Option<String>,
    /// Its label, from a resident `glint.label` stream.
    pub label: Option<String>,
    /// Its comment, from a resident `glint.comment` stream.
    pub comment: Option<String>,
    /// A mark stream that isn't resident or has a zero in it, or an attribute list that isn't resident: what the
    /// record shows may be older than what Windows holds, so the marks are read through the file system.
    pub far: bool,
}

/// Parses one record in place (fixups are applied to `record`). None when it isn't a valid file record.
pub fn parse(record: &mut [u8], strict: bool) -> Option<Parsed> {
    if record.get(0..4)? != b"FILE" || !apply_fixups(record, strict) {
        return None;
    }
    let header = header(record)?;
    let mut parsed = Parsed {
        seq: header.seq,
        in_use: header.in_use(),
        dir: header.dir(),
        base: header.base,
        ..Default::default()
    };
    if !parsed.in_use {
        return Some(parsed);
    }
    for attr in attributes(record, &header) {
        match (attr.kind, attr.body) {
            (ATTR_STANDARD_INFORMATION, Body::Resident(value)) => {
                parsed.modified = i64_at(value, 0x08);
                parsed.attrs = u32_at(value, 0x20).unwrap_or(0) & !INTERNAL_ATTRIBUTES;
            }
            (ATTR_FILE_NAME, Body::Resident(value)) => {
                if let Some(name) = file_name(value) {
                    parsed.names.push(name);
                }
            }
            (ATTR_DATA, body) if attr.name_len == 0 => match body {
                Body::Resident(value) => {
                    parsed.size = Some(value.len() as u64);
                    // A value in the record takes up nothing beside the table of files, as Windows' own window says too.
                    parsed.on_disk = and_more(parsed.on_disk, Some(0));
                }
                Body::NonResident {
                    lowest_vcn: 0,
                    data_size,
                    allocated,
                    ..
                } => {
                    parsed.size = Some(data_size);
                    parsed.on_disk = and_more(parsed.on_disk, Some(allocated));
                }
                Body::NonResident { .. } => {}
            },
            (
                ATTR_DATA,
                Body::NonResident {
                    lowest_vcn: 0,
                    allocated,
                    ..
                },
            ) if is_stream(attr.name, PACKED_STREAM) => parsed.on_disk = and_more(parsed.on_disk, Some(allocated)),
            // Windows counts a cluster for one that fits in the record.
            (ATTR_DATA, Body::Resident(value)) if is_stream(attr.name, PACKED_STREAM) && !value.is_empty() => {
                parsed.on_disk = and_more(parsed.on_disk, Some(USUAL_CLUSTER));
            }
            // The streams of a file just copied are zeros in its record. Windows writes what they hold there later,
            // and the journal says nothing of it. No mark has a zero in it.
            (ATTR_DATA, Body::Resident(value)) if is_mark_stream(attr.name) && value.contains(&0) => parsed.far = true,
            (ATTR_DATA, Body::Resident(value)) if is_stream(attr.name, TAGS_STREAM) => parsed.tags = tags_text(value),
            (ATTR_DATA, Body::Resident(value)) if is_stream(attr.name, LABEL_STREAM) => {
                parsed.label = label_text(value);
            }
            (ATTR_DATA, Body::Resident(value)) if is_stream(attr.name, COMMENT_STREAM) => {
                parsed.comment = comment_text(value);
            }
            (ATTR_DATA, Body::NonResident { .. }) if is_mark_stream(attr.name) => parsed.far = true,
            (ATTR_ATTRIBUTE_LIST, Body::Resident(value)) => {
                parsed.attribute_list = Some(AttributeList::Resident(value.to_vec()));
            }
            (ATTR_ATTRIBUTE_LIST, Body::NonResident { data_size, runs, .. }) => {
                parsed.far = true;
                parsed.attribute_list = parse_runs(runs)
                    .ok()
                    .map(|runs| AttributeList::NonResident { runs, size: data_size });
            }
            _ => {}
        }
    }
    Some(parsed)
}

/// The records an attribute list points to for names and data (the base record's own number excluded).
#[must_use]
pub fn extension_records(list: &[u8], base: u64) -> Vec<u64> {
    let mut records = Vec::new();
    let mut at = 0;
    while let (Some(kind), Some(len)) = (u32_at(list, at), u16_at(list, at + 4)) {
        if len < 0x1A {
            break;
        }
        if let Some(reference) = u64_at(list, at + 0x10) {
            let number = reference & 0xFFFF_FFFF_FFFF;
            if (kind == ATTR_FILE_NAME || kind == ATTR_DATA) && number != base && !records.contains(&number) {
                records.push(number);
            }
        }
        at += usize::from(len);
    }
    records
}

/// The unnamed $DATA extents of a record as (first VCN, data size when it's the first extent, runs):
/// how the $MFT finds itself.
#[must_use]
pub fn data_extents(record: &[u8]) -> Vec<(u64, Option<u64>, Vec<Run>)> {
    let Some(header) = header(record) else {
        return Vec::new();
    };
    attributes(record, &header)
        .filter(|a| a.kind == ATTR_DATA && a.name_len == 0)
        .filter_map(|a| match a.body {
            Body::NonResident {
                lowest_vcn,
                data_size,
                runs,
                ..
            } => Some((
                lowest_vcn,
                (lowest_vcn == 0).then_some(data_size),
                parse_runs(runs).ok()?,
            )),
            Body::Resident(_) => None,
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Builds file records the way NTFS writes them, update sequence included.
    pub(crate) struct RecordBuilder {
        bytes: Vec<u8>,
        at: usize,
        /// Where the attribute added last starts.
        last: usize,
        /// How long the header of an attribute in clusters is: a compressed or sparse one's has a field more.
        header: usize,
    }

    impl RecordBuilder {
        pub(crate) fn new(size: usize, seq: u16, flags: u16, base: u64) -> Self {
            let mut bytes = vec![0u8; size];
            bytes[0..4].copy_from_slice(b"FILE");
            let count = size / FIXUP_STRIDE + 1;
            bytes[4..6].copy_from_slice(&0x30u16.to_le_bytes());
            bytes[6..8].copy_from_slice(&u16::try_from(count).unwrap().to_le_bytes());
            bytes[0x10..0x12].copy_from_slice(&seq.to_le_bytes());
            bytes[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
            bytes[0x1C..0x20].copy_from_slice(&u32::try_from(size).unwrap().to_le_bytes());
            bytes[0x20..0x28].copy_from_slice(&base.to_le_bytes());
            let attrs = (0x30 + 2 * count + 7) & !7;
            bytes[0x14..0x16].copy_from_slice(&u16::try_from(attrs).unwrap().to_le_bytes());
            RecordBuilder {
                bytes,
                at: attrs,
                last: attrs,
                header: 0x40,
            }
        }

        fn attribute(
            &mut self,
            kind: u32,
            name: &[u16],
            resident: Option<&[u8]>,
            non_resident: Option<(u64, u64, &[u8])>,
        ) -> &mut Self {
            let header = if resident.is_some() { 0x18 } else { self.header };
            let name_at = header;
            let value_at = (name_at + 2 * name.len() + 7) & !7;
            let body_len = resident.map_or_else(|| non_resident.unwrap().2.len(), <[u8]>::len);
            let len = (value_at + body_len + 7) & !7;
            let a = &mut self.bytes[self.at..self.at + len];
            a[0..4].copy_from_slice(&kind.to_le_bytes());
            a[4..8].copy_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
            a[9] = u8::try_from(name.len()).unwrap();
            a[10..12].copy_from_slice(&u16::try_from(name_at).unwrap().to_le_bytes());
            for (i, u) in name.iter().enumerate() {
                a[name_at + 2 * i..name_at + 2 * i + 2].copy_from_slice(&u.to_le_bytes());
            }
            match (resident, non_resident) {
                (Some(value), _) => {
                    a[0x10..0x14].copy_from_slice(&u32::try_from(value.len()).unwrap().to_le_bytes());
                    a[0x14..0x16].copy_from_slice(&u16::try_from(value_at).unwrap().to_le_bytes());
                    a[value_at..value_at + value.len()].copy_from_slice(value);
                }
                (None, Some((lowest_vcn, data_size, runs))) => {
                    a[8] = 1;
                    a[0x10..0x18].copy_from_slice(&lowest_vcn.to_le_bytes());
                    a[0x20..0x22].copy_from_slice(&u16::try_from(value_at).unwrap().to_le_bytes());
                    a[0x30..0x38].copy_from_slice(&data_size.to_le_bytes());
                    a[value_at..value_at + runs.len()].copy_from_slice(runs);
                }
                _ => unreachable!(),
            }
            self.last = self.at;
            self.at += len;
            self
        }

        pub(crate) fn std_info(&mut self, modified: i64, attrs: u32) -> &mut Self {
            let mut value = [0u8; 0x48];
            value[0x08..0x10].copy_from_slice(&modified.to_le_bytes());
            value[0x20..0x24].copy_from_slice(&attrs.to_le_bytes());
            self.attribute(ATTR_STANDARD_INFORMATION, &[], Some(&value), None)
        }

        pub(crate) fn file_name(&mut self, parent: u64, namespace: u8, name: &str) -> &mut Self {
            self.file_name_units(parent, namespace, &name.encode_utf16().collect::<Vec<u16>>())
        }

        /// A name as its UTF-16 units, which may hold an unpaired surrogate.
        pub(crate) fn file_name_units(&mut self, parent: u64, namespace: u8, units: &[u16]) -> &mut Self {
            let mut value = vec![0u8; 0x42 + 2 * units.len()];
            value[0..8].copy_from_slice(&parent.to_le_bytes());
            value[0x40] = u8::try_from(units.len()).unwrap();
            value[0x41] = namespace;
            for (i, u) in units.iter().enumerate() {
                value[0x42 + 2 * i..0x44 + 2 * i].copy_from_slice(&u.to_le_bytes());
            }
            self.attribute(ATTR_FILE_NAME, &[], Some(&value), None)
        }

        pub(crate) fn data(&mut self, value: &[u8]) -> &mut Self {
            self.attribute(ATTR_DATA, &[], Some(value), None)
        }

        /// A resident named data stream (`glint.tags`...).
        pub(crate) fn stream(&mut self, name: &str, value: &[u8]) -> &mut Self {
            let name: Vec<u16> = name.encode_utf16().collect();
            self.attribute(ATTR_DATA, &name, Some(value), None)
        }

        /// A named data stream that isn't resident.
        pub(crate) fn far_stream(&mut self, name: &str, size: u64) -> &mut Self {
            let name: Vec<u16> = name.encode_utf16().collect();
            self.attribute(ATTR_DATA, &name, None, Some((0, size, &[0])))
        }

        pub(crate) fn data_runs(&mut self, stream: &str, lowest_vcn: u64, size: u64, runs: &[u8]) -> &mut Self {
            let name: Vec<u16> = stream.encode_utf16().collect();
            self.attribute(ATTR_DATA, &name, None, Some((lowest_vcn, size, runs)))
        }

        /// What the attribute added last takes of the volume.
        pub(crate) fn takes(&mut self, allocated: u64) -> &mut Self {
            let at = self.last + 0x28;
            self.bytes[at..at + 8].copy_from_slice(&allocated.to_le_bytes());
            self
        }

        /// The unnamed data stream of a compressed or sparse file, whose clusters are there for `real` bytes.
        pub(crate) fn data_in_part(&mut self, size: u64, allocated: u64, real: u64) -> &mut Self {
            self.header = 0x48;
            self.data_runs("", 0, size, &[0]).takes(allocated);
            self.header = 0x40;
            let at = self.last;
            self.bytes[at + 0x0C..at + 0x0E].copy_from_slice(&0x8001u16.to_le_bytes());
            self.bytes[at + 0x40..at + 0x48].copy_from_slice(&real.to_le_bytes());
            self
        }

        pub(crate) fn attribute_list(&mut self, entries: &[(u32, u64)]) -> &mut Self {
            let mut value = Vec::new();
            for &(kind, reference) in entries {
                let mut entry = [0u8; 0x20];
                entry[0..4].copy_from_slice(&kind.to_le_bytes());
                entry[4..6].copy_from_slice(&0x20u16.to_le_bytes());
                entry[0x10..0x18].copy_from_slice(&reference.to_le_bytes());
                value.extend_from_slice(&entry);
            }
            self.attribute(ATTR_ATTRIBUTE_LIST, &[], Some(&value), None)
        }

        /// The finished record as written to disk: end marker, used size, and update sequence.
        pub(crate) fn build(&mut self) -> Vec<u8> {
            let mut bytes = self.bytes.clone();
            bytes[self.at..self.at + 4].copy_from_slice(&ATTR_END.to_le_bytes());
            bytes[0x18..0x1C].copy_from_slice(&u32::try_from(self.at + 8).unwrap().to_le_bytes());
            let count = u16_at(&bytes, 6).unwrap() as usize;
            let check = [0x5A, 0xA5];
            bytes[0x30..0x32].copy_from_slice(&check);
            for i in 1..count {
                let end = i * FIXUP_STRIDE - 2;
                let saved = [bytes[end], bytes[end + 1]];
                bytes[0x30 + 2 * i..0x32 + 2 * i].copy_from_slice(&saved);
                bytes[end..end + 2].copy_from_slice(&check);
            }
            bytes
        }
    }

    fn marked_record(build: impl FnOnce(&mut RecordBuilder)) -> Parsed {
        let mut b = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0);
        b.file_name(0x5 | (5 << 48), NAMESPACE_WIN32, "m.txt").data(b"x");
        build(&mut b);
        parse(&mut b.build(), true).unwrap()
    }

    #[test]
    fn a_record_with_the_three_streams_resident_says_its_marks_and_is_not_far() {
        let p = marked_record(|b| {
            b.stream("glint.label", b"Important\n")
                .stream("glint.tags", b"a\nb\n")
                .stream("glint.comment", b"Hi\r\nthere\r\n");
        });
        assert_eq!(p.label.as_deref(), Some("Important"));
        assert_eq!(p.tags.as_deref(), Some("a\nb"));
        assert_eq!(p.comment.as_deref(), Some("Hi\nthere"));
        assert!(!p.far);
    }

    #[test]
    fn a_stream_named_glint_label_in_any_case_is_the_label() {
        let p = marked_record(|b| {
            b.stream("Glint.Label", b"Red").stream("GLINT.TAGS", b"t");
        });
        assert_eq!((p.label.as_deref(), p.tags.as_deref()), (Some("Red"), Some("t")));
    }

    #[test]
    fn a_comment_that_left_the_record_makes_it_far_and_its_resident_tags_are_still_read() {
        let p = marked_record(|b| {
            b.far_stream("glint.comment", 9000).stream("glint.tags", b"work");
        });
        assert!(p.far);
        assert_eq!((p.tags.as_deref(), p.comment), (Some("work"), None));
    }

    /// The record of a file just copied has its streams at their full size, and zeros in them.
    #[test]
    fn a_mark_stream_with_a_zero_in_it_is_no_mark_and_makes_the_record_far() {
        for stream in ["glint.label", "Glint.Tags", "glint.comment"] {
            let p = marked_record(|b| {
                b.stream(stream, &[0; 7]);
            });
            assert_eq!(
                (p.label, p.tags, p.comment, p.far),
                (None, None, None, true),
                "{stream}"
            );
        }
        let p = marked_record(|b| {
            b.stream("glint.label", b"Final\n")
                .stream("glint.tags", b"launch\n\0\0");
        });
        assert_eq!((p.label.as_deref(), p.tags, p.far), (Some("Final"), None, true));
        let other = marked_record(|b| {
            b.stream("glint.other", &[0; 7]);
        });
        assert!(!other.far, "what else a file keeps in its streams is no mark");
    }

    #[test]
    fn a_line_with_nothing_to_see_in_it_is_no_mark() {
        assert_eq!(label_text(b"\0\0\nFinal\n").as_deref(), Some("Final"));
        assert_eq!(
            tags_text("\u{200B}\nlaunch\n\0\n".as_bytes()).as_deref(),
            Some("launch")
        );
        let zeros = [0; 7];
        assert_eq!(
            (label_text(&zeros), tags_text(&zeros), comment_text(&zeros)),
            (None, None, None)
        );
    }

    #[test]
    fn an_attribute_list_that_left_the_record_makes_it_far() {
        let p = marked_record(|b| {
            b.attribute(ATTR_ATTRIBUTE_LIST, &[], None, Some((0, 4096, &[0])));
        });
        assert!(p.far);
        assert!(!marked_record(|_| {}).far);
    }

    #[test]
    fn label_and_comment_text_are_cut_where_they_should_be() {
        assert_eq!(label_text(b"  Important \r\nsecond\n").as_deref(), Some("Important"));
        let long = label_text("é".repeat(300).as_bytes()).unwrap();
        assert!(long.len() <= 256 && long.chars().all(|c| c == 'é'));
        assert_eq!(label_text(b"\r\n\n  \n"), None);
        let comment = comment_text("é".repeat(5000).as_bytes()).unwrap();
        assert!(comment.len() <= COMMENT_KEPT && comment.len().is_multiple_of(2) && comment.chars().all(|c| c == 'é'));
        assert_eq!(comment_text(b"a\r\nb\r\n").as_deref(), Some("a\nb"));
        assert_eq!(comment_text(b"\n \n"), None);
        // Not UTF-8: no panic.
        assert!(comment_text(&[0xFF, 0xFE, b'a', 0x80]).is_some());
        assert!(label_text(&[0xFF, 0xFE]).is_some());
    }

    #[test]
    fn other_streams_are_not_marks() {
        let p = marked_record(|b| {
            b.stream("Zone.Identifier", b"[ZoneTransfer]")
                .stream("glint.other", b"x");
        });
        assert_eq!((p.label, p.tags, p.comment, p.far), (None, None, None, false));
    }

    #[test]
    fn parses_a_file_with_hard_links_and_a_dos_alias() {
        // 0x40000 (extended attributes) is NTFS-internal and must not read as "recall on open".
        let mut record = RecordBuilder::new(1024, 7, RECORD_IN_USE, 0)
            .std_info(133_000_000_000_000_000, 0x0040_0022 | 0x0004_0000)
            .file_name(0x5 | (5 << 48), NAMESPACE_WIN32, "Long file name.txt")
            .file_name(0x5 | (5 << 48), NAMESPACE_DOS, "LONGFI~1.TXT")
            .file_name(0x28 | (2 << 48), NAMESPACE_POSIX, "a much longer hard link name.txt")
            .data(b"hello")
            .build();
        // The last name spans the first 512-byte fixup boundary: it decodes because fixups go first.
        let parsed = parse(&mut record, true).unwrap();
        assert!(parsed.in_use && !parsed.dir);
        assert_eq!(
            (parsed.seq, parsed.base, parsed.attrs, parsed.size),
            (7, 0, 0x0040_0022, Some(5))
        );
        assert_eq!(parsed.modified, Some(133_000_000_000_000_000));
        let names: Vec<(u64, &[u8])> = parsed.names.iter().map(|n| (n.parent, n.name.as_bytes())).collect();
        assert_eq!(
            names,
            [
                (0x5 | (5 << 48), b"Long file name.txt".as_slice()),
                (0x28 | (2 << 48), b"a much longer hard link name.txt")
            ]
        );
    }

    fn name_value(namespace: u8, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let mut value = vec![0u8; 0x42 + 2 * units.len()];
        value[0..8].copy_from_slice(&(0x5u64 | (5 << 48)).to_le_bytes());
        value[0x40] = u8::try_from(units.len()).unwrap();
        value[0x41] = namespace;
        for (i, u) in units.iter().enumerate() {
            value[0x42 + 2 * i..0x44 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        value
    }

    #[test]
    fn names_from_a_damaged_disk_never_panic() {
        let full = "é".repeat(255);
        assert_eq!(
            file_name(&name_value(NAMESPACE_WIN32, &full)).unwrap().name,
            full.as_str()
        );
        let value = name_value(NAMESPACE_WIN32, "abc");
        // Every cut of the value, with every length byte over each cut, answers without panicking.
        for cut in 0..value.len() {
            for len in [0u8, 1, 3, 4, 254, 255] {
                let mut part = value[..cut].to_vec();
                if part.len() > 0x40 {
                    part[0x40] = len;
                }
                let _ = file_name(&part);
            }
        }
        assert_eq!(file_name(&value[..0x41]), None);
        assert_eq!(file_name(&value[..0x42]), None);
        let mut short = value.clone();
        short[0x40] = 4;
        assert_eq!(file_name(&short), None);
        // An unpaired surrogate is kept, and shows as U+FFFD.
        let mut broken = name_value(NAMESPACE_WIN32, "ab");
        broken[0x42..0x44].copy_from_slice(&0xD800u16.to_le_bytes());
        let name = file_name(&broken).unwrap().name;
        assert_eq!(name.to_wide(), [0xD800, u16::from(b'b')]);
        assert_eq!(crate::wtf8::lossy(name.as_bytes()), "\u{FFFD}b");
    }

    #[test]
    fn non_resident_sizes_come_from_the_first_extent() {
        let runs = [0x21, 0x10, 0x00, 0x01, 0x00];
        let mut record = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
            .std_info(1, 0x20)
            .file_name(5, NAMESPACE_WIN32_AND_DOS, "big.iso")
            .data_runs("Zone.Identifier", 0, 99, &runs)
            .data_runs("", 0, 4_700_000_000, &runs)
            .build();
        assert_eq!(parse(&mut record, true).unwrap().size, Some(4_700_000_000));
        // A later extent (in an extension record) says nothing about the size.
        let mut extension = RecordBuilder::new(1024, 3, RECORD_IN_USE, 0x4d | (1 << 48))
            .data_runs("", 16, 0, &runs)
            .build();
        let parsed = parse(&mut extension, true).unwrap();
        assert_eq!(
            (parsed.base, parsed.size, parsed.modified),
            (0x4d | (1 << 48), None, None)
        );
    }

    /// The sizes on disk that Windows gave for files made so: in the record, in clusters, compressed or sparse, and
    /// compressed by Windows itself.
    #[test]
    fn what_a_file_takes_up_is_what_its_header_says() {
        let taken = |build: &dyn Fn(&mut RecordBuilder)| {
            let mut b = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0);
            b.std_info(1, 0x20).file_name(5, NAMESPACE_WIN32_AND_DOS, "a.bin");
            build(&mut b);
            let parsed = parse(&mut b.build(), true).unwrap();
            (parsed.size, parsed.on_disk)
        };
        let runs = [0x21, 0x10, 0x00, 0x01, 0x00];
        let in_record = taken(&|b| {
            b.data(&[1; 100]);
        });
        assert_eq!(in_record, (Some(100), Some(0)));
        let empty = taken(&|b| {
            b.data(b"");
        });
        assert_eq!(empty, (Some(0), Some(0)));
        let plain = taken(&|b| {
            b.data_runs("", 0, 100_000, &runs).takes(102_400);
        });
        assert_eq!(plain, (Some(100_000), Some(102_400)));
        let compressed = taken(&|b| {
            b.data_in_part(620_000, 655_360, 77_824);
        });
        assert_eq!(compressed, (Some(620_000), Some(77_824)));
        let by_windows = taken(&|b| {
            b.data_in_part(620_000, 655_360, 0)
                .data_runs("WofCompressedData", 0, 43_000, &runs)
                .takes(45_056);
        });
        assert_eq!(by_windows, (Some(620_000), Some(45_056)));
        let small_by_windows = taken(&|b| {
            b.data_in_part(5000, 65_536, 0).stream("WofCompressedData", &[1; 309]);
        });
        assert_eq!(small_by_windows, (Some(5000), Some(4096)));
        // Other streams aren't the file's own, as Windows leaves them out too.
        let beside = taken(&|b| {
            b.data(b"hello").data_runs("extra", 0, 200_000, &runs).takes(204_800);
        });
        assert_eq!(beside, (Some(5), Some(0)));
        // A later extent says nothing of it, and a record without data has none.
        let later = taken(&|b| {
            b.data_runs("", 16, 0, &runs).takes(4096);
        });
        assert_eq!((later, taken(&|_| {})), ((None, None), (None, None)));
        assert_eq!(and_more(None, Some(8)), Some(8));
        assert_eq!(and_more(Some(u64::MAX), Some(8)), Some(u64::MAX));
    }

    #[test]
    fn directories_free_records_and_garbage() {
        let mut dir = RecordBuilder::new(4096, 2, RECORD_IN_USE | RECORD_IS_DIRECTORY, 0)
            .file_name(5, 1, "Users")
            .build();
        let parsed = parse(&mut dir, true).unwrap();
        assert!(parsed.dir && parsed.size.is_none());
        let mut free = RecordBuilder::new(1024, 9, 0, 0).file_name(5, 1, "deleted.txt").build();
        let parsed = parse(&mut free, true).unwrap();
        assert!(!parsed.in_use && parsed.names.is_empty());
        assert!(parse(&mut vec![0u8; 1024], true).is_none());
        let mut baad = dir.clone();
        baad[0..4].copy_from_slice(b"BAAD");
        assert!(parse(&mut baad, true).is_none());
    }

    #[test]
    fn torn_records_fail_only_strict_parsing() {
        let mut record = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
            .file_name(5, 1, "a.txt")
            .build();
        record[1022] ^= 0xFF;
        assert!(parse(&mut record.clone(), true).is_none());
        // Records the file system hands out may come with fixups already applied.
        let mut fixed = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
            .file_name(5, 1, "a.txt")
            .build();
        assert!(apply_fixups(&mut fixed, true));
        assert_eq!(parse(&mut fixed.clone(), false).unwrap().names[0].name, "a.txt");
    }

    #[test]
    fn attribute_lists_point_to_extension_records() {
        let mut record = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
            .std_info(1, 0)
            .attribute_list(&[
                (ATTR_STANDARD_INFORMATION, 50),
                (ATTR_FILE_NAME, 0x3d | (1 << 48)),
                (ATTR_DATA, 62),
                (ATTR_DATA, 62),
                (ATTR_FILE_NAME, 50),
            ])
            .build();
        let parsed = parse(&mut record, true).unwrap();
        let Some(AttributeList::Resident(list)) = parsed.attribute_list else {
            panic!("no list")
        };
        assert_eq!(extension_records(&list, 50), [61, 62]);
    }

    #[test]
    fn decodes_data_runs() {
        // 0x10 clusters at 0x100, then 0x20 at 0x100 - 0x80 = 0x80, a sparse run, then 1 at +0x10.
        let runs = parse_runs(&[
            0x21, 0x10, 0x00, 0x01, 0x11, 0x20, 0x80, 0x01, 0x05, 0x11, 0x01, 0x10, 0x00,
        ])
        .unwrap();
        assert_eq!(
            runs,
            [
                Run {
                    lcn: Some(0x100),
                    clusters: 0x10
                },
                Run {
                    lcn: Some(0x80),
                    clusters: 0x20
                },
                Run { lcn: None, clusters: 5 },
                Run {
                    lcn: Some(0x90),
                    clusters: 1
                }
            ]
        );
        assert!(parse_runs(&[0x21, 0x10]).is_err());
        assert!(parse_runs(&[0x11, 0x01, 0xF0, 0x00]).is_err());
        let mut record = RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
            .data_runs("", 0, 0x4000, &[0x21, 0x10, 0x00, 0x01, 0x00])
            .build();
        apply_fixups(&mut record, true);
        assert_eq!(
            data_extents(&record),
            [(
                0,
                Some(0x4000),
                vec![Run {
                    lcn: Some(0x100),
                    clusters: 0x10
                }]
            )]
        );
    }

    #[test]
    fn run_offsets_that_add_up_past_an_i64_are_refused() {
        // An input the `ntfs_parts` fuzz target found.
        assert!(parse_runs(include_bytes!("../tests/data/fuzz/runs-offset-overflow.bin")).is_err());
        // The same by hand: two runs, each 2^63 - 1 clusters further on.
        let far = [0x81, 1, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F];
        assert_eq!(parse_runs(&[&far[..], &[0]].concat()).map(|runs| runs.len()), Ok(1));
        assert!(parse_runs(&[&far[..], &far[..], &[0]].concat()).is_err());
    }

    #[test]
    fn a_comment_that_is_not_utf8_keeps_to_its_cap() {
        // Every byte becomes a three-byte U+FFFD: the 4 KB are of what is kept.
        let comment = comment_text(&[0xFF; COMMENT_KEPT]).unwrap();
        assert!(comment.len() <= COMMENT_KEPT && comment.len() > COMMENT_KEPT - 3);
        assert!(comment.chars().all(|c| c == char::REPLACEMENT_CHARACTER));
    }

    /// Speed of parsing many records the way a drive scan does: each has a long name and its DOS alias.
    /// Run with `cargo test -p glint-index --release --lib record::tests::parsing_many_records -- --ignored`
    /// `--nocapture`.
    #[test]
    #[ignore = "a speed measurement, not a check"]
    fn parsing_many_records_costs_little() {
        const RECORDS: usize = 300_000;
        let template: Vec<Vec<u8>> = (0..64u64)
            .map(|i| {
                RecordBuilder::new(1024, 1, RECORD_IN_USE, 0)
                    .std_info(133_000_000_000_000_000, 0x20)
                    .file_name(
                        0x5 | (5 << 48),
                        NAMESPACE_WIN32,
                        &format!("A fairly long file name number {i}.txt"),
                    )
                    .file_name(0x5 | (5 << 48), NAMESPACE_DOS, &format!("AFAIRL~{i}.TXT"))
                    .data(b"hello")
                    .build()
            })
            .collect();
        let mut best = std::time::Duration::MAX;
        for _ in 0..5 {
            let start = std::time::Instant::now();
            let mut names = 0;
            for i in 0..RECORDS {
                let mut record = template[i % template.len()].clone();
                names += parse(&mut record, true).unwrap().names.len();
            }
            assert_eq!(names, RECORDS);
            best = best.min(start.elapsed());
        }
        println!(
            "parse of {RECORDS} records (one kept name, one DOS alias each): {best:?}, {:.0} ns each",
            crate::num::nearest_f64(best.as_nanos()) / crate::num::nearest_f64(RECORDS)
        );
    }
}
