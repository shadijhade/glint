//! What is on the sheet of the window on a poster: the head, a list of files, and the toolbar.

use super::cut::{boxed, way_round};
use super::folders::folder;
use super::frames::frame_round;
use super::head::head_of;
use super::icons::page;
use super::look::{
    ANY, Corners, FLOATS, Look, Room, card, edge_of, filled, ink_of, is_bar_in_rows, lined, n, painted, path, round_of,
};
use super::parts::{bar, mark_ink, marked};
use super::signs::{Sign, THICK, sign};
use super::stickers::stickers_on;
use super::words::{Words, say};
use crate::making::check::ink_on;
use crate::making::color::{READ, readable};
use crate::making::modes::says;
use glint_model::num::{nearest_f64, saturating_usize};

/// What is on a sheet with these corners.
#[must_use]
pub fn files_of(look: &Look, sheet: Room, corners: Corners) -> String {
    let [first, second, third, fourth] = corners;
    let is_top = look.chosen("bar") == "top";
    // It can be over all of the window, under the address.
    let is_away = is_bar_in_rows(look);
    let high = if is_away {
        0.0
    } else if look.chosen("barShape") == "strip" {
        42.0
    } else {
        54.0
    };
    let (over, under) = if is_top { (high, 0.0) } else { (0.0, high) };
    let (top, foot) = (sheet.y + over, sheet.y + sheet.high - under);
    let upper = [first, second, 0.0, 0.0];
    let round = if is_top && !is_away { [0.0; 4] } else { upper };
    let head = head_of(look, Room { y: top, ..sheet }, round);
    let stuck = stickers_on(look, "files", sheet, look.color("sheet"), 1.0);
    let list = Room {
        y: head.foot,
        high: foot - head.foot,
        ..sheet
    };
    let listed = list_of(look, list);
    let tools = if is_away {
        String::new()
    } else {
        let (y, corners) = if is_top {
            (sheet.y, upper)
        } else {
            (foot, [0.0, 0.0, third, fourth])
        };
        toolbar_of(look, Room { y, high, ..sheet }, corners)
    };
    [stuck, head.drawn, listed, tools].concat()
}

// ---------------------------------------------------------------------------------------------- List

/// What is in the folder.
struct File {
    name: &'static str,
    kind: &'static str,
    /// The color and the sign of its kind. A folder has a picture of its own.
    key: &'static str,
    mark: Sign,
    /// How long its date and its size are.
    date: f64,
    size: f64,
}

const fn file(name: &'static str, kind: &'static str, key: &'static str, mark: Sign, date: f64, size: f64) -> File {
    File {
        name,
        kind,
        key,
        mark,
        date,
        size,
    }
}

const FILES: [File; 11] = [
    file("Atlas", "folder", "folder", Sign::New, 84.0, 0.0),
    file("Harbor", "folder", "folder", Sign::New, 70.0, 0.0),
    file("Nimbus", "folder", "folder", Sign::New, 92.0, 0.0),
    file("Bay at dawn.jpg", "image", "blue", Sign::Image, 78.0, 40.0),
    file("Brief.docx", "document", "blue", Sign::Text, 88.0, 30.0),
    file("Budget.xlsx", "sheet", "green", Sign::Grid, 74.0, 44.0),
    file("Intro.mp4", "video", "purple", Sign::Film, 80.0, 36.0),
    file("Mixtape.mp3", "audio", "pink", Sign::Note, 72.0, 30.0),
    file("site.ts", "code", "teal", Sign::Code, 90.0, 38.0),
    file("Sources.zip", "archive", "orange", Sign::Pack, 68.0, 42.0),
    file("Terms.pdf", "pdf", "red", Sign::Text, 82.0, 34.0),
];
/// The one of them that is selected.
const SELECTED: usize = 3;

/// Where the dates begin and where the sizes end.
#[derive(Clone, Copy)]
struct Columns {
    dates: f64,
    sizes: f64,
}

/// The first `count` of `all`. A count below none leaves out as many at the end.
pub(super) fn first_of<Of>(all: &[Of], count: f64) -> &[Of] {
    let count = count.trunc();
    let many = saturating_usize(count.abs()).min(all.len());
    let end = if count < 0.0 { all.len() - many } else { many };
    all.get(..end).unwrap_or(all)
}

/// As many of the files as there is room for, under the names of the columns.
fn list_of(look: &Look, room: Room) -> String {
    let Room { x, y, wide, high } = room;
    let step = match look.chosen("density") {
        "compact" => 29.0,
        "regular" => 33.0,
        "roomy" => 39.0,
        _ => f64::NAN,
    };
    let step = step + if look.chosen("rows") == "cards" { 4.0 } else { 0.0 };
    let columns = Columns {
        dates: x + wide * 0.54,
        sizes: x + wide - 18.0,
    };
    // On a sheet that goes on under the edge of the window, so do the files.
    let goes_on = look.chosen("bar") == "top" && ["open", "joined"].contains(&look.chosen("sheet"));
    let count = (high - 32.0) / step;
    let count = if goes_on { count.ceil() } else { count.floor() };
    let rows = first_of(&FILES, count).iter().enumerate().map(|(nth, file)| {
        let row = Room {
            x: x + 7.0,
            y: y + 32.0 + nearest_f64(nth) * step,
            wide: wide - 14.0,
            high: step,
        };
        row_of(look, file, nth, row, columns)
    });
    let rows: String = rows.collect();
    let line = if look.chosen("lines") == "bold" { 2.0 } else { 1.0 };
    let [text, quiet] = ["text", "quiet"].map(|key| look.color(key));
    [
        bar(x + 15.0, y + 16.0, 40.0, text, 0.6),
        bar(columns.dates, y + 16.0, 56.0, quiet, 0.6),
        bar(columns.sizes - 32.0, y + 16.0, 32.0, quiet, 0.6),
        path(
            &format!("M{} {}H{}", n(x), n(y + 30.5), n(x + wide)),
            &lined(look.color("line"), line, 1.0),
        ),
        rows,
    ]
    .concat()
}

/// One of the files: its picture and its name, its date and its size.
fn row_of(look: &Look, file: &File, nth: usize, row: Room, columns: Columns) -> String {
    let Columns { dates, sizes } = columns;
    let is_selected = nth == SELECTED;
    let ground = look.color(if look.chosen("rows") == "cards" {
        "card"
    } else {
        "sheet"
    });
    let ink = if is_selected {
        mark_ink(look, look.color("sheet"))
    } else {
        readable(look.color(ink_on(&look.seen, ground)), &[ground], READ)
    };
    let faint = if is_selected {
        ink.clone()
    } else {
        readable(look.color("quiet"), &[ground], 3.0)
    };
    let (x, middle) = (row.x + 7.0, row.y + row.high / 2.0);
    let words = Words {
        color: &ink,
        font: look.word("font"),
        ..Words::sized(14.0)
    };
    [
        behind_row(look, nth, row, &ink),
        if file.kind == "folder" {
            folder(look, x, middle - 10.0, 20.0)
        } else {
            page(look, x, middle - 10.0, 20.0, file.kind, file.key, file.mark)
        },
        say(file.name, x + 29.0, middle + 4.9, words),
        bar(dates, middle, file.date, &faint, 0.5),
        if file.size > 0.0 {
            bar(sizes - file.size, middle, file.size, &faint, 0.5)
        } else {
            String::new()
        },
    ]
    .concat()
}

/// What is behind a file: a card, a stripe or a line, and what marks it as selected.
fn behind_row(look: &Look, nth: usize, row: Room, ink: &str) -> String {
    let Room { x, y, wide, high } = row;
    let (is_card, is_selected) = (look.chosen("rows") == "cards", nth == SELECTED);
    let round = round_of(look, "Rows", 6.0, ANY);
    let inner = if is_card {
        Room {
            y: y + 2.0,
            high: high - 4.0,
            ..row
        }
    } else {
        Room {
            y: y + 0.5,
            high: high - 1.0,
            ..row
        }
    };
    let has_stripes = look.theme.get("stripes").is_some_and(says);
    let is_striped = has_stripes && nth % 2 == 1 && !is_card && !is_selected;
    let fill = if is_card {
        format!("{} {}", filled(look.color("card"), 1.0), edge_of(look, 1.0))
    } else {
        filled(ink, 0.04)
    };
    [
        if is_card || is_striped {
            boxed(look, "Rows", inner, round, &fill)
        } else {
            String::new()
        },
        if is_selected {
            marked(look, "Rows", inner, look.color("sheet"), round)
        } else {
            String::new()
        },
        if look.chosen("rows") == "ruled" {
            path(
                &format!("M{} {}H{}", n(x), n(y + high), n(x + wide)),
                &lined(look.color("line"), 1.0, 0.8),
            )
        } else {
            String::new()
        },
    ]
    .concat()
}

// ---------------------------------------------------------------------------------------------- Toolbar

/// The signs on the toolbar. Before those that say so there is a line.
const TOOLS: [(Sign, bool); 7] = [
    (Sign::New, false),
    (Sign::Cut, true),
    (Sign::Copy, false),
    (Sign::Paste, false),
    (Sign::Name, false),
    (Sign::Bin, false),
    (Sign::View, true),
];

/// How much of the toolbar a sign has, with the line before it where there is one.
const fn step_of(is_apart: bool) -> f64 {
    if is_apart { 47.0 } else { 32.0 }
}

/// What the toolbar is filled with.
#[must_use]
pub fn bar_fill_of(look: &Look) -> &str {
    let [toolbar, sheet, panel] = ["toolbar", "sheet", "panel"].map(|key| look.color(key));
    match look.chosen("barFill") {
        "accent" => look.color("accent"),
        "ink" => look.color("text"),
        _ if toolbar != sheet && toolbar != panel => toolbar,
        _ => panel,
    }
}

/// The toolbar in a room as wide as what it is on: a strip of that, an island, or only the signs.
#[must_use]
pub fn toolbar_of(look: &Look, room: Room, corners: Corners) -> String {
    let Room { x, y, wide, high } = room;
    let fill = bar_fill_of(look);
    let across = TOOLS.iter().fold(14.0, |sum, (_, is_apart)| sum + step_of(*is_apart));
    let left = match look.chosen("barAlign") {
        "start" => x + 10.0,
        "end" => x + wide - across - 10.0,
        _ => x + (wide - across) / 2.0,
    };
    let island = Room {
        x: left,
        y: y + high / 2.0 - 20.0,
        wide: across,
        high: 40.0,
    };
    let signs = |ground: &str| tools_of(left + 7.0, y + high / 2.0, &ink_of(look, ground));
    let shape = look.chosen("barShape");
    // The rows under a title bar have its color already.
    if shape == "strip" {
        let strip = if is_bar_in_rows(look) {
            String::new()
        } else {
            strip_of(look, room, corners, fill)
        };
        return [strip, signs(fill)].concat();
    }
    if shape == "flat" && fill == look.color("panel") {
        return signs(look.color("sheet"));
    }
    let round = round_of(look, "Bar", 10.0, 20.0);
    let paint = painted(look, fill, 1.0);
    let drawn = if shape == "flat" {
        boxed(look, "Bar", island, round, &paint)
    } else {
        card(look, "Bar", island, round, &paint, &FLOATS)
    };
    [drawn, signs(fill)].concat()
}

/// A strip from one side of the sheet to the other, with a line at the side of the files.
fn strip_of(look: &Look, room: Room, corners: Corners, fill: &str) -> String {
    let ground = path(&way_round(look, "Bar", room, corners), &painted(look, fill, 1.0));
    if let Some(frame) = frame_round(look, "Bar", room) {
        return [ground, frame].concat();
    }
    let edge = edge_of(look, 1.0);
    let y = if look.chosen("bar") == "top" {
        room.y + room.high
    } else {
        room.y
    };
    let line = if edge.is_empty() {
        String::new()
    } else {
        path(&format!("M{} {}H{}", n(room.x), n(y), n(room.x + room.wide)), &edge)
    };
    [ground, line].concat()
}

/// The signs from `x` on, with their middle on the line `y`.
fn tools_of(x: f64, y: f64, ink: &str) -> String {
    let mut at = x;
    let signs = TOOLS.map(|(name, is_apart)| {
        let line = if is_apart {
            path(&format!("M{} {}v20", n(at + 7.5), n(y - 10.0)), &lined(ink, 1.0, 0.25))
        } else {
            String::new()
        };
        at += step_of(is_apart);
        let much = if matches!(name, Sign::New | Sign::View) {
            1.0
        } else {
            0.72
        };
        [line, sign(name, at - 16.0, y, 18.0, ink, much, THICK)].concat()
    });
    signs.concat()
}
