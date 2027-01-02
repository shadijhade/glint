//! The boxes of ISO's formats, of which HEIC, AVIF and the raw files CR3 are made: each has a name, and others can be in it.

use super::bytes::{find_byte, number_at, part};
use super::source::{Source, goes_on};
use super::texts::text_of;
use glint_plugin::fault::Done;

/// The four letters that say what something is.
pub type Name = [u8; 4];

/// One of them.
pub struct IsoBox {
    /// What it is.
    pub name: Name,
    /// Where it begins.
    pub at: u64,
    /// How many bytes it has with its length and its name.
    pub length: u64,
    /// What is in it.
    pub body: Source,
}

/// Gives `each` of the boxes in `source`, until that says that it has enough.
fn each_box(source: &Source, mut each: impl FnMut(IsoBox) -> bool) -> Done {
    let mut at = 0;
    while at < source.size {
        goes_on()?;
        let head = source.read(at, 16)?;
        let mut name = [0; 4];
        for (own, byte) in name.iter_mut().zip(part(&head, 4, 8)) {
            *own = *byte;
        }
        // A length of 1 says that a longer number follows, and 0 that it is all that is left.
        let (start, length) = match number_at(&head, 0, 4, false) {
            1 => (16, number_at(&head, 8, 8, false)),
            0 => (8, source.size - at),
            short => (8, short),
        };
        if length < start || at.saturating_add(length) > source.size {
            break;
        }
        let body = source.part(at + start, length - start);
        if !each(IsoBox { name, at, length, body }) {
            break;
        }
        at += length;
    }
    Ok(())
}

/// The most boxes that are looked at beside one another. A photo has about ten.
const MOST: usize = 100_000;

/// The boxes in `source`.
pub fn boxes_in(source: &Source) -> Done<Vec<IsoBox>> {
    let mut boxes = Vec::new();
    each_box(source, |own| {
        boxes.push(own);
        boxes.len() < MOST
    })?;
    Ok(boxes)
}

/// The first box with a name.
pub fn box_in(source: &Source, name: &Name) -> Done<Option<IsoBox>> {
    let mut found = None;
    each_box(source, |own| {
        let is_it = own.name == *name;
        if is_it {
            found = Some(own);
        }
        !is_it
    })?;
    Ok(found)
}

/// Reads what is in a box, one thing after another. Behind its end, all numbers are 0.
pub struct Cursor {
    bytes: Vec<u8>,
    at: usize,
}

impl Cursor {
    /// From the beginning of what is in `source`.
    pub fn of(source: &Source) -> Done<Self> {
        Ok(Self {
            bytes: source.all()?,
            at: 0,
        })
    }

    /// Whether nothing more comes.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, length: usize) -> &[u8] {
        let from = self.at;
        self.at += length;
        part(&self.bytes, from, self.at)
    }

    /// A number of so many bytes.
    pub fn number(&mut self, length: usize) -> u64 {
        number_at(self.take(length), 0, length, false)
    }

    /// The four letters that stand for something. There are fewer at the end.
    pub fn name(&mut self) -> &[u8] {
        self.take(4)
    }

    /// A text that ends with 0.
    pub fn text(&mut self) -> String {
        let end = find_byte(&self.bytes, 0, self.at).unwrap_or(self.at);
        text_of(self.take(end - self.at + 1))
    }
}
