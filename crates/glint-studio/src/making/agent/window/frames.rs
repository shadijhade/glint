//! What goes round the parts of a window: a frame of the theme's own where it has one, the ticks at the corners of what
//! is marked, and the light behind it.

use super::frame::look_on;
use super::shapes::line_round;
use super::tones::{Paint, Tone};
use crate::making::poster::drawings::{Use, drawing_for};
use crate::making::poster::frames::framed;
use crate::making::poster::look::{Look, Room, filled, lined, lit, n, path, rect};

/// The theme's own frame for what is called `part`, such as "card", round a room in the colors of `tone`. `None` where
/// it has none.
#[must_use]
pub fn frame_at(look: &Look, tone: &Tone, part: &str, room: Room) -> Option<String> {
    let look = look_on(look, tone);
    let name = format!("frame-{part}");
    let own = drawing_for(&look, &name).filter(|own| !own.is_empty())?;
    let used = Use {
        name: &format!("{}-{name}", tone.id),
        color: &tone.accent,
        ..Use::default()
    };
    Some(framed(&look, own, room, used))
}

/// The edge of what is called `part`: the theme's own frame, or else a line.
#[must_use]
pub fn edge_at(look: &Look, tone: &Tone, part: &str, room: Room, round: f64, line: &Paint) -> String {
    frame_at(look, tone, part, room).unwrap_or_else(|| line_round(room, round, line))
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

#[cfg(test)]
mod tests {
    use super::super::frame::{Frame, frame_of};
    use super::*;
    use crate::making::seen::seen_of;
    use crate::making::theme::{Theme, plain, with_style};
    use serde_json::json;

    const ROOM: Room = Room {
        x: 10.0,
        y: 10.0,
        wide: 200.0,
        high: 32.0,
    };

    fn window_of(theme: &Theme) -> Frame {
        frame_of(theme, false, &seen_of(theme, false), 1040.0, 660.0)
    }

    #[test]
    fn a_part_has_the_theme_s_own_frame_or_a_line() {
        let bare = window_of(&plain("Bare"));
        let line = ("#112233".to_owned(), 1.0);
        let edge = |frame: &Frame| edge_at(&frame.look, &frame.tones.files, "card", ROOM, 8.0, &line);
        assert!(edge(&bare).starts_with("<rect"));
        let drawing = "<svg viewBox='0 0 30 30'><path d='M0 0h30v30H0z' fill='@color'/>\
                       <rect id='slice' x='10' y='10' width='10' height='10'/></svg>";
        let own = with_style(&plain("Framed"), [("drawings", Some(json!({ "frame-card": drawing })))]);
        let own = window_of(&own);
        assert_eq!(edge(&own).matches("<use").count(), 9);
        assert!(own.look.defs.all().contains(&own.tones.files.accent));
    }

    #[test]
    fn ticks_are_at_four_corners_and_none_where_they_would_meet() {
        assert_eq!(ticks_at(ROOM, 6.0, "#ff0000").matches('M').count(), 4);
        let small = Room { high: 9.0, ..ROOM };
        assert_eq!(ticks_at(small, 6.0, "#ff0000"), "");
    }

    #[test]
    fn a_light_has_its_color_beside_the_room_too() {
        let frame = window_of(&plain("Lit"));
        let light = light_at(&frame.look, ROOM, 6.0, "#12ab9f");
        assert_eq!(light.matches("<rect").count(), 18);
        assert!(frame.look.defs.all().contains(r##"stop-color="#12ab9f""##));
    }
}
