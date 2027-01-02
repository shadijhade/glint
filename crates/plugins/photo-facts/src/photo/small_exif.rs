//! The little of EXIF that stays when all else goes: what turns the picture upright, and which colors it has.

use super::bytes::number_bytes;
use super::exif::{main, shot};
use super::found::Look;
use glint_num::saturating_u64;

/// What values are made of.
const LETTERS: u64 = 2;
const SHORT: u64 = 3;
const LONG: u64 = 4;
const ANYTHING: u64 = 7;

/// What stands for the colors when they aren't the usual ones.
const OTHER_COLORS: u64 = 0xffff;

/// Whether a photo looks as it should without any EXIF.
#[must_use]
pub fn is_plain(look: &Look) -> bool {
    look.orientation <= 1.0 && !look.is_adobe_rgb
}

/// EXIF that says nothing else.
#[must_use]
pub fn small_exif(look: &Look) -> Vec<u8> {
    let start = b"MM\0\x2a\0\0\0\x08".to_vec();
    let short = |number| [number_bytes(number, 2, false), vec![0; 2]].concat();
    let long = |number| number_bytes(number, 4, false);
    let turned = entry(main::ORIENTATION, SHORT, 1, &short(saturating_u64(look.orientation)));
    if !look.is_adobe_rgb {
        return [start, directory_of(&[turned])].concat();
    }
    // Each directory has two entries here, and so 30 bytes. One comes behind the other. The last says by "R03" that the colors
    // are those of Adobe RGB.
    [
        start,
        directory_of(&[turned, entry(main::SHOT, LONG, 1, &long(38))]),
        directory_of(&[
            entry(shot::COLOR_SPACE, SHORT, 1, &short(OTHER_COLORS)),
            entry(shot::INTEROPERABILITY, LONG, 1, &long(68)),
        ]),
        directory_of(&[entry(1, LETTERS, 4, b"R03\0"), entry(2, ANYTHING, 4, b"0100")]),
    ]
    .concat()
}

fn entry(tag: u16, kind: u64, count: u64, value: &[u8]) -> Vec<u8> {
    let head = [
        number_bytes(tag.into(), 2, false),
        number_bytes(kind, 2, false),
        number_bytes(count, 4, false),
    ];
    [head.concat(), value.to_vec()].concat()
}

/// The entries, how many there are, and that no other directory follows.
fn directory_of(entries: &[Vec<u8>]) -> Vec<u8> {
    let count = number_bytes(entries.len() as u64, 2, false);
    [count, entries.concat(), vec![0; 4]].concat()
}
