//! Parts of Glint's window from close by, in the look of a theme. In a small window of all of Glint they would be too
//! small to be told apart.

use crate::making::color::{contrast, middle, mixed};
use crate::making::js;
use crate::making::modes::of;
use crate::making::poster::cut::{Line, boxed, is_plain, ruled};
use crate::making::poster::folders::folder;
use crate::making::poster::frames::frame_round;
use crate::making::poster::look::{
    Corners, Look, Over, Room, filled, look_of, n, painted, path, rect, shadow, stroked,
};
use crate::making::theme::{Seen, Theme, palette_of};
use crate::sdk::now::app;
use std::rc::Rc;

/// How wide such a drawing is. It has the shape that a small window has.
pub const WIDE: f64 = 240.0;

/// How high it is.
pub const HIGH: f64 = 150.0;

/// How much of the text's color there is in a line, by how plain the lines of a theme are, and how wide that is.
fn lines_of(look: &Look) -> (f64, f64) {
    match look.chosen("lines") {
        "none" => (0.0, 0.0),
        "clear" => (0.34, 1.6),
        "bold" => (0.92, 2.6),
        _ => (0.18, 1.4),
    }
}

/// The look of `theme`, whose colors are `seen` that way, to be drawn from close by.
#[must_use]
pub fn look_at(theme: &Theme, seen: &Seen) -> Look {
    let look = look_of(theme, seen);
    let own = palette_of(theme, look.is_dark);
    let (sheet, chosen) = (of(seen, "sheet"), middle(of(seen, "selection")));
    let line = own.get("line").cloned();
    let line = line.unwrap_or_else(|| mixed(sheet, of(seen, "text"), lines_of(&look).0));
    let selection = if look.chosen("marks") == "solid" {
        of(seen, "selection").to_owned()
    } else {
        let is_own = !of(&own, "selection").is_empty();
        mixed(sheet, &chosen, if is_own { most_of(&chosen, seen) } else { 0.22 })
    };
    // Colors that are softer in the theme are so already.
    let softer = match look.chosen("tones") {
        "pastel" | "muted" => look.with("tones", "kinds"),
        _ => look,
    };
    Look {
        seen: Rc::new(seen.clone().with("line", line).with("selection", selection)),
        ..softer
    }
}

/// How much of `color` there can be on the sheet for the text on it to be read.
fn most_of(color: &str, seen: &Seen) -> f64 {
    let mut steps = (0..20_u32).map(|at| 1.0 - f64::from(at) / 20.0);
    let reads = |much: &f64| contrast(&mixed(of(seen, "sheet"), color, *much), of(seen, "text")) >= 4.5;
    steps.find(reads).unwrap_or(0.12)
}

/// What a line of the theme is drawn with, or nothing where it has none.
#[must_use]
pub fn line_of(look: &Look) -> String {
    let (_, wide) = lines_of(look);
    if wide > 0.0 {
        stroked(look.color("line"), wide, 1.0)
    } else {
        String::new()
    }
}

/// The edge of a `part` with these corners: the look's own frame, or a line in the style of its lines. It is what is
/// drawn over the ground of it, and what a line is that the ground has itself.
#[must_use]
pub fn edge_of(look: &Look, part: &str, room: Room, corners: Corners) -> (String, String) {
    if let Some(frame) = frame_round(look, part, room) {
        return (frame, String::new());
    }
    let roundest = corners.into_iter().fold(0.0, f64::max);
    if is_plain(look, part, room.wide.min(room.high), roundest) {
        return (String::new(), line_of(look));
    }
    let line = Line {
        color: look.color("line"),
        much: 1.0,
        wide: lines_of(look).1,
    };
    (ruled(look, part, room, corners, line), String::new())
}

/// A `part` that lies on another, or floats over it: its shadow, its ground and its edge.
#[must_use]
pub fn plate(look: &Look, part: &str, room: Room, round: f64, fill: &str, over: &Over) -> String {
    let (edge, line) = edge_of(look, part, room, [round; 4]);
    let paint = format!("{} {line}", painted(look, fill, 1.0));
    [
        shadow(look, room, round, over),
        boxed(look, part, room, round, &paint),
        edge,
    ]
    .concat()
}

/// A line from left to right.
#[must_use]
pub fn rule(look: &Look, x: f64, y: f64, wide: f64) -> String {
    let line = line_of(look);
    if line.is_empty() {
        line
    } else {
        path(&format!("M{} {}h{}", n(x), n(y), n(wide)), &line)
    }
}

/// `room` without the first `high` of it.
#[must_use]
pub fn below(room: Room, high: f64) -> Room {
    Room {
        y: room.y + high,
        high: room.high - high,
        ..room
    }
}

/// A word that is too small to be read, with its middle on the line `y`. `much` is how plain it is.
#[must_use]
pub fn word(x: f64, y: f64, wide: f64, color: &str, much: f64) -> String {
    rect(x, y - 3.25, wide, 6.5, 3.25, &filled(color, much))
}

/// How plain a word is that nothing else is said about.
pub const PLAIN: f64 = 0.85;

/// `drawn`, whose middle is at `x`, so that it isn't turned round with the picture where one reads from the right.
#[must_use]
pub fn upright(x: f64, drawn: String) -> String {
    if app().is_right_to_left {
        format!(r#"<g transform="translate({} 0) scale(-1 1)">{drawn}</g>"#, n(2.0 * x))
    } else {
        drawn
    }
}

/// A folder with its first corner at (x, y).
#[must_use]
pub fn folder_at(look: &Look, x: f64, y: f64, size: f64) -> String {
    upright(x + size / 2.0, folder(look, x, y, size))
}

/// `drawn` as an SVG.
#[must_use]
pub fn as_svg(look: &Look, drawn: &str) -> String {
    sized_svg(look, [WIDE, HIGH], drawn)
}

/// The same with this width and this height.
#[must_use]
pub fn sized_svg(look: &Look, size: [f64; 2], drawn: &str) -> String {
    let [wide, high] = size.map(js::text);
    format!(
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" width="{}" height="{}">"#,
            "<defs>{}</defs>{}</svg>"
        ),
        wide,
        high,
        wide,
        high,
        look.defs.all(),
        drawn
    )
}
