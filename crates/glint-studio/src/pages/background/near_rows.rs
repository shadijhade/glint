//! A few files in rows from close by, as many as there is room for.

use super::near::{HIGH, PLAIN, folder_at, word};
use crate::making::poster::look::{ANY, Look, Room, round_of};
use crate::making::poster::parts::{mark_ink, marked};
use glint_model::num::{nearest_f64, saturating_usize};

/// How long the names are.
const NAMES: [f64; 8] = [32.0, 48.0, 40.0, 54.0, 36.0, 44.0, 30.0, 50.0];

/// Folders in rows from the top of `room` on. The second is selected, where there is room for two.
#[must_use]
pub fn rows_of(look: &Look, room: Room) -> String {
    let Room { x, y, wide, high } = room;
    // How high a row is, by how much air there is in the window.
    let step = match look.chosen("density") {
        "compact" => 17.0,
        "roomy" => 27.0,
        _ => 21.0,
    };
    // Where the files go on below the picture, a part of a row is seen there.
    let count = if y + high < HIGH {
        (high + 2.0) / step
    } else {
        (high / step).ceil()
    };
    let count = saturating_usize(count);
    let selected = count.saturating_sub(1).min(1);
    let rows = NAMES.iter().take(count).enumerate().map(|(nth, long)| {
        let room = Room {
            x: x + 7.0,
            y: y + 2.0 + nearest_f64(nth) * step,
            wide: wide - 14.0,
            high: step - 2.0,
        };
        row_of(look, *long, nth == selected, room)
    });
    rows.collect()
}

fn row_of(look: &Look, long: f64, is_selected: bool, room: Room) -> String {
    let sheet = look.color("sheet");
    let y = room.y + room.high / 2.0;
    let (ink, mark) = if is_selected {
        let round = round_of(look, "Rows", 6.0, ANY);
        (mark_ink(look, sheet), marked(look, "Rows", room, sheet, round))
    } else {
        (look.color("text").to_owned(), String::new())
    };
    [
        mark,
        folder_at(look, room.x + 6.0, y - 6.5, 13.0),
        word(room.x + 25.0, y, long, &ink, PLAIN),
        word(room.x + room.wide - 33.0, y, 25.0, &ink, 0.35),
    ]
    .concat()
}
