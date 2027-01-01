//! Reads a ZIP without holding more of it than what is asked for. A 3MF is one.

use super::kinds::{u16_at, u32_at};
use super::text::decoded;
use super::{Source, broken};
use crate::memory::too_large;
use crate::pause::Pause;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::PIECE;
use glint_plugin::say;
use glint_plugin::unpack::{Unpacks, Wrapped, unpack};
use std::cell::Cell;
use std::collections::HashMap;

/// A file in a ZIP.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Its path in there.
    pub name: String,
    /// How many bytes it has in the ZIP.
    packed: u64,
    is_packed: bool,
    /// Where its own head begins.
    pub at: u64,
}

/// A ZIP that is read, with the files in it by what [`key_of`] makes of their paths.
pub struct Zip<'a> {
    source: Source<'a>,
    entries: HashMap<String, Entry>,
    /// How many bytes may still come of all that is in it.
    left: Cell<u64>,
}

const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const WAY_TO_END_64: u32 = 0x0706_4b50;
const LISTED: u32 = 0x0201_4b50;

/// What stands in the place of a number that has no room there. Then it is behind the name, with 64 bits.
const NO_ROOM: u64 = 0xffff_ffff;

/// The end of a ZIP has 22 bytes, and up to 65,535 of a comment.
const LONGEST_END: u64 = 22 + 0xffff;

/// How many bytes are unpacked at once. What comes of them can be a thousand times as long.
const BITE: usize = 1 << 16;

/// The most bytes that are held of a small file, which can be packed so tightly too.
const MOST_AT_ONCE: usize = 100 << 20;

/// How many times as long as the ZIP all that is in it may be. A model gets ten times as long, and up to 145 times where the
/// same part is in it thousands of times.
const MOST_TIMES: u64 = 250;

/// What a file in the ZIP is found by. A path to it can begin with a /, and have %20 where the name has a blank.
#[must_use]
pub fn key_of(path: &str) -> String {
    let path = decoded(path);
    path.strip_prefix('/').unwrap_or(&path).to_lowercase()
}

impl<'a> Zip<'a> {
    /// The ZIP that the file is.
    pub fn open(source: &Source<'a>) -> Done<Self> {
        let none = || Fault::said(say!("It isn't a 3MF, or its end is missing"));
        let from = source.size().saturating_sub(LONGEST_END);
        let tail = source.bytes(from, LONGEST_END)?;
        let end = (0..(tail.len() + 1).saturating_sub(22))
            .rev()
            .find(|at| u32_at(&tail, *at) == Some(END))
            .ok_or_else(none)?;
        let number = |at: usize| u32_at(&tail, at).map(u64::from).ok_or_else(broken);
        let (mut size, mut at) = (number(end + 12)?, number(end + 16)?);
        let way = end
            .checked_sub(20)
            .filter(|way| u32_at(&tail, *way) == Some(WAY_TO_END_64));
        if let Some(way) = way {
            let end = source.bytes(long_at(&tail, way + 8).ok_or_else(broken)?, 56)?;
            if u32_at(&end, 0).ok_or_else(broken)? == END_64 {
                size = long_at(&end, 40).ok_or_else(broken)?;
                at = long_at(&end, 48).ok_or_else(broken)?;
            }
        }
        if at.checked_add(size).is_none_or(|end| end > source.size()) {
            return Err(none());
        }
        let list = source.bytes(at, size)?;
        let mut entries = HashMap::new();
        let mut place = 0;
        while place + 46 <= list.len() && u32_at(&list, place) == Some(LISTED) {
            let length = |offset: usize| u16_at(&list, place + offset).map(usize::from).ok_or_else(broken);
            let (name, more, comment) = (length(28)?, length(30)?, length(32)?);
            let entry = entry_at(&list, place, name, more)?;
            entries.insert(key_of(&entry.name), entry);
            place += 46 + name + more + comment;
        }
        Ok(Self {
            source: *source,
            entries,
            left: Cell::new((MOST_AT_ONCE as u64).max(source.size().saturating_mul(MOST_TIMES))),
        })
    }

    /// The file with this key, if there is one.
    #[must_use]
    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.entries.get(key)
    }

    /// Has `take` look at the bytes of an `entry`, unpacked, one part after another.
    pub fn each_part(&self, entry: &Entry, pause: Option<Pause<'_>>, mut take: impl FnMut(&[u8]) -> Done) -> Done {
        let Source { home, item, .. } = self.source;
        let mut parts = home.parts(item, self.begin_of(entry)?, entry.packed, PIECE as u64);
        let mut unpacks = Unpacks::default();
        let mut counted = |part: &[u8]| {
            self.count(part.len())?;
            take(part)
        };
        let mut done = 0;
        while let Some(part) = parts.next()? {
            for bite in part.chunks(BITE) {
                if !entry.is_packed {
                    counted(bite)?;
                } else if !unpacks.go_on(bite, &mut counted)? {
                    return Err(entry.is_broken());
                }
                done += bite.len() as u64;
                if let Some(pause) = pause {
                    pause(nearest_f64(done), nearest_f64(entry.packed))?;
                }
            }
        }
        if entry.is_packed && !unpacks.is_over() {
            return Err(entry.is_broken());
        }
        Ok(())
    }

    /// All bytes of an `entry`, for a small one such as a picture.
    pub fn unpacked(&self, entry: &Entry) -> Done<Vec<u8>> {
        let mut bytes = self.source.bytes(self.begin_of(entry)?, entry.packed)?;
        if entry.is_packed {
            bytes = unpack(&bytes, Wrapped::Raw, MOST_AT_ONCE).bytes;
        }
        self.count(bytes.len())?;
        Ok(bytes)
    }

    /// So many more bytes have come of the ZIP, which must not be too many.
    fn count(&self, bytes: usize) -> Done {
        let left = self.left.get().checked_sub(bytes as u64).ok_or_else(too_large)?;
        self.left.set(left);
        Ok(())
    }

    /// Where the bytes of an entry begin, behind its own head. Its name can be another one there.
    fn begin_of(&self, entry: &Entry) -> Done<u64> {
        let head = self.source.bytes(entry.at, 30)?;
        let length = |at: usize| u16_at(&head, at).map(u64::from).ok_or_else(broken);
        let begin = entry.at.saturating_add(30 + length(26)? + length(28)?);
        // A broken file can say any size, and one would read on behind its end without this.
        if begin.saturating_add(entry.packed) > self.source.size() {
            return Err(entry.is_broken());
        }
        Ok(begin)
    }
}

impl Entry {
    fn is_broken(&self) -> Fault {
        Fault::said(say!("“{name}” in it is broken", name = &self.name))
    }
}

/// The entry at a `place` of the list, whose name and further numbers are so long.
fn entry_at(list: &[u8], place: usize, name_length: usize, more_length: usize) -> Done<Entry> {
    let flags = u16_at(list, place + 8).ok_or_else(broken)?;
    let method = u16_at(list, place + 10).ok_or_else(broken)?;
    if flags & 1 != 0 || !matches!(method, 0 | 8) {
        return Err(Fault::said(say!("It is packed in a way that can't be read here")));
    }
    let behind = place + 46 + name_length;
    let name = list.get(place + 46..behind).ok_or_else(broken)?;
    // How large it is by itself, how large in the ZIP, and where it begins.
    let mut numbers = [0; 3];
    for (number, offset) in numbers.iter_mut().zip([24, 20, 42]) {
        *number = u32_at(list, place + offset).map(u64::from).ok_or_else(broken)?;
    }
    let mut more = behind;
    while more + 4 <= behind + more_length {
        let (kind, length) = (u16_at(list, more), u16_at(list, more + 2).ok_or_else(broken)?);
        if kind == Some(1) {
            let mut next = more + 4;
            for number in numbers.iter_mut().filter(|number| **number == NO_ROOM) {
                *number = long_at(list, next).ok_or_else(broken)?;
                next += 8;
            }
        }
        more += 4 + usize::from(length);
    }
    let [_, packed, at] = numbers;
    Ok(Entry {
        name: String::from_utf8_lossy(name).into_owned(),
        packed,
        is_packed: method == 8,
        at,
    })
}

/// The whole number in the eight bytes at `at`, the lowest one first.
fn long_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}
