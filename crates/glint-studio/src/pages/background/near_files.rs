//! Files from close by: a few in rows and as tiles, and their pictures alone.

use super::near::{HIGH, PLAIN, WIDE, edge_of, line_of, plate, rule, upright, word};
use crate::making::color::{middle, mixed, readable};
use crate::making::js;
use crate::making::modes::says;
use crate::making::poster::cut::boxed;
use crate::making::poster::folders::folder;
use crate::making::poster::icons::page;
use crate::making::poster::look::{ANY, Look, RESTS, Room, disc, filled, lined, painted, path, rect, round_of};
use crate::making::poster::parts::{mark_ink, marked};
use crate::making::poster::signs::Sign;
use glint_model::num::nearest_f64;

/// A file: its kind, the color and the sign of that, and how long its name is and its size.
#[derive(Debug, Clone, Copy, PartialEq)]
struct File {
    kind: &'static str,
    key: &'static str,
    mark: Sign,
    name: f64,
    size: f64,
}

const fn file(kind: &'static str, key: &'static str, mark: Sign, name: f64, size: f64) -> File {
    File {
        kind,
        key,
        mark,
        name,
        size,
    }
}

const FOLDER: File = file("folder", "folder", Sign::New, 38.0, 0.0);
const IMAGE: File = file("image", "blue", Sign::Image, 52.0, 18.0);
const SHEET: File = file("sheet", "green", Sign::Grid, 40.0, 13.0);
const VIDEO: File = file("video", "purple", Sign::Film, 46.0, 20.0);
const AUDIO: File = file("audio", "orange", Sign::Note, 40.0, 14.0);
const PDF: File = file("pdf", "red", Sign::Text, 44.0, 16.0);

/// How wide the rows are.
const ROWS: f64 = 140.0;

/// How high the names of their columns stand over them.
const NAMES: f64 = 17.0;

/// The color in the first corner of [`files_near`] and of [`icons_near`].
#[must_use]
pub fn files_corner(look: &Look) -> String {
    look.color("sheet").to_owned()
}

/// Files in rows, and next to them files as tiles.
#[must_use]
pub fn files_near(look: &Look) -> String {
    let high = (HIGH - NAMES) / 4.0;
    let mut drawn = [
        rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(look, look.color("sheet"), 1.0)),
        word(13.0, 9.0, 24.0, look.color("quiet"), 0.7),
        word(ROWS - 34.0, 9.0, 18.0, look.color("quiet"), 0.5),
        rule(look, 0.0, NAMES, ROWS),
    ]
    .concat();
    for (nth, file) in [FOLDER, IMAGE, VIDEO, PDF].into_iter().enumerate() {
        let room = Room {
            x: 6.0,
            y: NAMES + nearest_f64(nth) * high,
            wide: ROWS - 12.0,
            high,
        };
        drawn += &row_of(look, file, nth, room);
    }
    let tiles = Room {
        x: ROWS + 4.0,
        y: 4.0,
        wide: WIDE - ROWS - 10.0,
        high: HIGH - 8.0,
    };
    drawn += &tiles_of(look, tiles);
    drawn
}

/// The pictures of files of six kinds.
#[must_use]
pub fn icons_near(look: &Look) -> String {
    let mut drawn = rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(look, look.color("sheet"), 1.0));
    for (nth, file) in [FOLDER, IMAGE, SHEET, VIDEO, AUDIO, PDF].into_iter().enumerate() {
        let x = 44.0 + nearest_f64(nth % 3) * 76.0;
        let y = 40.0 + nearest_f64(nth / 3) * 70.0;
        drawn += &icon_of(look, file, x, y, if file == FOLDER { 62.0 } else { 55.0 });
    }
    drawn
}

/// The picture of a file with its middle at (x, y).
fn icon_of(look: &Look, file: File, x: f64, y: f64, size: f64) -> String {
    let (left, top) = (x - size / 2.0, y - size / 2.0);
    let drawn = if file.kind == "folder" {
        folder(look, left, top, size)
    } else {
        page(look, left, top, size, file.kind, file.key, file.mark)
    };
    upright(x, drawn)
}

/// What the name of a file is written in: some themes give it the color of its kind.
fn name_of(look: &Look, file: File, ground: &str) -> String {
    let is_colored = match look.chosen("names") {
        "kinds" => true,
        "folders" => file.kind == "folder",
        _ => false,
    };
    readable(look.color(if is_colored { file.key } else { "text" }), &[ground], 4.5)
}

/// A file in a row. The second one is selected.
fn row_of(look: &Look, file: File, nth: usize, room: Room) -> String {
    let Room { x, y, wide, high } = room;
    let (rows, is_selected) = (look.chosen("rows"), nth == 1);
    let is_card = rows == "cards";
    let air = if is_card { 3.0 } else { 1.0 };
    let inner = Room {
        x,
        y: y + air,
        wide,
        high: high - 2.0 * air,
    };
    let round = round_of(look, "Rows", 6.0, ANY);
    let ground = look.color(if is_card { "card" } else { "sheet" });
    let name = if is_selected {
        mark_ink(look, look.color("sheet"))
    } else {
        name_of(look, file, ground)
    };
    let at = y + high / 2.0;
    let is_striped = look.theme.get("stripes").is_some_and(says) && nth % 2 == 0 && !is_card;
    let mut drawn = String::new();
    if is_card {
        let paint = format!("{} {}", filled(ground, 1.0), line_of(look));
        drawn += &boxed(look, "Rows", inner, round, &paint);
    }
    if is_striped {
        let paint = filled(look.color("text"), 0.08);
        drawn += &boxed(look, "Rows", inner, round, &paint);
    }
    if is_selected {
        drawn += &marked(look, "Rows", inner, look.color("sheet"), round);
    }
    if rows == "ruled" {
        drawn += &rule(look, x, y + high, wide);
    }
    drawn += &icon_of(look, file, x + 16.0, at, 20.0);
    drawn += &word(x + 32.0, at, file.name, &name, PLAIN);
    if file.size > 0.0 {
        let color = if is_selected { &name } else { look.color("quiet") };
        drawn += &word(x + wide - 7.0 - file.size, at, file.size, color, 0.5);
    }
    drawn
}

/// A photo and a folder as tiles, one over the other. The folder is selected.
fn tiles_of(look: &Look, room: Room) -> String {
    let each = room.high / 2.0;
    let tile = |file: File, y: f64| tile_of(look, file, Room { y, high: each, ..room });
    [tile(IMAGE, room.y), tile(FOLDER, room.y + each)].concat()
}

fn tile_of(look: &Look, file: File, room: Room) -> String {
    let tiles = look.chosen("tiles");
    let is_print = tiles == "polaroid";
    let is_card = is_print || tiles == "card";
    let is_selected = file == FOLDER;
    let inner = Room {
        x: room.x + 2.0,
        y: room.y + 2.0,
        wide: room.wide - 4.0,
        high: room.high - 4.0,
    };
    let round = if is_print {
        1.5
    } else {
        round_of(look, "Rows", 8.0, ANY)
    };
    let (center, foot) = (room.x + room.wide / 2.0, room.y + 49.0);
    let ground = look.color(if is_card { "card" } else { "sheet" });
    let name = if is_selected {
        mark_ink(look, look.color("sheet"))
    } else {
        name_of(look, file, ground)
    };
    let mut drawn = String::new();
    if is_print {
        drawn += &plate(look, "Rows", inner, round, look.color("card"), &RESTS);
    } else if is_card {
        let (edge, line) = edge_of(look, "Rows", inner, [round; 4]);
        let paint = format!("{} {line}", filled(ground, 1.0));
        drawn += &boxed(look, "Rows", inner, round, &paint);
        drawn += &edge;
    }
    if is_selected {
        drawn += &marked(look, "Rows", inner, look.color("sheet"), round);
    }
    if tiles == "shelf" {
        drawn += &shelf_of(look, room, foot);
    }
    drawn += &if is_selected {
        icon_of(look, file, center, foot - 19.0, 44.0)
    } else {
        let room = Room {
            x: center - 29.0,
            y: foot - 39.0,
            wide: 58.0,
            high: 39.0,
        };
        photo(look, room)
    };
    drawn += &word(center - 17.0, room.y + room.high - 11.0, 34.0, &name, PLAIN);
    drawn
}

/// The board that the pictures of a row stand on, with their feet at `y`.
fn shelf_of(look: &Look, room: Room, y: f64) -> String {
    let Room { x, wide, .. } = room;
    let much = if look.is_dark { 0.42 } else { 0.34 };
    let board = mixed(look.color("sheet"), look.color("text"), much);
    [
        rect(x - 4.0, y - 1.0, wide + 10.0, 4.5, 0.0, &filled(&board, 1.0)),
        rect(x - 4.0, y + 3.5, wide + 10.0, 3.0, 0.0, &filled("#000000", 0.14)),
    ]
    .concat()
}

/// A photo in the colors of the theme: the sun over two hills.
fn photo(look: &Look, room: Room) -> String {
    let Room { x, y, wide, high } = room;
    let accent = middle(look.color("accent"));
    let (far, near) = (
        mixed(&accent, look.color("text"), 0.25),
        mixed(&accent, "#000000", 0.45),
    );
    let foot = y + high;
    let round = if look.chosen("tiles") == "polaroid" {
        0.0
    } else {
        round_of(look, "Controls", 4.0, 8.0)
    };
    let t = js::text;
    let behind = format!(
        "M{} {}l{} -15l{} 17h{}V{}H{}z",
        t(x),
        t(foot - 9.0),
        t(wide * 0.3),
        t(wide * 0.35),
        t(wide * 0.35),
        t(foot),
        t(x)
    );
    let before = format!(
        "M{} {}V{}l{} 1l{} -11l{} 8V{}z",
        t(x),
        t(foot),
        t(foot - 6.0),
        t(wide * 0.42),
        t(wide * 0.3),
        t(wide * 0.28),
        t(foot)
    );
    let line = if look.chosen("lines") == "bold" {
        rect(x, y, wide, high, 0.0, &lined(look.color("line"), 1.5, 1.0))
    } else {
        String::new()
    };
    [
        rect(x, y, wide, high, round, &filled(&mixed(&accent, "#ffffff", 0.62), 1.0)),
        disc(x + wide * 0.68, y + high * 0.36, 5.5, &filled("#ffffff", 0.9)),
        path(&behind, &filled(&far, 0.7)),
        path(&before, &filled(&near, 0.85)),
        line,
    ]
    .concat()
}
