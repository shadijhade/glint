//! LZW, which packs the streams of PDFs from before 1996, and those of a few programs since.

use crate::bytes::part;

/// The codes that are no byte: one forgets all that was seen, one says that nothing more comes, and the rest are texts.
const CLEAR: usize = 256;
const END: usize = 257;
const FIRST: usize = 258;

const MOST_CODES: usize = 4096;

/// Unpacks `bytes`, up to `most` of them. Each code but the first gives a new one its meaning: the text of the code before it, and
/// one byte more. A code has more bits once they are needed, or `early`: that many codes before.
#[must_use]
pub fn lzw_unpacked(bytes: &[u8], early: usize, most: usize) -> Vec<u8> {
    let mut plain: Vec<u8> = Vec::with_capacity(bytes.len().saturating_mul(4).min(most));
    // Each text has stood in `plain` before: where that was, and how long it is.
    let (mut starts, mut lengths) = (vec![0; MOST_CODES], vec![0; MOST_CODES]);
    let (mut next, mut width, mut before, mut bit) = (FIRST, 9, 0, 0);
    while bit + width <= bytes.len() * 8 && plain.len() < most {
        let code = bits_at(bytes, bit, width);
        bit += width;
        if code == END {
            break;
        }
        if code == CLEAR {
            (next, width, before) = (FIRST, 9, 0);
            continue;
        }
        if before > 0 && next < MOST_CODES {
            starts[next] = plain.len() - before;
            lengths[next] = before + 1;
            next += 1;
        }
        // Only broken data has a code that means nothing yet.
        if code >= next {
            break;
        }
        if let Ok(byte) = u8::try_from(code) {
            plain.push(byte);
            before = 1;
        } else {
            // One after another: the last byte of the newest text is the first that is written here.
            let (start, length) = (starts[code], lengths[code]);
            for at in start..start + length {
                let byte = plain.get(at).copied().unwrap_or(0);
                plain.push(byte);
            }
            before = length;
        }
        while next.saturating_add(early) >= 1 << width && width < 12 {
            width += 1;
        }
    }
    plain
}

/// The number that the `width` bits from `at` on are. They are in three bytes at most.
fn bits_at(bytes: &[u8], at: usize, width: usize) -> usize {
    let first = at / 8;
    let three = part(bytes, first, first + 3);
    let three = (0..3).fold(0, |all, next| {
        (all << 8) | usize::from(three.get(next).copied().unwrap_or(0))
    });
    (three >> (24 - at % 8 - width)) & ((1 << width) - 1)
}
