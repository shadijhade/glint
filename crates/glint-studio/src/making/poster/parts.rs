//! What the parts of the window on a poster have in common: its measures, its small words, its tabs, and what marks a
//! thing as selected.

use super::carved::{has_numbers, line_at_tab, tab_shape};
use super::cut::{Shape, shape_of, shaped};
use super::folders::folder;
use super::frames::frame_round;
use super::icons::place;
use super::look::{Look, Room, filled, ink_of, lined, lit, n, painted, path, rect, round_of, selection_of};
use super::signs::{Sign, THICK, sign};
use super::words::{Words, say};
use crate::making::color::middle;

/// How high the title bar is.
pub const TITLE: f64 = 46.0;
/// How wide the sidebar is.
pub const RAIL: f64 = 206.0;

/// How round the window is.
#[must_use]
pub fn window_round(look: &Look) -> f64 {
    round_of(look, "Sheet", 9.0, 12.0)
}

/// The name of the folder that is open. It is written wherever the window has it.
pub const NAME: &str = "Studio";

/// A word that is too small to be read, with its middle on the line `y`.
#[must_use]
pub fn bar(x: f64, y: f64, wide: f64, color: &str, much: f64) -> String {
    rect(x, y - 3.5, wide, 7.0, 3.5, &filled(color, much))
}

/// The name of the open folder in the title bar or on its tab, with its middle on the line `y`.
#[must_use]
pub fn named(look: &Look, x: f64, y: f64, color: &str) -> String {
    let words = Words {
        color,
        font: look.word("font"),
        weight: 600.0,
        ..Words::sized(13.5)
    };
    say(NAME, x, y + 4.7, words)
}

/// What is on the tab of the open folder, which begins at `x`.
#[must_use]
pub fn tab_in(look: &Look, x: f64, y: f64, wide: f64, color: &str) -> String {
    [
        folder(look, x + 10.0, y - 9.0, 18.0),
        named(look, x + 36.0, y, color),
        sign(Sign::Close, x + wide - 16.0, y, 12.0, color, 0.6, THICK),
    ]
    .concat()
}

/// What is on a tab that isn't open.
#[must_use]
pub fn tab_beside(look: &Look, x: f64, y: f64, ground: &str) -> String {
    [
        place(
            look,
            x + 11.0,
            y - 8.0,
            16.0,
            ("downloads", "green", Sign::Down),
            ground,
        ),
        bar(x + 36.0, y, 60.0, &ink_of(look, ground), 0.42),
    ]
    .concat()
}

/// The color of what is written on something that is selected, on this ground.
#[must_use]
pub fn mark_ink(look: &Look, ground: &str) -> String {
    let marks = look.chosen("marks");
    let is_bare = ["outline", "brackets", "frame"].contains(&marks);
    if is_bare || (marks != "solid" && ground != look.color("sheet")) {
        return ink_of(look, ground);
    }
    ink_of(look, &selection_of(look))
}

/// What marks a room of a `part` as selected: its fill, a line round it or one at its start, ticks at its corners, a light
/// behind it, or the theme's own frame.
#[must_use]
pub fn marked(look: &Look, part: &str, room: Room, ground: &str, round: f64) -> String {
    marked_in(look, shape_of(look, part, room, round), room, ground)
}

/// What marks the open tab, in the shape that the look has its tabs in. They stand side by side, as `is_across` says, or
/// one under the other.
#[must_use]
pub fn marked_tab(look: &Look, room: Room, ground: &str, round: f64, is_across: bool) -> String {
    if has_numbers(look) {
        return line_at_tab(room, is_across, &middle(look.color("accent")));
    }
    marked_in(look, tab_shape(look, room, round, is_across), room, ground)
}

/// The same for a room with these corners.
#[must_use]
pub fn marked_in(look: &Look, shape: Shape, room: Room, ground: &str) -> String {
    let Room { x, y, wide, high } = room;
    let marks = look.chosen("marks");
    let accent = middle(look.color("accent"));
    let frame = (marks == "frame").then(|| frame_round(look, "Selected", room));
    match (marks, frame) {
        // A theme that has no such frame has an outline there.
        ("outline", _) | (_, Some(None)) => {
            let line = lined(&accent, 1.5, 1.0);
            let inner = Room {
                x: x + 0.75,
                y: y + 0.75,
                wide: wide - 1.5,
                high: high - 1.5,
            };
            return shaped(inner, shape, &line);
        }
        (_, Some(Some(frame))) => return frame,
        ("brackets", _) => return ticks_at(room, shape.corners[0], &accent),
        _ => {}
    }
    let is_beside = ground != look.color("sheet") && marks != "solid";
    let much = if marks == "line" { 0.55 } else { 1.0 };
    let fill = if is_beside {
        filled(&ink_of(look, ground), 0.1)
    } else {
        painted(look, &selection_of(look), much)
    };
    let line = if marks == "line" {
        rect(x, y + high * 0.18, 3.0, high * 0.64, 1.5, &filled(&accent, 1.0))
    } else {
        String::new()
    };
    let light = if marks == "glow" {
        light_at(look, room, shape.corners[0], &accent)
    } else {
        String::new()
    };
    [light, shaped(room, shape, &fill), line].concat()
}

/// How long a tick is, as a share of the shorter side of what it is at, and at the least and at the most.
const TICK: (f64, f64, f64) = (0.28, 5.0, 12.0);
/// How thick its line is.
const LINE: f64 = 1.5;

/// Ticks at the corners of a room, as in a viewfinder. There are none where they would meet.
#[must_use]
pub fn ticks_at(room: Room, round: f64, color: &str) -> String {
    let Room { x, y, wide, high } = room;
    let (share, least, most) = TICK;
    let short = wide.min(high);
    if short < 2.0 * least {
        return String::new();
    }
    let round = round.min(short / 2.0).max(0.0);
    let long = (short * share).clamp(least, most).max(round + 2.0);
    let inset = LINE / 2.0;
    let [left, top, right, bottom] = [x + inset, y + inset, x + wide - inset, y + high - inset];
    // From the end of one arm round the corner to the end of the other: which way is in.
    let ways = [
        (left, top, 1.0, 1.0),
        (right, top, -1.0, 1.0),
        (right, bottom, -1.0, -1.0),
        (left, bottom, 1.0, -1.0),
    ];
    let ways = ways.map(|(x, y, across, down)| {
        format!(
            "M{0} {1}V{2}Q{0} {3} {4} {3}H{5}",
            n(x),
            n(y + down * long),
            n(y + down * round),
            n(y),
            n(x + across * round),
            n(x + across * long),
        )
    });
    path(&ways.concat(), &lined(color, LINE, 1.0))
}

/// A soft light in a color behind a room. It is seen through what is in that.
#[must_use]
pub fn light_at(look: &Look, room: Room, round: f64, color: &str) -> String {
    let Room { x, y, wide, high } = room;
    let one = |(soft, much): (f64, f64)| {
        // The softer it is, the rounder are its corners.
        let round = round.max(soft * 2.2).min(wide / 2.0).min(high / 2.0).floor();
        let (across, down) = (wide - round * 2.0, high - round * 2.0);
        let around = lit(look, room, round, soft, much, color);
        let middle = rect(x + round, y + round, across, down, 0.0, &filled(color, much));
        let is_there = across > 0.0 && down > 0.0;
        [around, if is_there { middle } else { String::new() }].concat()
    };
    [(7.0, 0.34), (2.0, 0.5)].map(one).concat()
}
