//! The files in a window as large tiles: plain, each on a card or a print, or standing on shelves.

use super::files::{FILES, File, SELECTED, ink_for, tone_for};
use super::frame::Frame;
use super::glass::card_fill;
use super::layout::{Words, write_at};
use super::pictures::{folder_at, page_at};
use super::shapes::{LIES, lain, line_round, marked_at};
use super::tones::{BLACK, WHITE, toward};
use crate::making::js;
use crate::making::poster::drawings::drawing_for;
use crate::making::poster::look::{ANY, DOWN, Room, clipped, cornered, filled, n, rect, round_of, shaded};
use crate::making::poster::words::At;
use glint_model::num::{nearest_f64, saturating_usize};

/// How many stand side by side, how far a picture is under the top of its tile, and how much there is under it.
const ACROSS: usize = 6;
const OVER: f64 = 11.0;
const UNDER: f64 = 57.0;
/// How much of its square a folder fills, and a file, and how far they are over their name at the most.
const FOLDER: f64 = 0.92;
const PAGE: f64 = 0.84;
const LINE: f64 = 16.0;

/// The files in rows across a room.
#[must_use]
pub fn tiles_in(frame: &Frame, room: Room) -> String {
    let Room { x, y, wide, high } = room;
    let step = (wide - 16.0) / nearest_f64(ACROSS);
    let square = step - 24.0;
    let tall = js::round(square) + OVER + UNDER;
    let rows = saturating_usize((high / tall).ceil());
    let mut drawn = String::new();
    if frame.look.chosen("tiles") == "shelf" {
        for row in 0..rows {
            drawn += &shelf_in(frame, x, y + nearest_f64(row) * tall + OVER + square - 2.0, wide);
        }
    }
    for (nth, one) in FILES.iter().enumerate().take(rows * ACROSS) {
        let at = Room {
            x: x + 8.0 + nearest_f64(nth % ACROSS) * step + 2.0,
            y: y + nearest_f64(nth / ACROSS) * tall + 2.0,
            wide: step - 4.0,
            high: tall - 4.0,
        };
        drawn += &tile_in(frame, one, nth, at, square);
    }
    let all = Room {
        high: high.max(0.0),
        ..room
    };
    clipped(&frame.look, "rows", &cornered(all, [0.0; 4]), &drawn)
}

/// The board that a row stands on, with the shade under it: a real one in the color of cards, or else a line.
fn shelf_in(frame: &Frame, x: f64, y: f64, wide: f64) -> String {
    let tones = &frame.tones;
    let files = &tones.files;
    let by_side = |dark: f64, light: f64| if files.is_dark { dark } else { light };
    let own = (tones.card.id != "files").then_some(&tones.card.card);
    let thick = if own.is_some() { 7.0 } else { 3.0 };
    let stops = [(0.0, BLACK, by_side(0.34, 0.1)), (1.0, BLACK, 0.0)];
    let shade = shaded(&frame.look, &stops, DOWN);
    let line = |high: f64, color: &str| rect(x, y, wide, high, 0.0, &filled(color, 1.0));
    let board = match own {
        Some(own) => [line(thick, own), line(1.0, &toward(own, WHITE, 0.28))].concat(),
        None => line(thick, &toward(&files.ground, &files.text, by_side(0.3, 0.24))),
    };
    [board, rect(x, y + thick, wide, 5.0, 0.0, &shade)].concat()
}

fn tile_in(frame: &Frame, one: &File, nth: usize, room: Room, square: f64) -> String {
    let Frame { look, tones, .. } = frame;
    let is_print = look.chosen("tiles") == "polaroid";
    let is_selected = nth == SELECTED;
    let is_card = is_print || look.chosen("tiles") == "card";
    let on = if is_card { &tones.card } else { &tones.files };
    let tone = tone_for(frame, is_card, is_selected);
    // A print has the corners of paper, and lies on the sheet.
    let round = if is_print {
        2.0
    } else {
        round_of(look, "Rows", 8.0, ANY)
    };
    let Room { x, y, wide, high } = room;
    let middle = x + wide / 2.0;
    let mut drawn = String::new();
    if is_card {
        let paint = card_fill(look, &on.card);
        drawn += &if is_print {
            lain(look, room, round, &paint, &LIES)
        } else {
            rect(x, y, wide, high, round, &paint)
        };
        if !is_selected {
            drawn += &line_round(room, round, &on.line);
        }
    }
    if is_selected {
        drawn += &marked_at(look, room, [on, &tones.mark], &on.selected, round, false);
    }
    drawn += &picture_of(frame, one, middle, y + OVER - 2.0, square);
    let color = &ink_for(frame, one.kind, tone);
    let at = At::Middle;
    let name = Words {
        at,
        room: Some(wide - 12.0),
        ..Words::small(color)
    };
    let size = Words {
        at,
        size: 11.0,
        ..Words::of(&tone.quiet)
    };
    drawn += &write_at(frame, one.name, middle, y + square + 24.0, name);
    drawn += &write_at(frame, one.size, middle, y + square + 41.0, size);
    drawn
}

/// What is on a tile in its square: a photo as wide as that, or the picture of a file or a folder.
fn picture_of(frame: &Frame, one: &File, middle: f64, y: f64, square: f64) -> String {
    let look = &frame.look;
    let is_standing = look.chosen("tiles") == "shelf";
    if one.kind == "image" {
        let down = if is_standing { 0.25 } else { 0.125 };
        return photo(middle - square / 2.0, y + down * square, square);
    }
    let is_folder = one.kind == "folder";
    let across = square * if is_folder { FOLDER } else { PAGE };
    // The air that there is under it in its own picture, and in its square: what stands on a board is without that, and
    // others are no further over their name than a line.
    let has_own = drawing_for(look, "folder").is_some_and(|own| !own.is_empty());
    let foot = if is_folder && !has_own { 0.15 } else { 0.06 };
    let air = (square - across) / 2.0 + across * foot;
    let lower = if is_standing { air } else { (air - LINE).max(0.0) };
    let (x, y) = (middle - across / 2.0, y + (square - across) / 2.0 + lower);
    let tone = &frame.tones.files;
    if is_folder {
        folder_at(frame, tone, x, y, across, "folder")
    } else {
        page_at(frame, tone, x, y, across, one.kind)
    }
}

/// A photo, as nobody's own are in the picture: a bay in the morning.
fn photo(x: f64, y: f64, wide: f64) -> String {
    let at = format!(
        r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="0 0 120 90">"#,
        n(x),
        n(y),
        n(wide),
        n(wide * 0.75)
    );
    let drawn = concat!(
        r##"<path d="M0 0H120V90H0z" fill="#f3c08b"/><path d="M0 0H120V26H0z" fill="#f7d9a8"/><circle cx="82" "##,
        r##"cy="40" r="11" fill="#fff4d6"/><path d="M0 46L22 32L44 46L64 36L92 48L120 38V60H0z" fill="#b5708a"/>"##,
        r##"<path d="M0 54H120V90H0z" fill="#4d6d9a"/><path d="M62 60H102M70 67H96M58 74H106" stroke="#fbe3b4" "##,
        r#"stroke-width="2" stroke-opacity=".7"/></svg>"#,
    );
    [at.as_str(), drawn].concat()
}
