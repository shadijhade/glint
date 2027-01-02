//! The little of EXIF that matters for a page: how a camera was held, and how many pixels there are to an inch.

use crate::bytes::part;
use glint_num::usize_from_u64;

/// How a picture was held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    /// From 1 to 8, where 1 is upright.
    pub orientation: u8,
    /// Pixels in an inch.
    pub density: Option<f64>,
}

const ORIENTATION: u32 = 0x0112;
const X_RESOLUTION: u32 = 0x011a;
const RESOLUTION_UNIT: u32 = 0x0128;

/// The unit that says that the resolution is for a centimeter, and not for an inch.
const CENTIMETER: u32 = 3;

/// The most entries that are looked at.
const MOST: usize = 200;

/// Reads what stands behind `Exif` in a JPEG, which is a small TIFF. What is broken in it is as if it weren't there.
#[must_use]
pub fn held_in(tiff: &[u8]) -> Held {
    let is_little = tiff.first() == Some(&0x49);
    // What stands behind the end is 0.
    let number = |at: usize, length: usize| {
        let own = part(tiff, at, at.saturating_add(length));
        let all = |number: u32, byte: &u8| (number << 8) | u32::from(*byte);
        match (own.len() == length, is_little) {
            (false, _) => 0,
            (true, true) => own.iter().rev().fold(0, all),
            (true, false) => own.iter().fold(0, all),
        }
    };
    let place = |at: usize| usize_from_u64(u64::from(number(at, 4)));
    let directory = place(4);
    let count = usize_from_u64(u64::from(number(directory, 2))).min(MOST);
    // Each entry has 12 bytes: what it is, of which type, how many, and the value, or where that is.
    let entry_of = |tag: u32| {
        let mut entries = (0..count).map(|at| directory.saturating_add(2 + at * 12));
        entries.find(|at| number(*at, 2) == tag)
    };
    let orientation = entry_of(ORIENTATION).map_or(1, |at| number(at.saturating_add(8), 2));
    let pixels = entry_of(X_RESOLUTION).map_or(0.0, |at| {
        let at = place(at.saturating_add(8));
        f64::from(number(at, 4)) / f64::from(number(at.saturating_add(4), 4))
    });
    let unit = entry_of(RESOLUTION_UNIT).map(|at| number(at.saturating_add(8), 2));
    let inches = if unit == Some(CENTIMETER) { 2.54 } else { 1.0 };
    Held {
        orientation: u8::try_from(orientation)
            .ok()
            .filter(|own| (1..=8).contains(own))
            .unwrap_or(1),
        density: (pixels > 0.0 && pixels.is_finite()).then_some(pixels * inches),
    }
}
