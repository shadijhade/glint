//! A frame of a look's own from close by, round the part of the window that it is for.

use super::near::{HIGH, PLAIN, WIDE, as_svg, folder_at, look_at, plate, upright, word};
use crate::making::color::{middle, mixed};
use crate::making::frames::Part;
use crate::making::poster::drawings::{Use, drawing_for};
use crate::making::poster::frames::framed;
use crate::making::poster::look::{
    ANY, FLOATS, Look, Over, RESTS, Room, clipped, cornered, filled, ink_of, painted, rect, round_of,
};
use crate::making::poster::signs::{Sign, THICK, sign};
use crate::making::theme::{Seen, Theme};
use crate::sdk::now::app;
use glint_model::num::nearest_f64;

/// The shape of the picture: how much wider it is than high.
pub const SHAPE: f64 = WIDE / HIGH;
/// How round it is.
const ROUND: f64 = 6.0;

/// Where the parts are that have a frame, with how round they usually are and what their corners are called.
const SHEET: Room = room(24.0, 18.0, 192.0, 116.0);
const HEAD: Room = room(16.0, 14.0, 208.0, 76.0);
const CARD: Room = room(68.0, 14.0, 104.0, 122.0);
const BAR: Room = room(14.0, 52.0, 212.0, 46.0);
const PANEL: Room = room(54.0, 11.0, 132.0, 128.0);
const FIELD: Room = room(18.0, 58.0, 204.0, 34.0);
const BUTTON: Room = room(20.0, 58.0, 94.0, 34.0);

const fn room(x: f64, y: f64, wide: f64, high: f64) -> Room {
    Room { x, y, wide, high }
}

/// `room` moved to the right by so much.
fn beside(room: Room, by: f64) -> Room {
    Room { x: room.x + by, ..room }
}

/// The look's frame for `part` in `room`, if it has one.
fn frame_in(look: &Look, part: Part, room: Room) -> String {
    let Some(own) = drawing_for(look, part.drawing()) else {
        return String::new();
    };
    let accent = middle(look.color("accent"));
    let used = Use {
        name: part.drawing(),
        color: &accent,
        ..Use::default()
    };
    framed(look, own, room, used)
}

/// `part` with its own ground, its edge where it has no frame, and its frame.
fn framed_plate(look: &Look, part: Part, room: Room, round: f64, fill: &str, over: &Over) -> String {
    let own = frame_in(look, part, room);
    let bare = if own.is_empty() {
        look.clone()
    } else {
        look.with("lines", "none")
    };
    [plate(&bare, room, round, fill, over), own].concat()
}

fn sign_at(which: Sign, x: f64, y: f64, size: f64, ink: &str, much: f64) -> String {
    upright(x, sign(which, x, y, size, ink, much, THICK))
}

/// A folder and its name in a row whose middle is at `y`.
fn file_at(look: &Look, x: f64, y: f64, long: f64, ink: &str) -> String {
    [folder_at(look, x, y - 9.0, 18.0), word(x + 26.0, y, long, ink, PLAIN)].concat()
}

fn sheet_of(look: &Look) -> String {
    let ink = look.color("text");
    let round = round_of(look, "Sheet", 10.0, ANY);
    let files = [62.0, 88.0, 52.0].into_iter().enumerate();
    let files = files.map(|(nth, long)| {
        file_at(
            look,
            SHEET.x + 22.0,
            SHEET.y + 32.0 + nearest_f64(nth) * 27.0,
            long,
            ink,
        )
    });
    let plate = framed_plate(look, Part::Sheet, SHEET, round, look.color("sheet"), &RESTS);
    [plate, files.collect::<String>()].concat()
}

fn head_of(look: &Look) -> String {
    let (sheet, ink) = (look.color("sheet"), look.color("text"));
    let tint = mixed(&middle(sheet), &middle(look.color("accent")), 0.14);
    // It has the corners of the sheet that it lies on.
    let round = round_of(look, "Sheet", 10.0, ANY);
    let y = HEAD.y + HEAD.high / 2.0;
    [
        rect(HEAD.x, HEAD.y, HEAD.wide, HEAD.high, round, &filled(&tint, 1.0)),
        frame_in(look, Part::Head, HEAD),
        folder_at(look, HEAD.x + 20.0, y - 20.0, 40.0),
        rect(HEAD.x + 74.0, y - 15.0, 84.0, 13.0, 6.5, &filled(ink, PLAIN)),
        word(HEAD.x + 74.0, y + 10.0, 52.0, ink, 0.45),
        file_at(look, HEAD.x + 20.0, 113.0, 70.0, ink),
        file_at(look, HEAD.x + 20.0, 140.0, 48.0, ink),
    ]
    .concat()
}

fn cards_of(look: &Look) -> String {
    let ground = look.color("card");
    let ink = ink_of(look, ground);
    let round = round_of(look, "Rows", 8.0, ANY);
    let cards = [-(CARD.wide + 10.0), 0.0, CARD.wide + 10.0].map(|by| {
        let room = beside(CARD, by);
        [
            framed_plate(look, Part::Card, room, round, ground, &RESTS),
            folder_at(look, room.x + 24.0, room.y + 18.0, 56.0),
            word(room.x + 27.0, room.y + room.high - 24.0, 50.0, &ink, PLAIN),
        ]
        .concat()
    });
    cards.concat()
}

fn rows_of(look: &Look) -> String {
    let ink = look.color("text");
    let rows = [74.0, 96.0, 60.0].into_iter().enumerate().map(|(nth, long)| {
        let room = room(20.0, 16.0 + nearest_f64(nth) * 42.0, 200.0, 34.0);
        let own = if nth == 1 {
            frame_in(look, Part::Selected, room)
        } else {
            String::new()
        };
        let file = file_at(look, room.x + 16.0, room.y + room.high / 2.0, long, ink);
        [own, file].concat()
    });
    rows.collect()
}

fn bar_of(look: &Look) -> String {
    let fill = look.color("panel");
    let ink = ink_of(look, fill);
    let round = round_of(look, "Bar", 12.0, ANY);
    let y = BAR.y + BAR.high / 2.0;
    let signs = [Sign::New, Sign::Cut, Sign::Copy, Sign::Name, Sign::Bin, Sign::More];
    let signs = signs.into_iter().enumerate().map(|(nth, which)| {
        let x = BAR.x + 28.0 + nearest_f64(nth) * 31.0;
        sign_at(which, x, y, 17.0, &ink, PLAIN)
    });
    let plate = framed_plate(look, Part::Bar, BAR, round, fill, &FLOATS);
    [plate, signs.collect::<String>()].concat()
}

fn panel_of(look: &Look) -> String {
    let fill = look.color("panel");
    let ink = ink_of(look, fill);
    let round = round_of(look, "Panels", 8.0, ANY);
    let lines = [
        (Sign::Cut, 40.0),
        (Sign::Copy, 54.0),
        (Sign::Name, 46.0),
        (Sign::Bin, 36.0),
    ];
    let lines = lines.into_iter().enumerate().map(|(nth, (which, long))| {
        let y = PANEL.y + 27.0 + nearest_f64(nth) * 25.0;
        [
            sign_at(which, PANEL.x + 27.0, y, 14.0, &ink, 0.7),
            word(PANEL.x + 43.0, y, long, &ink, PLAIN),
        ]
        .concat()
    });
    let plate = framed_plate(look, Part::Panel, PANEL, round, fill, &FLOATS);
    [plate, lines.collect::<String>()].concat()
}

fn field_of(look: &Look) -> String {
    let fill = look.color("sheet");
    let ink = ink_of(look, fill);
    let round = if look.chosen("address") == "pill" {
        FIELD.high / 2.0
    } else {
        round_of(look, "Controls", 6.0, ANY)
    };
    let y = FIELD.y + FIELD.high / 2.0;
    let x = FIELD.x;
    [
        framed_plate(look, Part::Field, FIELD, round, fill, &RESTS),
        folder_at(look, x + 15.0, y - 8.0, 16.0),
        word(x + 39.0, y, 34.0, &ink, 0.5),
        sign_at(Sign::Forth, x + 83.0, y, 10.0, &ink, 0.5),
        word(x + 93.0, y, 56.0, &ink, PLAIN),
    ]
    .concat()
}

fn buttons_of(look: &Look) -> String {
    let round = round_of(look, "Controls", 6.0, ANY);
    let fill = look.color("panel");
    let ink = ink_of(look, fill);
    let buttons = [(0.0, 44.0), (BUTTON.wide + 12.0, 36.0)].map(|(by, long)| {
        let room = beside(BUTTON, by);
        let middle = room.x + (room.wide - long) / 2.0;
        [
            framed_plate(look, Part::Button, room, round, fill, &RESTS),
            word(middle, room.y + room.high / 2.0, long, &ink, PLAIN),
        ]
        .concat()
    });
    buttons.concat()
}

/// The frame that `theme` has round `part`, from close by. Its colors are `seen` that way.
#[must_use]
pub fn frame_near(theme: &Theme, seen: &Seen, part: Part) -> String {
    let look = look_at(theme, seen);
    let (ground, drawn) = match part {
        Part::Sheet => ("window", sheet_of(&look)),
        Part::Head => ("sheet", head_of(&look)),
        Part::Card => ("sheet", cards_of(&look)),
        Part::Selected => ("sheet", rows_of(&look)),
        Part::Bar => ("window", bar_of(&look)),
        Part::Panel => ("sheet", panel_of(&look)),
        Part::Field => ("window", field_of(&look)),
        Part::Button => ("sheet", buttons_of(&look)),
    };
    let all = room(0.0, 0.0, WIDE, HIGH);
    let ground = rect(0.0, 0.0, WIDE, HIGH, 0.0, &painted(&look, look.color(ground), 1.0));
    // Glint turns a frame round with the window, where one reads from the right.
    let drawn = if app().is_right_to_left {
        format!(r#"<g transform="translate({WIDE} 0) scale(-1 1)">{drawn}</g>"#)
    } else {
        drawn
    };
    let inside = [ground, drawn].concat();
    let whole = clipped(&look, "room", &cornered(all, [ROUND; 4]), &inside);
    as_svg(&look, &whole)
}
