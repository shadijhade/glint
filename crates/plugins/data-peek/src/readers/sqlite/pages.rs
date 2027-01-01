//! The pages that a `SQLite` database is made of, and what the beginning of the file says of them.

use crate::data::blocks::{Part, Reading};
use crate::data::broken::{broken, too_large};
use crate::data::bytes::{LARGEST, utf8_from};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// How many bytes are read at once, and how many that nobody needs may lie between two pages for that.
const PORTION: u64 = 1 << 21;
const GAP: u64 = 1 << 15;

/// Up to so many bytes come out of the blocks that are kept of the file.
const FEW: u64 = 1 << 16;

/// What the beginning of a file says of its pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Database {
    /// How many bytes a page has.
    size: u64,
    /// How many of them have something in them. What is behind them is for extensions, such as encryption.
    pub usable: usize,
    /// How many pages there are, and how many are read at once.
    pub count: u64,
    /// See `count`.
    pub portion: usize,
    /// Whether new changes go into another file first, which lies beside this one.
    pub has_log: bool,
    encoding: Encoding,
}

/// How texts are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    /// In two bytes for each letter, of which the lower one comes first.
    Low,
    /// The same with the higher one first.
    High,
}

impl Database {
    /// Reads the beginning of a file.
    pub fn open(file: &Reading) -> Done<Self> {
        let head = file.part(0, 100)?;
        let byte = |at: usize| head.get(at).copied().unwrap_or(0);
        // Two bytes can't say 65536, so 1 stands for it.
        let size = match u16::from_be_bytes([byte(16), byte(17)]) {
            1 => 1 << 16,
            size => u32::from(size),
        };
        let usable = size.saturating_sub(u32::from(byte(20)));
        if size < 512 || !size.is_power_of_two() || usable < 480 {
            return Err(broken());
        }
        let encoding = match u32::from_be_bytes([56, 57, 58, 59].map(byte)) {
            0 | 1 => Encoding::Utf8,
            2 => Encoding::Low,
            3 => Encoding::High,
            _ => return Err(broken()),
        };
        let size = u64::from(size);
        Ok(Self {
            size,
            usable: usize_from_u64(u64::from(usable)),
            count: file.size() / size,
            portion: usize_from_u64(PORTION / size),
            has_log: byte(18) == 2,
            encoding,
        })
    }

    /// The text that stands in these bytes.
    pub fn text_of(&self, bytes: &[u8]) -> Done<Arc<str>> {
        let unit = match self.encoding {
            Encoding::Utf8 => return utf8_from(bytes),
            Encoding::Low => u16::from_le_bytes,
            Encoding::High => u16::from_be_bytes,
        };
        if bytes.len() > LARGEST {
            return Err(too_large());
        }
        let (units, rest) = bytes.as_chunks::<2>();
        let letters = char::decode_utf16(units.iter().copied().map(unit))
            .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER));
        // Half a letter is none.
        let text: String = letters
            .chain(rest.iter().map(|_| char::REPLACEMENT_CHARACTER))
            .collect();
        Ok(text.into())
    }

    /// Reads pages by their numbers. The first one is 1.
    pub fn read(&self, file: &Reading, numbers: &[u64]) -> Done<Vec<Part>> {
        // In a broken file, what should be the number of a page can be anything.
        if !numbers.iter().all(|number| (1..=self.count).contains(number)) {
            return Err(broken());
        }
        let mut places: Vec<usize> = (0..numbers.len()).collect();
        places.sort_by_key(|place| numbers.get(*place));
        let mut pages = vec![Part::default(); numbers.len()];
        let mut rest = &places[..];
        while let Some(first) = rest.first().and_then(|place| numbers.get(*place)) {
            // Pages that lie so near to one another that they are read at once.
            let (mut last, mut length) = (*first, 0);
            for number in rest.iter().filter_map(|place| numbers.get(*place)) {
                if (number - last) * self.size >= GAP || (number - first) * self.size >= PORTION {
                    break;
                }
                last = *number;
                length += 1;
            }
            let (run, others) = rest.split_at(length.max(1));
            rest = others;
            let (at, whole) = ((first - 1) * self.size, (last - first + 1) * self.size);
            // Of a few pages, those beside them mostly come next, such as the rest of another long row.
            let bytes = if whole <= FEW {
                file.part(at, whole)?
            } else {
                file.home.bytes(&file.item, at, Some(whole))?.into()
            };
            for place in run {
                let from = usize_from_u64((numbers.get(*place).unwrap_or(first) - first) * self.size);
                if let Some(page) = pages.get_mut(*place) {
                    *page = bytes.cut(from, from + usize_from_u64(self.size))?;
                }
            }
        }
        Ok(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_can_have_two_bytes_for_each_letter() {
        let database = |encoding| Database {
            size: 4096,
            usable: 4096,
            count: 1,
            portion: 1,
            has_log: false,
            encoding,
        };
        let low: Vec<u8> = "\u{feff}é😀".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let high: Vec<u8> = "\u{feff}é😀".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(database(Encoding::Low).text_of(&low).as_deref(), Ok("\u{feff}é😀"));
        assert_eq!(database(Encoding::High).text_of(&high).as_deref(), Ok("\u{feff}é😀"));
        assert_eq!(
            database(Encoding::High).text_of(&high[..5]).as_deref(),
            Ok("\u{feff}é\u{fffd}")
        );
        assert_eq!(database(Encoding::Utf8).text_of("é".as_bytes()).as_deref(), Ok("é"));
    }
}
