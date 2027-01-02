//! Reads files and bytes within bounds: a part of a file wherever it is, numbers in a row, and bits. What isn't there is 0, and
//! so a broken file never stops anything.

use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use std::collections::VecDeque;
use std::rc::Rc;

/// The signs that Windows' code page 1252 has for the bytes from 0x80 to 0x9f. All others are those of Latin 1.
const SIGNS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// A text without the zeros at its end and the blanks around it.
fn tidy(text: &str) -> String {
    trimmed(text.trim_end_matches('\0')).to_owned()
}

/// A text in UTF-8.
#[must_use]
pub fn utf8(bytes: &[u8]) -> String {
    tidy(&js::from_utf8(bytes))
}

/// A text in Latin 1, as Windows writes that.
#[must_use]
pub fn latin1(bytes: &[u8]) -> String {
    let sign = |byte: &u8| match byte {
        0x80..=0x9f => SIGNS[usize::from(byte - 0x80)],
        byte => char::from(*byte),
    };
    tidy(&bytes.iter().map(sign).collect::<String>())
}

/// A text in UTF-16. A mark at its beginning says which byte of each pair is the small one, and without it `is_little` does.
#[must_use]
pub fn utf16(bytes: &[u8], is_little: bool) -> String {
    let (bytes, is_little) = match bytes {
        [0xfe, 0xff, rest @ ..] => (rest, false),
        [0xff, 0xfe, rest @ ..] => (rest, true),
        bytes => (bytes, is_little),
    };
    let (pairs, rest) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|pair| {
        if is_little {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    });
    let signs = char::decode_utf16(units).map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER));
    // Half of a pair is none.
    let half = (!rest.is_empty()).then_some(char::REPLACEMENT_CHARACTER);
    tidy(&signs.chain(half).collect::<String>())
}

/// A text in ASCII up to a zero. Whatever else there is in it is a question mark.
#[must_use]
pub fn ascii(bytes: &[u8]) -> String {
    let text = bytes.iter().take_while(|byte| **byte != 0);
    text.map(|byte| {
        if (32..=126).contains(byte) {
            char::from(*byte)
        } else {
            '?'
        }
    })
    .collect()
}

/// Bytes as hexadecimal numbers in small letters.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// How many of these pages are kept.
const KEPT: usize = 32;

/// From how many pages on a part of a file is read by itself.
const MANY: usize = 5;

/// A file of which any part can be read, but only so much in all: a broken one, or one of many gigabytes, neither takes all
/// memory nor holds up the columns of a folder.
pub struct Source {
    item: Item,
    /// How many bytes it has.
    pub size: f64,
    /// How much of it can still be read.
    left: usize,
    /// How much is read at once.
    page: usize,
    pages: VecDeque<(usize, Rc<[u8]>)>,
}

impl Source {
    /// Of `item`, `page` bytes of it at once and `budget` at the most.
    #[must_use]
    pub fn new(item: &Item, budget: usize, page: usize) -> Self {
        Self {
            item: item.clone(),
            size: item.size,
            left: budget,
            page,
            pages: VecDeque::new(),
        }
    }

    /// Up to `length` bytes from `offset` on. There are none where the file has none, and once too much was read.
    pub async fn read(&mut self, offset: f64, length: f64) -> Done<Vec<u8>> {
        let is_within = offset.is_finite() && length.is_finite() && offset >= 0.0 && length > 0.0 && offset < self.size;
        if !is_within {
            return Ok(Vec::new());
        }
        let start = saturating_usize(offset);
        let want = saturating_usize(length).min(saturating_usize(self.size) - start);
        if want == 0 {
            return Ok(Vec::new());
        }
        let (first, last) = (start / self.page, (start + want - 1) / self.page);
        if last - first >= MANY {
            if want > self.left {
                return Ok(Vec::new());
            }
            self.left -= want;
            return self.item.bytes_from(start as u64, Some(want as u64)).await;
        }
        let mut pages = Vec::new();
        for page in first..=last {
            match self.page(page).await? {
                Some(page) => pages.push(page),
                None => return Ok(Vec::new()),
            }
        }
        let mut all = Vec::with_capacity(want);
        let mut from = start - first * self.page;
        for page in pages {
            let part = page.get(from..).unwrap_or_default();
            let part = part.get(..want - all.len()).unwrap_or(part);
            if part.is_empty() {
                break;
            }
            all.extend_from_slice(part);
            from = 0;
        }
        Ok(all)
    }

    async fn page(&mut self, number: usize) -> Done<Option<Rc<[u8]>>> {
        if let Some((_, page)) = self.pages.iter().find(|(own, _)| *own == number) {
            return Ok(Some(Rc::clone(page)));
        }
        let (offset, size) = (number * self.page, saturating_usize(self.size));
        if offset >= size {
            return Ok(None);
        }
        let length = self.page.min(size - offset);
        if length > self.left {
            return Ok(None);
        }
        self.left -= length;
        let page: Rc<[u8]> = self.item.bytes_from(offset as u64, Some(length as u64)).await?.into();
        if self.pages.len() >= KEPT {
            self.pages.pop_front();
        }
        self.pages.push_back((number, Rc::clone(&page)));
        Ok(Some(page))
    }
}

/// Reads bytes one after another.
#[derive(Debug, Clone)]
pub struct Slice<'a> {
    /// All of them.
    pub bytes: &'a [u8],
    /// Where the next one is.
    pub offset: usize,
}

impl<'a> Slice<'a> {
    /// Reads `bytes` from `offset` on.
    #[must_use]
    pub const fn new(bytes: &'a [u8], offset: usize) -> Self {
        Self { bytes, offset }
    }

    /// How many bytes there are in all.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.bytes.len()
    }

    /// Whether there are none at all.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// How many are left.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    /// Whether so many are left.
    #[must_use]
    pub const fn has(&self, count: usize) -> bool {
        count <= self.remaining()
    }

    /// Passes over so many.
    pub fn skip(&mut self, count: usize) {
        self.offset = self.bytes.len().min(self.offset.saturating_add(count));
    }

    /// Goes on at `place`.
    pub fn seek(&mut self, place: usize) {
        self.offset = self.bytes.len().min(place);
    }

    /// The next `N` bytes. They are zeros, and nothing is read, when there aren't so many.
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let found = self.bytes.get(self.offset..).and_then(<[u8]>::first_chunk::<N>);
        if found.is_some() {
            self.offset += N;
        }
        found.copied().unwrap_or([0; N])
    }

    /// The next byte.
    pub fn u8(&mut self) -> u8 {
        let [byte] = self.take();
        byte
    }

    /// The next number in two bytes, the large one first.
    pub fn u16be(&mut self) -> u16 {
        u16::from_be_bytes(self.take())
    }

    /// The same, the small one first.
    pub fn u16le(&mut self) -> u16 {
        u16::from_le_bytes(self.take())
    }

    /// The next number in three bytes, the large one first.
    pub fn u24be(&mut self) -> u32 {
        let [one, two, three] = self.take();
        u32::from_be_bytes([0, one, two, three])
    }

    /// The next number in four bytes, the large one first.
    pub fn u32be(&mut self) -> u32 {
        u32::from_be_bytes(self.take())
    }

    /// The same, the small one first.
    pub fn u32le(&mut self) -> u32 {
        u32::from_le_bytes(self.take())
    }

    /// The same as [`Self::u32be`], and it can be below zero.
    pub fn i32be(&mut self) -> i32 {
        i32::from_be_bytes(self.take())
    }

    /// The next number in eight bytes, the large one first.
    pub fn u64be(&mut self) -> f64 {
        nearest_f64(u64::from_be_bytes(self.take()))
    }

    /// The same, the small one first.
    pub fn u64le(&mut self) -> f64 {
        nearest_f64(u64::from_le_bytes(self.take()))
    }

    /// The next number in five bytes, the large one first.
    pub fn u40be(&mut self) -> u64 {
        let [one, two, three, four, five] = self.take();
        u64::from_be_bytes([0, 0, 0, one, two, three, four, five])
    }

    /// The next number with a fraction, in four bytes.
    pub fn f32be(&mut self) -> f64 {
        f32::from_be_bytes(self.take()).into()
    }

    /// The same in eight bytes.
    pub fn f64be(&mut self) -> f64 {
        f64::from_be_bytes(self.take())
    }

    /// The same in ten bytes, as AIFF has the rate of a sound.
    pub fn f80be(&mut self) -> f64 {
        if !self.has(10) {
            return 0.0;
        }
        let sign = self.u16be();
        let whole = nearest_f64(self.u32be()) * 4_294_967_296.0 + nearest_f64(self.u32be());
        let power = i32::from(sign & 0x7fff);
        if power == 0x7fff || (power == 0 && whole == 0.0) {
            return 0.0;
        }
        let number = whole * 2_f64.powi(power - 16_383 - 63);
        if sign & 0x8000 == 0 { number } else { -number }
    }

    /// The next bytes, as many of so many as there are.
    pub fn slice(&mut self, length: usize) -> &'a [u8] {
        let rest = self.bytes.get(self.offset..).unwrap_or_default();
        let part = rest.get(..length).unwrap_or(rest);
        self.offset += part.len();
        part
    }

    /// The next four bytes as they are.
    pub fn name(&mut self) -> [u8; 4] {
        self.take()
    }

    /// The same, each as a letter.
    pub fn fourcc(&mut self) -> String {
        self.slice(4).iter().copied().map(char::from).collect()
    }

    /// A text in so many bytes: [`ascii`].
    pub fn ascii(&mut self, length: usize) -> String {
        ascii(self.slice(length))
    }

    /// A text in so many bytes: [`utf8`].
    pub fn utf8(&mut self, length: usize) -> String {
        utf8(self.slice(length))
    }
}

/// Reads bits, those of the large values first.
#[derive(Debug, Clone)]
pub struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Bits<'a> {
    /// Reads `bytes` from the byte at `start` on.
    #[must_use]
    pub const fn new(bytes: &'a [u8], start: usize) -> Self {
        Self { bytes, at: start * 8 }
    }

    /// How many bits are left.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        (self.bytes.len() * 8).saturating_sub(self.at)
    }

    /// Passes over so many.
    pub fn skip(&mut self, bits: usize) {
        self.at = (self.bytes.len() * 8).min(self.at.saturating_add(bits));
    }

    /// A number in so many bits, 32 at the most. It is 0, and nothing is read, when there aren't so many.
    pub fn read(&mut self, bits: usize) -> u32 {
        if bits == 0 || bits > 32 || bits > self.remaining() {
            return 0;
        }
        let mut number = 0;
        for _ in 0..bits {
            let byte = self.bytes.get(self.at / 8).copied().unwrap_or(0);
            number = (number << 1) | u32::from((byte >> (7 - self.at % 8)) & 1);
            self.at += 1;
        }
        number
    }

    /// Whether the next bit is set.
    pub fn flag(&mut self) -> bool {
        self.read(1) == 1
    }

    /// A number as H.264 and HEVC write it: as many zeros as it has bits stand before it.
    pub fn ue(&mut self) -> u32 {
        let mut zeros = 0;
        while self.remaining() > 0 && self.read(1) == 0 && zeros < 31 {
            zeros += 1;
        }
        if zeros == 0 || zeros >= 31 || self.remaining() < zeros {
            return 0;
        }
        (1 << zeros) - 1 + self.read(zeros)
    }

    /// The same for one that can be below zero.
    pub fn se(&mut self) -> i64 {
        let code = i64::from(self.ue());
        if code % 2 == 1 { (code + 1) / 2 } else { -(code / 2) }
    }
}

/// The unit of H.264 or HEVC without the bytes that keep its zeros from looking like the beginning of another one.
#[must_use]
pub fn without_guards(unit: &[u8]) -> Vec<u8> {
    let (mut plain, mut zeros) = (Vec::with_capacity(unit.len()), 0);
    for &byte in unit {
        if zeros == 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        plain.push(byte);
        zeros = if byte == 0 { zeros + 1 } else { 0 };
    }
    plain
}
