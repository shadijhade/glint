//! The picture of a print that slicers put into its G-code, for the display of the printer. It is there in several sizes.

use super::kinds::{u16_at, u32_at};
use super::{Source, broken};
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::ops::Range;

/// One of them: how many pixels wide it is, and the bytes of a PNG or a JPEG.
struct Sliced {
    width: u32,
    bytes: Bytes,
}

/// Where the bytes of a picture are.
enum Bytes {
    /// In the file as they are.
    Here(Range<usize>),
    /// In its lines, as Base64.
    Written(String),
}

/// They stand in the first part of a file, which can have hundreds of megabytes.
const FIRST: u64 = 2 << 20;

/// The least width that is worth a look. Some are for a corner of a display, and have 16 pixels.
const LEAST: u32 = 96;

/// What a binary G-code begins with, and how long its head is.
const BINARY: &[u8] = b"GCDE";
const HEAD: usize = 10;

/// The kinds of its blocks that count here: the moves, which come last, and a picture.
const MOVES: u16 = 1;
const PICTURE: u16 = 5;

/// The formats of a picture that is no PNG and no JPEG begin with this number.
const OTHERS: u16 = 2;

/// The bytes of the picture in a G-code that is best for `size` pixels each way.
pub fn picture_in(source: &Source<'_>, size: u32) -> Done<Option<Vec<u8>>> {
    let file = source.bytes(0, FIRST)?;
    let mut all = if file.starts_with(BINARY) {
        packed_in(&file)?
    } else {
        written_in(&file)
    };
    all.retain(|sliced| sliced.width >= LEAST);
    all.sort_by_key(|sliced| sliced.width);
    let best = all.iter().find(|sliced| sliced.width >= size).or_else(|| all.last());
    let Some(best) = best else { return Ok(None) };
    match &best.bytes {
        Bytes::Here(range) => Ok(file.get(range.clone()).map(<[u8]>::to_vec)),
        Bytes::Written(lines) => js::from_base64(lines).ok_or_else(broken).map(Some),
    }
}

/// Those in a text: `; thumbnail begin 300x300 12000`, the file in Base64, and an end like that.
fn written_in(text: &[u8]) -> Vec<Sliced> {
    let is_end = |line: &[u8]| matches!(line, b"; thumbnail end" | b"; thumbnail_JPG end");
    let mut all = Vec::new();
    let mut lines = text.split(|sign| matches!(sign, b'\n' | b'\r'));
    while let Some(line) = lines.next() {
        let Some(width) = width_in(line) else { continue };
        let mut written = String::new();
        let mut is_whole = false;
        for line in lines.by_ref() {
            if is_end(line) {
                is_whole = true;
                break;
            }
            let signs = line
                .iter()
                .filter(|sign| !matches!(sign, b';' | b' ' | b'\t' | 0x0b | 0x0c | 0xa0));
            written.extend(signs.map(|sign| char::from(*sign)));
        }
        if is_whole {
            all.push(Sliced {
                width,
                bytes: Bytes::Written(written),
            });
        }
    }
    all
}

/// The width in a line that begins a picture.
fn width_in(line: &[u8]) -> Option<u32> {
    let rest = std::str::from_utf8(line).ok()?.strip_prefix("; thumbnail")?;
    let rest = rest.strip_prefix("_JPG").unwrap_or(rest).strip_prefix(" begin ")?;
    let (size, length) = rest.split_once(' ')?;
    let (width, height) = size.split_once('x')?;
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|digit| digit.is_ascii_digit());
    let is_one = is_number(width) && is_number(height) && is_number(length);
    is_one.then(|| width.parse().unwrap_or(u32::MAX))
}

/// Goes from block to block, of which each says what it is and how long.
fn packed_in(file: &[u8]) -> Done<Vec<Sliced>> {
    let small = |at: usize| u16_at(file, at).ok_or_else(broken);
    let is_checked = small(8)? != 0;
    let mut all = Vec::new();
    let mut at = HEAD;
    while at + 14 <= file.len() {
        let kind = small(at)?;
        if kind == MOVES {
            break;
        }
        let is_packed = small(at + 2)? != 0;
        let length = u32_at(file, at + if is_packed { 8 } else { 4 }).ok_or_else(broken)?;
        let about = at + if is_packed { 12 } else { 8 };
        let begin = about + if kind == PICTURE { 6 } else { 2 };
        let end = begin + usize_from_u64(u64::from(length));
        if kind == PICTURE && !is_packed && small(about)? < OTHERS && end <= file.len() {
            all.push(Sliced {
                width: u32::from(small(about + 2)?),
                bytes: Bytes::Here(begin..end),
            });
        }
        at = end + if is_checked { 4 } else { 0 };
    }
    Ok(all)
}
