//! All small pictures of a theme on one sheet, on the grounds that they are on in a window: large, so that one sees
//! what they are, and as small as they are in a list, so that one sees whether that is still so.

use super::frame::Frame;
use super::layout::{Words, write_at};
use super::pictures::{folder_at, page_at, place_at};
use super::tones::Tone;
use crate::making::poster::drawings::drawing_for;
use crate::making::poster::look::{Room, filled, painted, rect};
use glint_model::num::nearest_f64;

const FOLDERS: [&str; 8] = [
    "folder",
    "folder-home",
    "folder-desktop",
    "folder-documents",
    "folder-downloads",
    "folder-pictures",
    "folder-music",
    "folder-videos",
];
const FILES: [&str; 8] = ["image", "video", "audio", "text", "sheet", "slides", "archive", "code"];
const PLACES: [&str; 10] = [
    "home",
    "recent",
    "gallery",
    "desktop",
    "documents",
    "downloads",
    "pictures",
    "music",
    "drive",
    "bin",
];
/// The sizes that they have in a window: in the sidebar, in a list, and in heads.
const SIZES: [f64; 5] = [16.0, 18.0, 24.0, 40.0, 52.0];

const LEFT: f64 = 24.0;

/// How large the sheet is.
pub const SHEET: Room = Room {
    x: 0.0,
    y: 0.0,
    wide: 1040.0,
    high: 424.0,
};

/// One of them in each size, from `x` on.
fn in_row(x: f64, draw: impl Fn(f64, f64, f64) -> String) -> String {
    let mut before = 0.0;
    let each = SIZES.map(|size| {
        let drawn = draw(x + before, 278.0 + (52.0 - size) / 2.0, size);
        before += size + 18.0;
        drawn
    });
    each.concat()
}

/// All of the sheet.
#[must_use]
pub fn icons_in(frame: &Frame) -> String {
    let look = &frame.look;
    let (files, rail) = (&frame.tones.files, &frame.tones.rail);
    let label = |text: &str, y: f64, tone: &Tone| write_at(frame, text, LEFT, y, Words::small(&tone.quiet));
    let step = (SHEET.wide - LEFT * 2.0) / nearest_f64(FILES.len());
    let mut drawn = rect(0.0, 0.0, SHEET.wide, SHEET.high, 0.0, &filled(&files.ground, 1.0));
    drawn += &label("Folders", 18.0, files);
    let is_there = |name: &&str| *name == "folder" || drawing_for(look, name).is_some_and(|own| !own.is_empty());
    for (nth, name) in FOLDERS.into_iter().filter(is_there).enumerate() {
        drawn += &folder_at(frame, files, LEFT + nearest_f64(nth) * step, 32.0, 96.0, name);
    }
    drawn += &label("Files", 148.0, files);
    for (nth, kind) in FILES.into_iter().enumerate() {
        drawn += &page_at(frame, files, LEFT + nearest_f64(nth) * step, 164.0, 72.0, kind);
    }
    drawn += &label("As small as in the sidebar, in a list and in heads", 258.0, files);
    drawn += &in_row(LEFT, |x, y, size| folder_at(frame, files, x, y, size, "folder"));
    drawn += &in_row(LEFT + 300.0, |x, y, size| page_at(frame, files, x, y, size, "image"));
    drawn += &in_row(LEFT + 600.0, |x, y, size| page_at(frame, files, x, y, size, "code"));
    let paint = painted(look, &rail.fill, 1.0);
    drawn += &rect(0.0, 342.0, SHEET.wide, SHEET.high - 342.0, 0.0, &paint);
    drawn += &label("Places in the sidebar, large and as they are", 358.0, rail);
    for (nth, place) in PLACES.into_iter().enumerate() {
        let x = LEFT + nearest_f64(nth) * 100.0;
        drawn += &place_at(frame, rail, x, 372.0, 40.0, place, None);
        drawn += &place_at(frame, rail, x + 48.0, 384.0, 16.0, place, None);
    }
    drawn
}
