//! What goes round the parts of a window: a frame of the theme's own where it has one, or else a line.

use super::frame::look_on;
use super::shapes::line_round;
use super::tones::{Paint, Tone};
use crate::making::poster::drawings::{Use, drawing_for};
use crate::making::poster::frames::framed;
use crate::making::poster::look::{Look, Room};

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

/// The part of the window whose corners those are that a frame goes round which is called `part`.
#[must_use]
pub fn cut_part(part: &str) -> &'static str {
    match part {
        "sheet" | "head" => "Sheet",
        "card" | "selected" => "Rows",
        "bar" => "Bar",
        "field" | "button" => "Controls",
        _ => "Panels",
    }
}

/// The edge of what is called `part`: the theme's own frame, or else a line.
#[must_use]
pub fn edge_at(look: &Look, tone: &Tone, part: &str, room: Room, round: f64, line: &Paint) -> String {
    frame_at(look, tone, part, room).unwrap_or_else(|| line_round(look, cut_part(part), room, round, line))
}

#[cfg(test)]
mod tests {
    use super::super::frame::{Frame, frame_of};
    use super::*;
    use crate::making::poster::parts::{light_at, ticks_at};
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
