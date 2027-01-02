//! What is to be changed in a file, and the file with these changes.

use super::bytes::{part, rest};
use glint_num::usize_from_u64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::borrow::Cow;
use std::cmp::Reverse;

/// A piece of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Where it begins.
    pub at: u64,
    /// How many bytes it has.
    pub length: u64,
}

/// What comes in the place of a piece of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    /// These bytes, as many as they are.
    Bytes(Vec<u8>),
    /// This byte again and again, as often as the piece has one. A file can be made to have any number of large pieces that are
    /// to be blank.
    Fill(u8),
}

/// Something else in place of a piece of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    /// Where that piece begins.
    pub at: u64,
    /// How many bytes it has.
    pub length: u64,
    /// What is there then.
    pub data: Data,
}

impl Edit {
    /// These bytes in place of a piece.
    #[must_use]
    pub const fn new(at: u64, length: u64, data: Vec<u8>) -> Self {
        Self {
            at,
            length,
            data: Data::Bytes(data),
        }
    }

    /// Where the piece ends.
    #[must_use]
    pub const fn end(&self) -> u64 {
        self.at.saturating_add(self.length)
    }

    /// How many bytes are there then.
    #[must_use]
    pub fn size(&self) -> u64 {
        match &self.data {
            Data::Bytes(bytes) => bytes.len() as u64,
            Data::Fill(_) => self.length,
        }
    }

    /// At most `length` bytes of what is there then, from `at` on.
    #[must_use]
    pub fn bytes(&self, at: u64, length: u64) -> Cow<'_, [u8]> {
        let length = length.min(self.size().saturating_sub(at));
        match &self.data {
            Data::Bytes(bytes) => Cow::Borrowed(part(bytes, usize_from_u64(at), usize_from_u64(at + length))),
            Data::Fill(byte) => Cow::Owned(vec![*byte; usize_from_u64(length)]),
        }
    }

    /// Goes on with what `next` has behind the end of this one, where it ends or before that.
    fn goes_on_with(&mut self, next: &Self) {
        let (end, both) = (self.end(), next.end());
        if let (Data::Fill(own), Data::Fill(other)) = (&self.data, &next.data)
            && own == other
        {
            self.length = both - self.at;
            return;
        }
        let mut bytes = self.bytes(0, u64::MAX).into_owned();
        bytes.extend_from_slice(&next.bytes(end - next.at, u64::MAX));
        *self = Self::new(self.at, both - self.at, bytes);
    }
}

/// What is said of a file whose parts aren't where they should be. A change could hit the picture in it.
#[must_use]
pub fn damaged() -> Fault {
    Fault::said(say!("It is damaged. Save it anew with another program first"))
}

/// Takes a piece out.
#[must_use]
pub const fn cut(at: u64, length: u64) -> Edit {
    Edit::new(at, length, Vec::new())
}

/// A byte again and again in place of a piece. Everything behind it stays where it is.
#[must_use]
pub const fn filled(at: u64, length: u64, byte: u8) -> Edit {
    Edit {
        at,
        length,
        data: Data::Fill(byte),
    }
}

/// Zeros in place of a piece.
#[must_use]
pub const fn blank(at: u64, length: u64) -> Edit {
    filled(at, length, 0)
}

/// The `edits` one after another, with those as one that touch each other. Where one begins within another, that already says
/// what is to be there, and only the rest of it counts.
#[must_use]
pub fn in_order(mut edits: Vec<Edit>) -> Vec<Edit> {
    // Where something new comes in before a piece, that is first. Of two pieces, the longer one is.
    edits.sort_by_key(|edit| (edit.at, edit.length != 0, Reverse(edit.length)));
    let mut all: Vec<Edit> = Vec::new();
    for edit in edits {
        match all.last_mut() {
            Some(last) if edit.at == last.end() || (edit.at < last.end() && edit.end() > last.end()) => {
                last.goes_on_with(&edit);
            }
            Some(last) if edit.at < last.end() => {}
            _ => all.push(edit),
        }
    }
    all
}

/// The pieces that a picture needs. A large picture has very many of them.
pub struct Needed {
    /// Where each begins, in their order.
    begins: Vec<u64>,
    /// How far those up to each go. One can be within another.
    ends: Vec<u64>,
}

impl Needed {
    /// Those of a picture.
    #[must_use]
    pub fn of(mut needed: Vec<Span>) -> Self {
        needed.sort_by_key(|span| span.at);
        let mut furthest = 0;
        let ends = needed.iter().map(|span| {
            furthest = span.at.saturating_add(span.length).max(furthest);
            furthest
        });
        Self {
            ends: ends.collect(),
            begins: needed.iter().map(|span| span.at).collect(),
        }
    }

    /// Whether an edit hits one of them.
    #[must_use]
    pub fn is_hit(&self, edit: &Edit) -> bool {
        // How many of them begin before the end of the edit.
        let count = self.begins.partition_point(|at| *at < edit.end());
        count.checked_sub(1).is_some_and(|last| self.ends[last] > edit.at)
    }

    /// The `edits`, if none of them hits what the picture needs. In a damaged file, two things can stand in one place.
    pub fn beside(&self, edits: Vec<Edit>) -> Done<Vec<Edit>> {
        if edits.iter().any(|edit| self.is_hit(edit)) {
            return Err(damaged());
        }
        Ok(edits)
    }
}

/// What `bytes` are with the `edits` in them, which are as long as what they take the place of. The bytes begin at `start` in the
/// file.
pub fn put_in(bytes: &mut [u8], start: u64, edits: Vec<Edit>) {
    for edit in in_order(edits) {
        let at = usize_from_u64(edit.at.saturating_sub(start));
        let data = edit.bytes(0, u64::MAX);
        let length = data.len().min(rest(bytes, at).len());
        if let Some(own) = bytes.get_mut(at..at + length) {
            own.copy_from_slice(part(&data, 0, length));
        }
    }
}
