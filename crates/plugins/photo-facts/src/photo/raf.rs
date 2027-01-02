//! RAF, the raw files of Fujifilm: a JPEG that says all there is to say, and the raw picture behind it.

use super::bytes::number_at;
use super::found::{Found, RAW, Size};
use super::jpeg::read_jpeg;
use super::source::{Source, goes_on};
use glint_plugin::fault::Done;

/// Where it says where the JPEG is.
const JPEG_AT: usize = 84;

/// Where it says where the list is of what there is to know of the raw picture.
const LIST_AT: usize = 92;

/// The number that the size of the picture has in this list.
const SIZE: u64 = 0x0111;

/// Reads a RAF, if it is one.
pub fn read_raf(source: &Source, is_quick: bool) -> Done<Option<Found>> {
    let head = source.read(0, 100)?;
    if !head.starts_with(b"FUJIFILMCCD-RAW ") {
        return Ok(None);
    }
    let number = |at| number_at(&head, at, 4, false);
    let jpeg = read_jpeg(&source.part(number(JPEG_AT), number(JPEG_AT + 4)), is_quick)?;
    let size = size_in(&source.from(number(LIST_AT)))?;
    Ok(jpeg.map(|jpeg| Found {
        format: RAW,
        size,
        ..jpeg
    }))
}

fn size_in(list: &Source) -> Done<Option<Size>> {
    let count = number_at(&list.read(0, 4)?, 0, 4, false);
    let mut at = 4;
    for _ in 0..count {
        goes_on()?;
        let Ok([a, b, c, d, high, low, wide, narrow]) = <[u8; 8]>::try_from(list.read(at, 8)?) else {
            break;
        };
        let number = |high, low| u64::from(u16::from_be_bytes([high, low]));
        if number(a, b) == SIZE {
            return Ok(Some(Size::of(number(wide, narrow), number(high, low))));
        }
        at += 4 + number(c, d);
    }
    Ok(None)
}
