//! The few shapes that the parts of a window are made of: what is filled with a paint, the lines on it, and its shadow.

use super::frames::frame_at;
use super::tones::{Paint, Tone};
use crate::making::poster::cut::{Line, Shape, is_plain, ruled, shape_of, shaped};
use crate::making::poster::look::{Look, Over, Room, filled, lined, painted, rect};
use crate::making::poster::parts::{light_at, ticks_at};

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

/// A line just inside the edge of a `part`, as thick as most are where the look has no wider ones there.
#[must_use]
pub fn line_round(look: &Look, part: &str, room: Room, round: f64, paint: &Paint) -> String {
    let (color, much) = paint;
    if *much <= 0.0 {
        return String::new();
    }
    if is_plain(look, part, room.wide.min(room.high), round) {
        return outlined(shape_of(look, part, room, round), room, paint, 1.0);
    }
    let line = Line {
        color,
        much: *much,
        wide: 1.0,
    };
    ruled(look, part, room, [round; 4], line)
}

/// A line just inside the edge of a room with these corners, so `thick`.
fn outlined(shape: Shape, room: Room, (color, much): &Paint, thick: f64) -> String {
    let by = thick / 2.0;
    let inner = Room {
        x: room.x + by,
        y: room.y + by,
        wide: room.wide - thick,
        high: room.high - thick,
    };
    let corners = shape.corners.map(|round| (round - by).max(0.0));
    shaped(inner, Shape { corners, ..shape }, &lined(color, thick, *much))
}

/// What marks a room as the one that is chosen: its fill alone, an outline, a line at its edge, which is the foot of a
/// tab, ticks at its corners, a light behind it, or the theme's own frame. It is on something in the colors of `tone`,
/// and `mark` has those of what is marked with a whole color. A `part` can have corners of its own.
#[must_use]
pub fn marked_at(
    look: &Look,
    part: &str,
    room: Room,
    [tone, mark]: [&Tone; 2],
    paint: &Paint,
    round: f64,
    is_tab: bool,
) -> String {
    let shape = shape_of(look, part, room, round);
    marked_in(look, shape, room, [tone, mark], paint, is_tab)
}

/// The same for something with these corners.
#[must_use]
pub fn marked_in(
    look: &Look,
    shape: Shape,
    room: Room,
    [tone, mark]: [&Tone; 2],
    paint: &Paint,
    is_tab: bool,
) -> String {
    let Room { x, y, wide, high } = room;
    let round = shape.corners[0];
    let marks = look.chosen("marks");
    let outline = || outlined(shape, room, &(tone.accent.clone(), 1.0), 1.25);
    match marks {
        "solid" => return shaped(room, shape, &painted(look, &mark.fill, 1.0)),
        "outline" => return outline(),
        "brackets" => return ticks_at(room, round, &tone.accent),
        // A theme that has no such frame has an outline there.
        "frame" => return frame_at(look, tone, "selected", room).unwrap_or_else(outline),
        "glow" => {
            let fill = shaped(room, shape, &fill_with(paint));
            return [light_at(look, room, round, &tone.accent), fill].concat();
        }
        _ => {}
    }
    let is_line = marks == "line";
    let much = paint.1 * if is_line { 0.55 } else { 1.0 };
    let fill = shaped(room, shape, &filled(&paint.0, much));
    let accent = filled(&tone.accent, 1.0);
    if !is_line {
        fill
    } else if is_tab {
        [fill, rect(x + 10.0, y + high - 3.0, wide - 20.0, 3.0, 1.5, &accent)].concat()
    } else {
        [fill, rect(x, y + high * 0.2, 3.0, high * 0.6, 1.5, &accent)].concat()
    }
}
