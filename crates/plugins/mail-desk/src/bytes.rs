//! Bytes, and what is done with them everywhere here.

pub mod charsets;
pub mod encodings;
pub mod names;
pub mod source;

use std::fmt;
use std::ops::Deref;
use std::rc::Rc;

/// A part of bytes that several hold at once. To have one more costs nothing, however long it is.
#[derive(Clone)]
pub struct Shared {
    all: Rc<Vec<u8>>,
    from: usize,
    to: usize,
}

impl Shared {
    /// What stands between two places in it, as far as that is there.
    #[must_use]
    pub fn part(&self, from: usize, to: usize) -> Self {
        let length = self.to - self.from;
        let (from, to) = (from.min(length), to.min(length));
        Self {
            all: Rc::clone(&self.all),
            from: self.from + from,
            to: self.from + to.max(from),
        }
    }

    /// What stands from this place on.
    #[must_use]
    pub fn rest(&self, from: usize) -> Self {
        self.part(from, usize::MAX)
    }
}

impl From<Vec<u8>> for Shared {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            from: 0,
            to: bytes.len(),
            all: Rc::new(bytes),
        }
    }
}

impl Deref for Shared {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        part(&self.all, self.from, self.to)
    }
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.len())
    }
}

/// Where the line ends that is at `at`, before its line break.
#[must_use]
pub fn end_of_line(bytes: &[u8], at: usize) -> usize {
    match find(bytes, b'\n', at) {
        None => bytes.len(),
        Some(end) if end > at && bytes.get(end - 1) == Some(&b'\r') => end - 1,
        Some(end) => end,
    }
}

/// Where the next line begins, or the end of the bytes.
#[must_use]
pub fn next_line(bytes: &[u8], at: usize) -> usize {
    find(bytes, b'\n', at).map_or(bytes.len(), |end| end + 1)
}

/// Where a byte stands for the first time from `at` on.
#[must_use]
pub fn find(bytes: &[u8], byte: u8, at: usize) -> Option<usize> {
    memchr::memchr(byte, bytes.get(at..)?).map(|found| at + found)
}

/// Whether `part` stands in the `bytes` at that place.
#[must_use]
pub fn stands_at(bytes: &[u8], part: &[u8], at: usize) -> bool {
    bytes.get(at..).is_some_and(|rest| rest.starts_with(part))
}

/// What stands between two places in the bytes, as far as that is there.
#[must_use]
pub fn part(bytes: &[u8], from: usize, to: usize) -> &[u8] {
    bytes.get(from..to.min(bytes.len())).unwrap_or_default()
}

/// The bytes as a text that has a character for each of them, whatever they mean.
#[must_use]
pub fn characters(bytes: &[u8]) -> String {
    bytes.iter().copied().map(char::from).collect()
}

/// The number that so many bytes at this place are, the smallest part of it first. Nothing if they aren't all there.
#[must_use]
pub fn short_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..)?.first_chunk().copied().map(u16::from_le_bytes)
}

/// The same with four bytes.
#[must_use]
pub fn long_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..)?.first_chunk().copied().map(u32::from_le_bytes)
}

/// The same with eight.
#[must_use]
pub fn longer_at(bytes: &[u8], at: usize) -> Option<u64> {
    bytes.get(at..)?.first_chunk().copied().map(u64::from_le_bytes)
}
