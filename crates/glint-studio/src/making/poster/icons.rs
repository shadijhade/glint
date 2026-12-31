//! The files, the places and the mark of a window on a poster: those that the theme has drawn itself, or Glint's in the
//! look it has chosen.

use super::drawings::{Use, drawing_for, placed};
use super::folders::{folder, toned};
use super::look::{Look, Room, filled, ink_of, lined, moved, painted, path, rect};
use super::signs::{Sign, sign};
use crate::making::color::{fill_of, grounds_in, mixed, readable};
use crate::making::letters::{is_space, is_word};

const PAGE: &str =
    "M13 3h15.5a3 3 0 0 1 2.1.9l8.5 8.5a3 3 0 0 1 .9 2.1V40a5 5 0 0 1-5 5H13a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z";
const FOLD: &str = "M29.5 3.3v7.2a4 4 0 0 0 4 4h6.2a3 3 0 0 0-.7-1.1l-8.4-8.4a3 3 0 0 0-1.1-.7z";

/// Glint's file on a ground of 48 by 48, by the look of its icons: in a color, with a sign, and outlined in `ink`.
fn page_in(look: &Look, color: &str, mark: Sign, ink: &str) -> String {
    let (white, full) = ("#ffffff", filled(color, 1.0));
    match look.chosen("icons") {
        "flat" => [
            rect(10.0, 3.0, 32.0, 42.0, 0.0, &full),
            rect(10.0, 3.0, 20.0, 12.0, 0.0, &filled(&mixed(color, "#000000", 0.25), 1.0)),
            sign(mark, 26.0, 29.0, 18.0, white, 1.0, 2.6),
        ]
        .concat(),
        "line" | "neon" => [
            path(PAGE, &lined(color, 2.8, 1.0)),
            sign(mark, 24.0, 28.0, 19.0, color, 1.0, 2.8),
        ]
        .concat(),
        "block" => [
            path("M8 3H29L40 14V45H8z", &filled(ink, 1.0)),
            path("M11 6H27V16H37V42H11z", &full),
            sign(mark, 24.0, 29.0, 17.0, ink, 1.0, 3.0),
        ]
        .concat(),
        "pixel" => [
            path("M8 4H30V8H34V12H38V44H8z", &full),
            rect(11.0, 16.0, 24.0, 25.0, 0.0, &filled(white, 0.9)),
            sign(mark, 23.0, 28.0, 16.0, color, 1.0, 3.0),
        ]
        .concat(),
        "sketch" => [
            path("M12 22H36V38H12z", &full),
            path("M9 3.5H30L40 13V45H8.5z", &lined(ink, 2.2, 1.0)),
            sign(mark, 24.0, 30.0, 15.0, ink, 1.0, 3.0),
        ]
        .concat(),
        _ => [
            path(
                PAGE,
                &painted(look, &format!("{} to {color}", mixed(color, white, 0.16)), 1.0),
            ),
            path(FOLD, &filled(white, 0.42)),
            sign(mark, 24.0, 29.0, 19.0, white, 1.0, 2.6),
        ]
        .concat(),
    }
}

/// The drawing that a theme has for something called `first` and then `name`, or else for all that is called `first`.
fn own_for<'look>(look: &'look Look, first: &str, name: &str) -> Option<&'look str> {
    let own = drawing_for(look, &format!("{first}-{name}")).or_else(|| drawing_for(look, first));
    own.filter(|own| !own.is_empty())
}

/// A file of a `kind` that has this color and this sign.
#[must_use]
pub fn page(look: &Look, x: f64, y: f64, size: f64, kind: &str, key: &str, mark: Sign) -> String {
    let color = toned(look, key);
    if let Some(own) = own_for(look, "file", kind) {
        let used = Use {
            name: &format!("file-{kind}"),
            color: &color,
            sign: mark.strokes(),
            fit: "",
        };
        return placed(look, own, Room::even(x, y, size), used);
    }
    let ink = ink_of(look, look.color("sheet"));
    moved(x, y, size / 48.0, &page_in(look, &color, mark, &ink), 0.0)
}

/// A place in the sidebar or on a tab: its name, the color of its sign, and the sign.
pub type Place = (&'static str, &'static str, Sign);

/// The sign of a place, on this ground.
#[must_use]
pub fn place(look: &Look, x: f64, y: f64, size: f64, place: Place, ground: &str) -> String {
    let (name, key, mark) = place;
    let color = fill_of(&toned(look, key)).from;
    if let Some(own) = own_for(look, "place", name) {
        let used = Use {
            name: &format!("place-{name}"),
            color: &color,
            sign: mark.strokes(),
            fit: "",
        };
        return placed(look, own, Room::even(x, y, size), used);
    }
    let color = readable(&color, &grounds_in(ground), 3.0);
    sign(mark, x + size / 2.0, y + size / 2.0, size, &color, 1.0, 2.1)
}

/// The mark of the theme at the start of the window: its own drawing, or a folder.
#[must_use]
pub fn emblem(look: &Look, x: f64, y: f64, size: f64) -> String {
    let said = look.chosen("emblem");
    let is_named = |name: &&str| name.chars().all(|sign| is_word(sign) || sign == '-');
    let own = if said.trim_start_matches(is_space).starts_with("<svg") {
        Some(said)
    } else {
        drawing_for(look, said.strip_prefix("own:").filter(is_named).unwrap_or_default())
    };
    let Some(drawing) = own.filter(|own| !own.is_empty()) else {
        return folder(look, x, y, size);
    };
    let used = Use {
        name: "emblem",
        color: &look.accent(),
        ..Use::default()
    };
    placed(look, drawing, Room::even(x, y, size), used)
}
