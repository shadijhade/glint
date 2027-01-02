//! The shape that EXIF, TIFF and most raw files share: directories of entries, each with a number that says what it is. It is
//! kept where every value stands, so that one can be changed while all else stays in its place.

use super::bytes::{number_at, part};
use super::source::{Source, goes_on};
use glint_num::{nearest_f64, usize_from_u64};
use glint_plugin::fault::Done;
use std::collections::{BTreeMap, HashSet};

/// Directories that belong together. A place that stands in one of them counts from where `source` begins.
#[derive(Clone)]
pub struct Block {
    /// What they are in.
    pub source: Source,
    /// Whether the greatest byte of a number comes last.
    pub is_little: bool,
    /// Where the first directory is.
    pub first: u64,
}

/// One of them.
#[derive(Clone)]
pub struct Directory {
    /// Those that it belongs to.
    pub block: Block,
    /// Where it begins.
    pub at: u64,
    /// How many bytes it has up to the end of its last entry. Behind that stands where the next one is, but some programs leave
    /// that out where none follows, and values begin there.
    pub length: u64,
    /// What it has, by the numbers that say what each is.
    pub entries: BTreeMap<u16, Entry>,
    /// Where the next one is. It is 0 for the last.
    pub next: u64,
}

/// Something that a directory says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// What it is made of: letters, numbers of two bytes, and so on.
    pub kind: u16,
    /// Where its value is.
    pub at: u64,
    /// How many bytes that has.
    pub length: u64,
}

/// How many bytes stand before the directories: the byte order, one of these signs, and where the first of them is.
pub const HEAD: u64 = 8;

/// What stands behind the byte order: in a TIFF, in two kinds of raw files by Olympus, and in those by Panasonic.
const SIGNS: [u64; 4] = [42, 0x4f52, 0x5352, 0x55];

/// The entries that say where something else begins: pixels, and other directories.
const LEADING: [u16; 7] = [0x0111, 0x0144, 0x014a, 0x0201, 0x8769, 0x8825, 0xa005];

/// The longest text that is read.
pub const LONGEST: u64 = 64 << 10;

/// How many numbers of an entry are read when nobody says how many.
const USUAL: u64 = 16;

/// How many bytes one value of this kind has. It is 0 for a kind that there isn't.
const fn size_of(kind: u16) -> u64 {
    match kind {
        // The last one is UTF-8, since the third edition of EXIF.
        1 | 2 | 6 | 7 | 129 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => 0,
    }
}

/// The number that `bytes` are, which are as many as one value of this `kind` has. Letters are none.
fn read(kind: u16, bytes: &[u8], is_little: bool) -> Option<f64> {
    /// The bytes with the greatest first.
    fn ordered<const COUNT: usize>(bytes: &[u8], at: usize, is_little: bool) -> Option<[u8; COUNT]> {
        let mut own: [u8; COUNT] = bytes.get(at..at + COUNT)?.try_into().ok()?;
        if is_little {
            own.reverse();
        }
        Some(own)
    }
    let whole = |at| ordered(bytes, at, is_little).map(u32::from_be_bytes).map(f64::from);
    let signed = |at| ordered(bytes, at, is_little).map(i32::from_be_bytes).map(f64::from);
    match kind {
        1 => bytes.first().copied().map(f64::from),
        3 => ordered(bytes, 0, is_little).map(u16::from_be_bytes).map(f64::from),
        4 | 13 => whole(0),
        5 => Some(whole(0)? / whole(4)?),
        6 => ordered(bytes, 0, is_little).map(i8::from_be_bytes).map(f64::from),
        8 => ordered(bytes, 0, is_little).map(i16::from_be_bytes).map(f64::from),
        9 => signed(0),
        10 => Some(signed(0)? / signed(4)?),
        11 => ordered(bytes, 0, is_little).map(f32::from_be_bytes).map(f64::from),
        12 => ordered(bytes, 0, is_little).map(f64::from_be_bytes),
        _ => None,
    }
}

/// Finds out whether directories begin here.
pub fn block_in(source: &Source) -> Done<Option<Block>> {
    let head = source.read(0, HEAD)?;
    let is_little = match part(&head, 0, 2) {
        b"II" => true,
        b"MM" => false,
        _ => return Ok(None),
    };
    let number = |at, length| number_at(&head, at, length, is_little);
    Ok(SIGNS.contains(&number(2, 2)).then(|| Block {
        source: source.clone(),
        is_little,
        first: number(4, 4),
    }))
}

/// Where the things begin that the entries of a directory lead to, counted from the first entry.
#[derive(Default)]
struct Others(Vec<f64>);

impl Others {
    /// Whether one of them begins in this piece.
    fn is_in(&self, from: usize, length: usize) -> bool {
        let (from, to) = (nearest_f64(from), nearest_f64(from + length));
        self.0.iter().any(|other| (from..to).contains(other))
    }
}

/// The directory at a place of its block. What is broken in it is as if it weren't there.
pub fn directory_at(block: &Block, at: u64) -> Done<Option<Directory>> {
    let Block { source, is_little, .. } = block;
    if at == 0 {
        return Ok(None);
    }
    goes_on()?;
    let start = at.saturating_add(2);
    let mut end = usize_from_u64(number_at(&source.read(at, 2)?, 0, 2, *is_little)) * 12;
    let table = source.read(start, end as u64 + 4)?;
    let number = |from, length| number_at(&table, from, length, *is_little);
    // Where the first entry begins, as a number that others are counted from.
    let begins = nearest_f64(start);
    let (mut entries, mut others) = (BTreeMap::new(), Others::default());
    // Whether all so far are entries. In a broken file, this can be the middle of a picture.
    let mut is_right = true;
    let mut from = 0;
    while from < end.min(table.len()) {
        let tag = u16::try_from(number(from, 2)).unwrap_or(0);
        let kind = u16::try_from(number(from + 2, 2)).unwrap_or(0);
        let size = if from + 12 <= table.len() { size_of(kind) } else { 0 };
        // One that says that it has more entries than it does ends before what it leads to.
        if size == 0 && is_right && others.is_in(from, 12) {
            end = from;
        }
        is_right = is_right && size > 0;
        let length = number(from + 4, 4) * size;
        // Up to four bytes stand in the entry itself, and for more of them it says where they are.
        let value_at = if length <= 4 {
            start + from as u64 + 8
        } else {
            number(from + 8, 4)
        };
        let is_there = length > 0 && value_at + length <= source.size;
        if is_there {
            let at = value_at;
            entries.entry(tag).or_insert(Entry { kind, at, length });
        }
        if is_there && length > 4 {
            others.0.push(nearest_f64(value_at) - begins);
        } else if LEADING.contains(&tag) {
            let own = part(&table, from + 8, (from + 8).saturating_add(usize_from_u64(length)));
            others.0.push(number_of(own, *is_little) - begins);
        }
        from += 12;
    }
    let length = 2 + end.min(table.len());
    let has_next = end + 4 <= table.len() && !others.is_in(end, 4);
    let next = if has_next { number(end, 4) } else { 0 };
    Ok((!entries.is_empty()).then(|| Directory {
        block: block.clone(),
        at,
        length: length as u64,
        entries,
        next,
    }))
}

/// The number that any count of bytes is.
fn number_of(bytes: &[u8], is_little: bool) -> f64 {
    let add = |number: f64, byte: &u8| number.mul_add(256.0, f64::from(*byte));
    if is_little {
        bytes.iter().rev().fold(0.0, add)
    } else {
        bytes.iter().fold(0.0, add)
    }
}

/// A directory and those that follow it. A broken file can lead in a ring, so each comes once.
pub fn directories_from(block: &Block, at: u64) -> Done<Vec<Directory>> {
    let (mut found, mut seen, mut next) = (Vec::new(), HashSet::new(), at);
    while next != 0 && seen.insert(next) {
        let directory = directory_at(block, next)?;
        next = directory.as_ref().map_or(0, |directory| directory.next);
        found.extend(directory);
    }
    Ok(found)
}

/// The first numbers that a directory has for `tag`, at `most` so many. There are none when it doesn't say it in numbers.
pub fn first_numbers_in(directory: Option<&Directory>, tag: u16, most: u64) -> Done<Vec<f64>> {
    let Some((directory, entry)) = entry_of(directory, tag) else {
        return Ok(Vec::new());
    };
    let size = size_of(entry.kind);
    let Block { source, is_little, .. } = &directory.block;
    if size == 0 || read(entry.kind, &[0; 8], false).is_none() {
        return Ok(Vec::new());
    }
    let bytes = source.read(entry.at, entry.length.min(most.saturating_mul(size)))?;
    let numbers = bytes.chunks_exact(usize_from_u64(size));
    Ok(numbers.filter_map(|own| read(entry.kind, own, *is_little)).collect())
}

/// The same for a few of them, as many as any entry has that isn't a list.
pub fn numbers_in(directory: Option<&Directory>, tag: u16) -> Done<Vec<f64>> {
    first_numbers_in(directory, tag, USUAL)
}

/// The number that a directory has for `tag`. A camera that doesn't know one writes 0 / 0, which is none.
pub fn number_in(directory: Option<&Directory>, tag: u16) -> Done<Option<f64>> {
    let numbers = first_numbers_in(directory, tag, 1)?;
    Ok(numbers.first().copied().filter(|number| number.is_finite()))
}

/// The bytes that a directory has for `tag`, at `most` so many.
pub fn bytes_in(directory: Option<&Directory>, tag: u16, most: u64) -> Done<Vec<u8>> {
    match entry_of(directory, tag) {
        Some((directory, entry)) => directory.block.source.read(entry.at, entry.length.min(most)),
        None => Ok(Vec::new()),
    }
}

fn entry_of(directory: Option<&Directory>, tag: u16) -> Option<(&Directory, &Entry)> {
    directory.and_then(|directory| Some((directory, directory.entries.get(&tag)?)))
}
