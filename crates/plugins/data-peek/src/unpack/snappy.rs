//! Unpacks Snappy, without the frames that some programs put around it.

use super::{add, repeat, room_for, whole};
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// Unpacks a page into so many bytes.
pub fn unpack(packed: &[u8], size: usize) -> Done<Vec<u8>> {
    let mut output = room_for(size, packed.len())?;
    // It begins with its length in groups of seven bits, which is known already.
    let mut at = packed.iter().position(|byte| *byte < 128).map_or(0, |end| end + 1);
    while let Some(tag) = packed.get(at) {
        at += 1;
        let upper = usize::from(tag >> 2);
        // A number in some bytes, the lowest first.
        let next = |width: usize| -> Done<usize> {
            let bytes = packed.get(at..at + width).ok_or_else(broken)?;
            Ok(bytes
                .iter()
                .rev()
                .fold(0, |number, byte| (number << 8) | usize::from(*byte)))
        };
        match tag & 3 {
            0 => {
                // Long texts say their length in one to four bytes of their own.
                let width = (upper + 1).saturating_sub(60);
                let length = if width == 0 { upper } else { next(width)? } + 1;
                at += width;
                add(&mut output, packed, at, length, size)?;
                at += length;
            }
            1 => {
                repeat(&mut output, (upper >> 3) * 256 + next(1)?, (upper & 7) + 4, size)?;
                at += 1;
            }
            kind => {
                let width = if kind == 2 { 2 } else { 4 };
                repeat(&mut output, next(width)?, upper + 1, size)?;
                at += width;
            }
        }
    }
    whole(output, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_unpacked() {
        // "Glint" as it is, then seven letters from five back in one way, and four from twelve back in each other way.
        let page = [
            &[20, 4 << 2][..],
            b"Glint",
            &[(3 << 2) | 1, 5],
            &[(3 << 2) | 2, 12, 0],
            &[(3 << 2) | 3, 16, 0, 0, 0],
        ]
        .concat();
        assert_eq!(unpack(&page, 20).as_deref(), Ok(&b"GlintGlintGlGlinGlin"[..]));
        let long = [&[0xc8, 1, 60 << 2, 199][..], &[7; 200]].concat();
        assert_eq!(unpack(&long, 200), Ok(vec![7; 200]));
        for broken_page in [&page[..8], &page[..3], &long[..90], &[5, 1, 9][..], &[200]] {
            assert_eq!(unpack(broken_page, 20), Err(broken()), "{broken_page:?}");
        }
    }
}
