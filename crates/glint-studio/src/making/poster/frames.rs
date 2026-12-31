//! A theme's own frame round a room of any size. Its corners are as large as they were drawn, and its edges and its middle
//! are drawn out to what is left between them, or there as often as they have room.

use super::drawings::{Use, drawing_for, placed};
use super::look::{Look, Room, n};
use crate::making::color::middle;
use crate::making::js;
use glint_model::style::{Drawing, Slice};
use std::fmt::Write as _;

/// The most times that an edge or the middle is there along a side.
const MOST_ALONG: f64 = 32.0;

/// Something of a drawing along one of its sides, and where that goes in the room.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Strip {
    /// Where it begins in the drawing, and how long it is there.
    from: [f64; 2],
    /// Where it begins in the room, and how long it is there.
    to: [f64; 2],
}

/// How much of a side is outside of the middle: before it, and after it.
type Ends = [f64; 2];

/// How much smaller the corners have to be for two of them to have room along a side.
fn fits([before, after]: Ends, along: f64) -> f64 {
    let both = before + after;
    if both > along && both > 0.0 { along / both } else { 1.0 }
}

/// The theme's own frame for a `part` of a small window, round that. `None` where it has none. An island beside the sheet
/// has the one for cards, and "Selected" is what is marked.
#[must_use]
pub fn frame_round(look: &Look, part: &str, room: Room) -> Option<String> {
    let name = match part {
        "Sheet" => "frame-sheet",
        "Rows" | "Island" => "frame-card",
        "Bar" => "frame-bar",
        "Controls" => "frame-field",
        "Panels" => "frame-panel",
        "Button" => "frame-button",
        "Head" => "frame-head",
        "Selected" => "frame-selected",
        _ => return None,
    };
    let own = drawing_for(look, name).filter(|own| !own.is_empty())?;
    let used = Use {
        name,
        color: &middle(look.color("accent")),
        ..Use::default()
    };
    Some(framed(look, own, room, used))
}

/// What goes where along one side of a room that is so `long`, of a drawing that is as long as `own`. The corners are
/// `less` times as large as they were drawn.
fn strips(own: f64, long: f64, ends: Ends, less: f64, is_repeated: bool) -> Vec<Strip> {
    let [before, after] = ends;
    let [first, last] = ends.map(|end| js::round(end * less));
    let (inside, left) = (own - before - after, long - first - last);
    let mut all = vec![Strip {
        from: [0.0, before],
        to: [0.0, first],
    }];
    let many = if is_repeated && inside > 0.0 {
        (left / inside).ceil().clamp(1.0, MOST_ALONG)
    } else {
        1.0
    };
    // Where it is there as often as it can be and there is still more room, each is drawn out a little.
    let each = if is_repeated && many < MOST_ALONG {
        inside
    } else {
        left / many
    };
    let mut nth = 0.0;
    while nth < many {
        let begins = nth * each;
        // The last one ends where the corner begins.
        let seen = each.min(left - begins);
        all.push(Strip {
            from: [before, if each > 0.0 { inside * seen / each } else { 0.0 }],
            to: [first + begins, seen],
        });
        nth += 1.0;
    }
    all.push(Strip {
        from: [own - after, after],
        to: [long - last, last],
    });
    all.retain(|strip| strip.from[1] > 0.0 && strip.to[1] > 0.0);
    all
}

/// The `drawing` as a frame round `room`, in the colors of the theme. `used` has the name of it and what it calls its own
/// color.
#[must_use]
pub fn framed(look: &Look, drawing: &str, room: Room, used: Use) -> String {
    let Ok(read) = Drawing::read(drawing) else {
        return String::new();
    };
    let (wide, high) = read.sides();
    let (wide, high) = (f64::from(wide), f64::from(high));
    let whole = Room {
        x: 0.0,
        y: 0.0,
        wide,
        high,
    };
    let whole = placed(look, drawing, whole, used);
    // A slice is kept in shares of the drawing. Here it is where it was drawn, to a hundredth.
    let share = |part: u16, side: f64| js::round(f64::from(part) * side / 100.0) / 100.0;
    // All of a drawing that says nothing of a middle is one.
    let (across, down, is_repeated) = match read.slice() {
        Some(Slice {
            start,
            top,
            end,
            bottom,
            tiles,
        }) => (
            [share(start, wide), share(end, wide)],
            [share(top, high), share(bottom, high)],
            tiles,
        ),
        None => ([0.0; 2], [0.0; 2], false),
    };
    let less = fits(across, room.wide).min(fits(down, room.high));
    let mut all = String::new();
    for row in strips(high, room.high, down, less, is_repeated) {
        for column in strips(wide, room.wide, across, less, is_repeated) {
            let ([left, from_wide], [x, to_wide]) = (column.from, column.to);
            let ([top, from_high], [y, to_high]) = (row.from, row.to);
            let _ = write!(
                all,
                concat!(
                    r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="{} {} {} {}" "#,
                    r#"preserveAspectRatio="none">{}</svg>"#
                ),
                n(room.x + x),
                n(room.y + y),
                n(to_wide),
                n(to_high),
                n(left),
                n(top),
                n(from_wide),
                n(from_high),
                whole
            );
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::super::look::look_of;
    use super::*;
    use crate::making::seen::seen_of;
    use crate::making::theme::plain;

    /// Where each strip begins and ends in the drawing and in the room.
    fn ends(all: &[Strip]) -> Vec<[f64; 4]> {
        let end = |strip: &Strip| {
            let ([from, long], [to, room]) = (strip.from, strip.to);
            [from, from + long, to, to + room]
        };
        all.iter().map(end).collect()
    }

    #[test]
    fn corners_stay_as_they_are_and_the_rest_is_drawn_out() {
        let drawn = strips(96.0, 300.0, [32.0, 16.0], 1.0, false);
        assert_eq!(
            ends(&drawn),
            [
                [0.0, 32.0, 0.0, 32.0],
                [32.0, 80.0, 32.0, 284.0],
                [80.0, 96.0, 284.0, 300.0]
            ]
        );
        // One without corners is drawn out as a whole.
        assert_eq!(
            ends(&strips(96.0, 30.0, [0.0; 2], 1.0, false)),
            [[0.0, 96.0, 0.0, 30.0]]
        );
    }

    #[test]
    fn what_is_repeated_is_there_as_often_as_it_has_room() {
        let drawn = strips(30.0, 45.0, [10.0, 10.0], 1.0, true);
        assert_eq!(
            ends(&drawn),
            [
                [0.0, 10.0, 0.0, 10.0],
                [10.0, 20.0, 10.0, 20.0],
                [10.0, 20.0, 20.0, 30.0],
                [10.0, 15.0, 30.0, 35.0],
                [20.0, 30.0, 35.0, 45.0]
            ]
        );
        assert_eq!(strips(3.0, 5000.0, [1.0, 1.0], 1.0, true).len(), 34);
    }

    #[test]
    fn corners_that_have_no_room_are_smaller() {
        assert_eq!(fits([32.0, 32.0], 200.0).to_bits(), 1.0_f64.to_bits());
        let less = fits([30.0, 10.0], 20.0);
        let drawn = strips(96.0, 20.0, [30.0, 10.0], less, false);
        assert_eq!(ends(&drawn), [[0.0, 30.0, 0.0, 15.0], [86.0, 96.0, 15.0, 20.0]]);
    }

    #[test]
    fn a_frame_is_nine_parts_of_its_drawing() {
        let theme = plain("Framed");
        let look = look_of(&theme, &seen_of(&theme, false));
        let drawing = "<svg viewBox='0 0 96 96'><path d='M0 0h96v96H0zM8 8v80h80V8z' fill='@accent'/>\
                       <rect id='slice' x='32' y='32' width='32' height='32'/></svg>";
        let room = Room {
            x: 10.0,
            y: 20.0,
            wide: 200.0,
            high: 120.0,
        };
        let used = Use {
            name: "frame-card",
            color: "#123456",
            ..Use::default()
        };
        let drawn = framed(&look, drawing, room, used);
        assert_eq!(drawn.matches("<svg ").count(), 9);
        assert!(drawn.starts_with(r#"<svg x="10" y="20" width="32" height="32" viewBox="0 0 32 32""#));
        assert!(drawn.contains(r#"<svg x="42" y="52" width="136" height="56" viewBox="32 32 32 32""#));
        // What says where the middle is isn't seen itself.
        let symbol = look.defs.all();
        assert!(symbol.contains("<path") && !symbol.contains("<rect"), "{symbol}");
    }
}
