//! The few shapes that the parts of a window are made of: what is filled with a paint, the lines on it, and its shadow.

use super::frames::{frame_at, light_at, ticks_at};
use super::tones::{Paint, Tone};
use crate::making::poster::look::{Corners, Look, Over, Room, card, cornered, filled, lined, n, painted, rect};

/// How dark the shadow of what lies on the window is, in the light and in the dark.
pub const LIES: Over = Over {
    soft: [0.09, 0.4, 1.5, 2.4],
    deep: [0.2, 0.58, 6.0, 8.0],
    hard: 2.0,
};
/// How dark that of what floats over it is.
pub const FLOATS: Over = Over {
    soft: [0.11, 0.44, 2.0, 3.4],
    deep: [0.24, 0.62, 7.0, 9.0],
    hard: 2.0,
};

/// What a shape is filled with.
#[must_use]
pub fn fill_with((color, much): &Paint) -> String {
    filled(color, *much)
}

/// A line of this paint, along something or down it.
#[must_use]
pub fn line_at(x: f64, y: f64, wide: f64, high: f64, paint: &Paint) -> String {
    if paint.1 > 0.0 {
        rect(x, y, wide, high, 0.0, &fill_with(paint))
    } else {
        String::new()
    }
}

/// A line just inside the edge of a room, as thick as most are.
#[must_use]
pub fn line_round(room: Room, round: f64, paint: &Paint) -> String {
    thick_round(room, round, paint, 1.0)
}

/// A line just inside the edge of a room, so `thick`.
fn thick_round(room: Room, round: f64, (color, much): &Paint, thick: f64) -> String {
    if *much <= 0.0 {
        return String::new();
    }
    let Room { x, y, wide, high } = room;
    let by = thick / 2.0;
    let line = lined(color, thick, *much);
    rect(x + by, y + by, wide - thick, high - thick, (round - by).max(0.0), &line)
}

/// A card without the edge that a poster's has: its shadow, as this theme has them, and its fill.
#[must_use]
pub fn lain(look: &Look, room: Room, round: f64, paint: &str, over: &Over) -> String {
    card(&look.with("lines", "none"), room, round, paint, over)
}

/// The way up one side of a tab that stands on `y`, over it and down again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tab {
    /// Its left side.
    pub x: f64,
    /// Its right side.
    pub right: f64,
    /// Its head.
    pub y: f64,
    /// How round it is there.
    pub round: f64,
}

/// The way round a sheet, and round the tab that is a part of it, whose edge bends into the sheet's at its foot.
#[must_use]
pub fn sheet_way(room: Room, corners: Corners, tab: Option<Tab>) -> String {
    let Some(tab) = tab else { return cornered(room, corners) };
    let [first, second, third, fourth] = corners;
    let Room { x, y, wide, high } = room;
    let arc = |round: f64, across: f64, down: f64, turns: u8| {
        if round > 0.0 {
            format!("a{0} {0} 0 0 {turns} {1} {2}", n(round), n(across), n(down))
        } else {
            String::new()
        }
    };
    let round = tab.round;
    let foot = (round * 0.75 - 0.5).max(0.0);
    [
        format!("M{} {}", n(x), n(y + first)),
        arc(first, first, -first, 1),
        format!("H{}", n(tab.x - foot)),
        arc(foot, foot, -foot, 0),
        format!("V{}", n(tab.y + round)),
        arc(round, round, -round, 1),
        format!("H{}", n(tab.right - round)),
        arc(round, round, round, 1),
        format!("V{}", n(y - foot)),
        arc(foot, foot, foot, 0),
        format!("H{}", n(x + wide - second)),
        arc(second, second, second, 1),
        format!("V{}", n(y + high - third)),
        arc(third, -third, third, 1),
        format!("H{}", n(x + fourth)),
        arc(fourth, -fourth, -fourth, 1),
        "Z".to_owned(),
    ]
    .concat()
}

/// What marks a room as the one that is chosen: its fill alone, an outline, a line at its edge, which is the foot of a
/// tab, ticks at its corners, a light behind it, or the theme's own frame. It is on a part in the colors of `tone`, and
/// `mark` has those of what is marked with a whole color.
#[must_use]
pub fn marked_at(look: &Look, room: Room, [tone, mark]: [&Tone; 2], paint: &Paint, round: f64, is_tab: bool) -> String {
    let Room { x, y, wide, high } = room;
    let marks = look.chosen("marks");
    let outline = || thick_round(room, round, &(tone.accent.clone(), 1.0), 1.25);
    match marks {
        "solid" => return rect(x, y, wide, high, round, &painted(look, &mark.fill, 1.0)),
        "outline" => return outline(),
        "brackets" => return ticks_at(room, round, &tone.accent),
        // A theme that has no such frame has an outline there.
        "frame" => return frame_at(look, tone, "selected", room).unwrap_or_else(outline),
        "glow" => {
            let fill = rect(x, y, wide, high, round, &fill_with(paint));
            return [light_at(look, room, round, &tone.accent), fill].concat();
        }
        _ => {}
    }
    let is_line = marks == "line";
    let much = paint.1 * if is_line { 0.55 } else { 1.0 };
    let fill = rect(x, y, wide, high, round, &filled(&paint.0, much));
    let accent = filled(&tone.accent, 1.0);
    if !is_line {
        fill
    } else if is_tab {
        [fill, rect(x + 10.0, y + high - 3.0, wide - 20.0, 3.0, 1.5, &accent)].concat()
    } else {
        [fill, rect(x, y + high * 0.2, 3.0, high * 0.6, 1.5, &accent)].concat()
    }
}
