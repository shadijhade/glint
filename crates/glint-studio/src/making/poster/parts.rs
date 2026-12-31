//! What the parts of the window on a poster have in common: its measures, its small words, its tabs, and what marks a
//! thing as selected.

use super::folders::folder;
use super::icons::place;
use super::look::{Look, Room, filled, ink_of, lined, painted, rect, round_of, selection_of};
use super::signs::{Sign, THICK, sign};
use super::words::{Words, say};
use crate::making::color::middle;

/// How high the title bar is.
pub const TITLE: f64 = 46.0;
/// How wide the sidebar is.
pub const RAIL: f64 = 206.0;
/// How far islands are from each other.
pub const GAP: f64 = 8.0;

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
    if marks == "outline" || (marks != "solid" && ground != look.color("sheet")) {
        return ink_of(look, ground);
    }
    ink_of(look, &selection_of(look))
}

/// What marks a room as selected: its fill, a line round it, or one at its start.
#[must_use]
pub fn marked(look: &Look, room: Room, ground: &str, round: f64) -> String {
    let Room { x, y, wide, high } = room;
    let marks = look.chosen("marks");
    let accent = middle(look.color("accent"));
    if marks == "outline" {
        let line = lined(&accent, 1.5, 1.0);
        return rect(x + 0.75, y + 0.75, wide - 1.5, high - 1.5, round, &line);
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
    [rect(x, y, wide, high, round, &fill), line].concat()
}
