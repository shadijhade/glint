//! What a JPEG says of itself before its picture begins. With that it can stand in a PDF as it is.

use super::exif::held_in;
use crate::bytes::{find, find_byte, number_at, part, rest, short_at};
use crate::pdf::source::Source;
use glint_plugin::fault::Done;
use std::collections::BTreeMap;

/// What a JPEG says of itself.
#[derive(Clone, Debug)]
pub struct Jpeg {
    /// How many pixels it is wide.
    pub width: usize,
    /// How many it is high.
    pub height: usize,
    /// How many colors each pixel is made of: 1 is grey, 3 are colors for a screen, and 4 are for print.
    pub components: u8,
    /// Whether the four colors for print say how little ink there is, as Adobe's programs write them.
    pub is_inverted: bool,
    /// From 1 to 8, as in EXIF. 1 is upright.
    pub orientation: u8,
    /// Pixels in an inch.
    pub density: Option<f64>,
    /// What its colors are exactly (ICC). It is empty when it doesn't say it.
    pub profile: Vec<u8>,
}

const START: u8 = 0xd8;
const SCAN: u8 = 0xda;
const END: u8 = 0xd9;
const JFIF: u8 = 0xe0;
const EXIF: u8 = 0xe1;
const PROFILE: u8 = 0xe2;
const ADOBE: u8 = 0xee;

/// The kinds of JPEG that PDF knows: those that are read from the top down, and those that get clearer step by step.
const FRAMES: [u8; 3] = [0xc0, 0xc1, 0xc2];

/// Reads the parts before the picture. There is nothing when this is no JPEG, or one of a kind that PDF doesn't know.
pub fn jpeg_in(source: &Source) -> Done<Option<Jpeg>> {
    let (mut held, mut density, mut is_inverted) = (held_in(&[]), None, false);
    // It can be cut into several parts, each with a number that says which one it is.
    let mut profile: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    if source.read(0, 2)? != [0xff, START] {
        return Ok(None);
    }
    let mut at = 2;
    loop {
        let begins = source.read(at, 4)?;
        let [0xff, kind, high, low] = *begins else {
            return Ok(None);
        };
        if kind == SCAN || kind == END {
            return Ok(None);
        }
        // There can be any number of these bytes before a part.
        if kind == 0xff {
            at += 1;
            continue;
        }
        let length = u64::from(u16::from_be_bytes([high, low]));
        let bytes = source.read(at + 4, length.saturating_sub(2))?;
        at += 2 + length;
        if kind == JFIF && bytes.starts_with(b"JFIF\0") {
            density = density_of(&bytes);
        } else if kind == EXIF && bytes.starts_with(b"Exif\0") {
            held = held_in(rest(&bytes, 6));
        } else if kind == PROFILE && bytes.starts_with(b"ICC_PROFILE\0") {
            if let Some(number) = bytes.get(12) {
                profile.insert(*number, rest(&bytes, 14).to_vec());
            }
        } else if kind == ADOBE && bytes.starts_with(b"Adobe") {
            is_inverted = true;
        } else if FRAMES.contains(&kind) {
            let (bits, components) = (bytes.first(), bytes.get(5).copied().unwrap_or(0));
            let (height, width) = (short_at(&bytes, 1), short_at(&bytes, 3));
            if bits != Some(&8) || ![1, 3, 4].contains(&components) || width == 0 || height == 0 {
                return Ok(None);
            }
            return Ok(Some(Jpeg {
                width,
                height,
                components,
                is_inverted: is_inverted && components == 4,
                orientation: held.orientation,
                density: density.or(held.density),
                profile: profile.into_values().flatten().collect(),
            }));
        }
    }
}

/// A JPEG without what it says of its colors, of how it was held and of all else, and without the small copy of itself that it can
/// have. A PDF doesn't look at that, so its picture is what the numbers in the JPEG say.
#[must_use]
pub fn bare_jpeg(bytes: &[u8]) -> Vec<u8> {
    // Some PDFs have a few other bytes before it.
    let Some(start) = find(part(bytes, 0, 1024), &[0xff, START], 0) else {
        return bytes.to_vec();
    };
    let mut kept = part(bytes, 0, start + 2).to_vec();
    let mut mark = next_mark(bytes, start + 2, false);
    while mark < bytes.len() {
        let kind = bytes.get(mark + 1).copied().unwrap_or(0);
        // What some phones write behind the picture, such as a film of the same moment, isn't shown by a PDF.
        if kind == END {
            kept.extend_from_slice(part(bytes, mark, mark + 2));
            return kept;
        }
        let end = end_of_part(bytes, mark);
        // The numbers of a scan stand between its head and the next mark.
        let next = next_mark(bytes, end, kind == SCAN);
        if kind >= JFIF {
            kept.extend(about_colors(part(bytes, mark, end)));
        } else {
            kept.extend_from_slice(part(bytes, mark, next));
        }
        mark = next;
    }
    kept
}

/// What a part says of how the numbers become colors. Only the one that nearly every JPEG begins with does, and that of Adobe's
/// programs. All others say how it was held, where, or any words.
fn about_colors(own: &[u8]) -> Vec<u8> {
    let (kind, name) = (own.get(1), part(own, 4, 9));
    let is_jfif = kind == Some(&JFIF) && name == b"JFIF\0";
    let is_of_adobe = kind == Some(&ADOBE) && name == b"Adobe";
    if !(is_jfif || is_of_adobe) {
        return Vec::new();
    }
    let mut head = part(own, 0, if is_jfif { 18 } else { 16 }).to_vec();
    let length = u8::try_from(head.len() - 2).unwrap_or(0);
    head[2] = 0;
    head[3] = length;
    // The last two bytes of the first one say how large the copy is that follows it.
    for byte in head.iter_mut().skip(16) {
        *byte = 0;
    }
    head
}

/// Where the next part begins from `at` on, or where the bytes end.
fn next_mark(bytes: &[u8], at: usize, is_in_scan: bool) -> usize {
    let mut next = find_byte(bytes, 0xff, at);
    while let Some(mark) = next {
        let is_within = bytes.get(mark + 1).is_some_and(|kind| is_within(*kind));
        let is_none = is_within || (is_in_scan && is_damage(bytes, mark));
        if !is_none {
            return mark;
        }
        next = find_byte(bytes, 0xff, mark + 1);
    }
    bytes.len()
}

/// Whether no part begins with such a mark: it stands within a scan, or it is no mark, as with a 0.
const fn is_within(kind: u8) -> bool {
    kind < FRAMES[0] || (kind >= 0xd0 && kind < END) || kind == 0xff
}

/// Whether what looks like a part with words is only a broken place in a scan, as no other part follows it.
fn is_damage(bytes: &[u8], mark: usize) -> bool {
    bytes.get(mark + 1).is_some_and(|kind| *kind >= JFIF) && bytes.get(end_of_part(bytes, mark)) != Some(&0xff)
}

/// Where the part ends that begins with this `mark`. The two bytes that say how long it is count too.
fn end_of_part(bytes: &[u8], mark: usize) -> usize {
    mark + 2 + short_at(bytes, mark + 2).max(2)
}

/// What stands in the part that nearly every JPEG begins with. It has a shape instead of a density when the unit is 0.
fn density_of(bytes: &[u8]) -> Option<f64> {
    let (unit, density) = (bytes.get(7).copied().unwrap_or(0), number_at(bytes, 8, 2));
    if unit == 0 || density < 2.0 {
        return None;
    }
    Some(if unit == 2 { density * 2.54 } else { density })
}
