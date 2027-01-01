//! Numbers in the bytes of a font, which has them with their largest byte first. Nothing here counts on a font being whole:
//! where there are no bytes, there is no number.

use std::ops::{Deref, Range};
use std::sync::Arc;

/// Some of the bytes of a file, which are shared and not copied.
#[derive(Debug, Clone)]
pub(super) struct Part {
    all: Arc<Vec<u8>>,
    range: Range<usize>,
}

impl Part {
    /// The part of `all` in this `range`, or an empty one where that goes beyond them.
    #[must_use]
    pub(super) fn of(all: &Arc<Vec<u8>>, range: Range<usize>) -> Self {
        let range = if all.get(range.clone()).is_some() { range } else { 0..0 };
        Self {
            all: Arc::clone(all),
            range,
        }
    }
}

impl From<Vec<u8>> for Part {
    fn from(bytes: Vec<u8>) -> Self {
        let range = 0..bytes.len();
        Self {
            all: Arc::new(bytes),
            range,
        }
    }
}

impl Deref for Part {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.all.get(self.range.clone()).unwrap_or_default()
    }
}

/// The byte `at` this place.
#[must_use]
pub(super) fn byte(bytes: &[u8], at: usize) -> Option<u8> {
    bytes.get(at).copied()
}

fn some<const COUNT: usize>(bytes: &[u8], at: usize) -> Option<[u8; COUNT]> {
    bytes.get(at..)?.first_chunk().copied()
}

/// The number of two bytes `at` this place.
#[must_use]
pub(super) fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    some(bytes, at).map(u16::from_be_bytes)
}

/// The same with a sign.
#[must_use]
pub(super) fn i16_at(bytes: &[u8], at: usize) -> Option<i16> {
    some(bytes, at).map(i16::from_be_bytes)
}

/// The number of four bytes `at` this place.
#[must_use]
pub(super) fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    some(bytes, at).map(u32::from_be_bytes)
}

/// The same with a sign.
#[must_use]
pub(super) fn i32_at(bytes: &[u8], at: usize) -> Option<i32> {
    some(bytes, at).map(i32::from_be_bytes)
}

/// The number of four bytes `at` this place, as something is counted or found by.
#[must_use]
pub(super) fn size_at(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32_at(bytes, at)?).ok()
}

/// The number of four bytes `at` this place whose last two are parts of one: 1.5.
#[must_use]
pub(super) fn fixed_at(bytes: &[u8], at: usize) -> Option<f64> {
    i32_at(bytes, at).map(|number| f64::from(number) / 65_536.0)
}

/// What a table, an axis or a feature of a font is called: four signs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Tag(pub [u8; 4]);

impl Tag {
    /// The one `at` this place.
    #[must_use]
    pub(super) fn at(bytes: &[u8], at: usize) -> Option<Self> {
        some(bytes, at).map(Self)
    }

    /// As a text.
    #[must_use]
    pub(super) fn text(self) -> String {
        self.0.iter().copied().map(char::from).collect()
    }
}
