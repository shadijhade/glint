//! The toolbar from close by: an island, a strip or only its signs, in a row of its own over the files or under them.

use super::near::{HIGH, WIDE, below, plate, rule, upright, word};
use super::near_rows::rows_of;
use crate::making::poster::cut::{boxed, way_round};
use crate::making::poster::frames::frame_round;
use crate::making::poster::look::{Corners, FLOATS, Look, RESTS, Room, ink_of, painted, path, rect, round_of};
use crate::making::poster::signs::{Sign, sign};

/// The signs on it, and how long the word next to each is where it has one.
const TOOLS: [(Sign, f64); 5] = [
    (Sign::New, 24.0),
    (Sign::Cut, 0.0),
    (Sign::Copy, 0.0),
    (Sign::Bin, 0.0),
    (Sign::View, 18.0),
];

/// How much room a sign has.
const STEP: f64 = 18.0;

/// How high the toolbar's row is.
pub const ROW: f64 = 30.0;

/// How much air there is in it over and under an island.
const AIR: f64 = 3.0;

/// How much larger the toolbar is alone than in a window.
const TIMES: f64 = 1.35;

/// The files with the toolbar, as wide as the picture.
#[must_use]
pub fn toolbar_near(look: &Look) -> String {
    let is_card = look.chosen("sheet") == "islands";
    let inset = if is_card { 7.0 } else { 0.0 };
    let room = Room {
        x: inset,
        y: 0.0,
        wide: WIDE - 2.0 * inset,
        high: HIGH,
    };
    let Shared { files, bar } = shared(look, room, TIMES);
    let round = if is_card {
        round_of(look, "Sheet", 10.0, 20.0)
    } else {
        0.0
    };
    // The card goes on beyond the picture where the toolbar isn't.
    let up = if look.chosen("bar") == "top" { 0.0 } else { 20.0 };
    let card = Room {
        y: files.y - up,
        high: files.high + 20.0,
        ..files
    };
    [
        rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(look, under_of(look), 1.0)),
        if is_card {
            plate(look, "Sheet", card, round, look.color("sheet"), &RESTS)
        } else {
            String::new()
        },
        rows_of(look, below(files, 3.0)),
        toolbar_of(look, bar, Some([round; 4]), TIMES),
    ]
    .concat()
}

/// The color in the first corner of the files with the toolbar.
#[must_use]
pub fn toolbar_corner(look: &Look) -> String {
    let is_strip = look.chosen("bar") == "top" && look.chosen("barShape") == "strip";
    let corner = if is_strip { ground_of(look) } else { under_of(look) };
    corner.to_owned()
}

/// What the toolbar is on: the sheet, or the window where the parts lie on it as cards or where there is no sheet.
fn under_of(look: &Look) -> &str {
    look.color(match look.chosen("sheet") {
        "islands" | "open" => "window",
        _ => "sheet",
    })
}

/// What is behind its signs. A flat one has a ground of its own only where a color is chosen for it.
#[must_use]
pub fn ground_of(look: &Look) -> &str {
    match look.chosen("barFill") {
        "accent" => return look.color("accent"),
        "ink" => return look.color("text"),
        _ => {}
    }
    if look.chosen("barShape") == "flat" {
        return under_of(look);
    }
    let own = look.color("toolbar");
    if own == look.color("sheet") {
        look.color("panel")
    } else {
        own
    }
}

/// How the files and the toolbar have a room together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shared {
    /// Where the files are.
    pub files: Room,
    /// Where the toolbar is.
    pub bar: Room,
}

/// How the files and the toolbar share a `room`. The toolbar is `times` as high as in a window.
#[must_use]
pub fn shared(look: &Look, room: Room, times: f64) -> Shared {
    let high = ROW * times;
    let rest = Room {
        high: room.high - high,
        ..room
    };
    if look.chosen("bar") == "top" {
        Shared {
            bar: Room { high, ..room },
            files: Room {
                y: room.y + high,
                ..rest
            },
        }
    } else {
        Shared {
            bar: Room {
                y: room.y + rest.high,
                high,
                ..room
            },
            files: rest,
        }
    }
}

/// The toolbar in its row. `corners` are those of what the files are on, which a strip has where it is at that end.
/// Without them a strip is only its signs: its ground is there already.
#[must_use]
pub fn toolbar_of(look: &Look, row: Room, corners: Option<Corners>, times: f64) -> String {
    let ground = ground_of(look);
    let room = Room {
        y: row.y + AIR * times,
        high: row.high - 2.0 * AIR * times,
        ..row
    };
    let has_words = look.chosen("barWords") != "icons" && room.wide > 200.0;
    let wide = TOOLS.iter().fold(8.0 * times, |sum, (_, long)| {
        let said = if has_words && *long > 0.0 { long + 6.0 } else { 0.0 };
        sum + (STEP + said) * times
    });
    let x = match look.chosen("barAlign") {
        "start" => room.x + 7.0,
        "end" => room.x + room.wide - wide - 7.0,
        _ => room.x + (room.wide - wide) / 2.0,
    };
    let island = Room { x, wide, ..room };
    let signs = tools_of(look, island, ground, has_words, times);
    let paint = painted(look, ground, 1.0);
    let is_top = look.chosen("bar") == "top";
    match look.chosen("barShape") {
        "strip" => {
            let Some(corners) = corners else { return signs };
            if look.chosen("sheet") == "islands" {
                return [plate(look, "Bar", room, corners[0], ground, &RESTS), signs].concat();
            }
            let line = rule(look, row.x, if is_top { row.y + row.high } else { row.y }, row.wide);
            let [first, second, third, last] = corners;
            let own = if is_top {
                [first, second, 0.0, 0.0]
            } else {
                [0.0, 0.0, third, last]
            };
            let line = frame_round(look, "Bar", row).unwrap_or(line);
            [path(&way_round(look, "Bar", row, own), &paint), line, signs].concat()
        }
        "flat" if ground == under_of(look) => signs,
        "flat" => {
            let round = round_of(look, "Bar", 9.0, 14.0);
            [boxed(look, "Bar", island, round, &paint), signs].concat()
        }
        _ => {
            let round = round_of(look, "Bar", 9.0, 14.0) * times;
            [plate(look, "Bar", island, round, ground, &FLOATS), signs].concat()
        }
    }
}

/// The signs from left to right, with their words where there is room for them.
fn tools_of(look: &Look, room: Room, ground: &str, has_words: bool, times: f64) -> String {
    let ink = ink_of(look, ground);
    let y = room.y + room.high / 2.0;
    let mut x = room.x + 4.0 * times;
    let mut drawn = String::new();
    for (name, long) in TOOLS {
        let middle = x + (STEP / 2.0) * times;
        drawn += &upright(middle, sign(name, middle, y, 12.5 * times, &ink, 0.95, 2.2));
        x += STEP * times;
        if has_words && long > 0.0 {
            drawn += &word(x, y, long * times, &ink, 0.6);
            x += (long + 6.0) * times;
        }
    }
    drawn
}
