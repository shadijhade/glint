//! The head of the window on a poster: the folder's name as the theme writes it, its picture, and what is behind them.

use super::carved::{has_effect, spaced_by, spacing_of, written};
use super::cut::{ANYTHING, boxed, way_round};
use super::drawings::{Use, drawing_for, placed};
use super::folders::{folder, toned};
use super::frames::frame_round;
use super::look::{
    Corners, DOWN, Look, RESTS, Room, card, clipped, disc, edge_of, filled, ink_of, painted, path, rect, round_of,
    shaded,
};
use super::parts::{NAME, bar};
use super::stickers::{out_of_head, stickers_on};
use super::words::{At, Words, say, wide_of};
use crate::making::color::fill_of;
use glint_model::num::nearest_f64;
use serde_json::Value as Json;

/// How large the name is, how large the picture, and how high the head, for each size that it can have.
#[derive(Clone, Copy)]
struct Size {
    title: f64,
    picture: f64,
    high: f64,
}

/// The sizes of a head. One that nobody knows is as large as it is in Glint as it comes.
fn size_in(look: &Look) -> Size {
    let (title, picture, high) = match look.chosen("head") {
        "small" => (17.0, 24.0, 40.0),
        "large" => (32.0, 54.0, 84.0),
        "huge" => (46.0, 72.0, 108.0),
        "poster" => (64.0, 90.0, 134.0),
        _ => (24.0, 42.0, 68.0),
    };
    Size { title, picture, high }
}

/// How much smaller than in a window a head is that has the picture and the name one under the other.
const STACKED: f64 = 0.82;

/// The head of a window, and where it ends.
#[derive(Debug, Clone, PartialEq)]
pub struct Head {
    /// The head.
    pub drawn: String,
    /// Where it ends.
    pub foot: f64,
}

/// The head at the top of a room with these corners, and where it ends.
#[must_use]
pub fn head_of(look: &Look, room: Room, corners: Corners) -> Head {
    if look.chosen("head") == "hidden" {
        return Head {
            drawn: String::new(),
            foot: room.y,
        };
    }
    let size = size_in(look);
    let is_middle = look.chosen("headAlign") == "center";
    let is_stacked = is_middle && look.is_on("headPicture");
    let cover = look.chosen("headCover");
    let is_card = cover == "card";
    let high = size.high + if is_stacked { size.title } else { 0.0 };
    let own = if is_card {
        Room {
            x: room.x + 8.0,
            y: room.y + 8.0,
            wide: room.wide - 16.0,
            high,
        }
    } else {
        Room { high, ..room }
    };
    let art = drawing_for(look, "head").filter(|art| cover == "scene" && !art.is_empty());
    let ground = look.color(if is_card || cover == "block" || art.is_some() {
        "head"
    } else {
        "sheet"
    });
    let ink = ink_of(look, ground);
    let on_head = |on: &Json| on == "head" || on == "breakout";
    let is_stuck = look.stickers().iter().any(|one| one.get("on").is_some_and(on_head));
    let is_free = !is_middle && art.is_none() && !is_stuck;
    let scale = if is_stacked { STACKED } else { 1.0 };
    let drawn = [
        behind(look, own, corners, ground, art),
        if is_card {
            String::new()
        } else {
            frame_round(look, "Head", own).unwrap_or_default()
        },
        stickers_on(look, "head", own, ground, scale),
        if is_middle {
            named_in_middle(look, own, &ink, size)
        } else {
            named_at_start(look, own, &ink, size)
        },
        if look.is_on("headChips") && is_free {
            chips_of(look, own, &ink, size)
        } else {
            String::new()
        },
        if look.is_on("headBand") && cover != "block" {
            band_of(look, own)
        } else {
            String::new()
        },
        out_of_head(look, own, ground, scale),
    ];
    Head {
        drawn: drawn.concat(),
        foot: own.y + high + if is_card { 6.0 } else { 2.0 },
    }
}

/// What is behind the head: a color, a card, some of the accent, or the theme's own drawing at its end.
fn behind(look: &Look, room: Room, corners: Corners, ground: &str, art: Option<&str>) -> String {
    let accent = look.accent();
    let way = way_round(look, "Sheet", room, corners);
    match look.chosen("headCover") {
        "card" => {
            let paint = painted(look, ground, 1.0);
            return card(look, "Head", room, round_of(look, "Sheet", 10.0, 20.0), &paint, &RESTS);
        }
        "wash" => {
            let wash = shaded(look, &[(0.0, &accent, 0.28), (1.0, &accent, 0.0)], DOWN);
            return path(&way, &wash);
        }
        _ => {}
    }
    let mut drawn = if ground == look.color("sheet") {
        String::new()
    } else {
        path(&way, &painted(look, ground, 1.0))
    };
    let Some(art) = art else {
        return drawn;
    };
    let used = Use {
        name: "head",
        color: &accent,
        fit: "xMaxYMid slice",
        ..Use::default()
    };
    let mut inside = placed(look, art, room, used);
    if look.chosen("headAlign") != "center" {
        // It gives way to the name.
        let under = fill_of(ground).from;
        let veil = shaded(
            look,
            &[(0.0, &under, 0.92), (0.36, &under, 0.8), (0.62, &under, 0.0)],
            90.0,
        );
        inside += &path(&way, &veil);
    }
    drawn += &clipped(look, "head", &way, &inside);
    drawn
}

// ---------------------------------------------------------------------------------------------- Name

/// How the theme writes the name of a folder: in large letters, in small ones, or as it is.
#[must_use]
pub fn cased(look: &Look, text: &str) -> String {
    match look.chosen("headCase") {
        "upper" => text.to_uppercase(),
        "lower" => text.to_lowercase(),
        _ => text.to_owned(),
    }
}

/// How heavy the theme writes the name of a folder.
#[must_use]
pub fn weight_of(look: &Look) -> f64 {
    match look.chosen("headWeight") {
        "thin" => 300.0,
        "regular" => 400.0,
        "heavy" => 900.0,
        _ => 600.0,
    }
}

/// The font of the name of a folder.
pub(super) fn font_of(look: &Look) -> Option<&str> {
    look.word("headFont").or_else(|| look.word("font"))
}

/// What the name of a folder is written with.
fn words_of<'words>(look: &'words Look, size: f64, color: &'words str) -> Words<'words> {
    Words {
        color,
        font: font_of(look),
        weight: weight_of(look),
        spaced: spacing_of(look),
        ..Words::sized(size)
    }
}

/// The name of the folder at (x, y), with what the look does to it.
fn name_at(look: &Look, x: f64, y: f64, words: Words) -> String {
    let name = cased(look, NAME);
    if !has_effect(look) {
        return say(&name, x, y, words);
    }
    let accent = look.accent();
    let ground = fill_of(look.color("sheet")).from;
    written(look, [words.color, &accent, &ground], |[aside, down], paint| {
        let words = Words {
            paint: Some(paint),
            ..words
        };
        say(&name, x + aside, y + down, words)
    })
}

/// What is said under a name.
fn under(x: f64, y: f64, ink: &str) -> String {
    [bar(x, y, 58.0, ink, 0.45), bar(x + 64.0, y, 40.0, ink, 0.3)].concat()
}

/// The folder's picture and its name in the middle of the head, one under the other.
fn named_in_middle(look: &Look, room: Room, ink: &str, size: Size) -> String {
    let Size { title, picture, .. } = size;
    let has_picture = look.is_on("headPicture");
    let middle = room.x + room.wide / 2.0;
    let base = room.y
        + if has_picture {
            picture + 10.0 + title * 0.94
        } else {
            room.high / 2.0 + title * 0.2
        };
    let words = Words {
        at: At::Middle,
        ..words_of(look, title, ink)
    };
    [
        if has_picture {
            folder(look, middle - picture / 2.0, room.y + 8.0, picture)
        } else {
            String::new()
        },
        name_at(look, middle, base, words),
        under(middle - 52.0, base + 13.0, ink),
    ]
    .concat()
}

/// The folder's picture and its name at the start of the head, side by side.
fn named_at_start(look: &Look, room: Room, ink: &str, size: Size) -> String {
    let Size { title, picture, .. } = size;
    let words = words_of(look, title, ink);
    let middle = room.y + room.high / 2.0;
    let (x, end) = ends_of(look, room, size);
    let drawn = if look.is_on("headPicture") {
        folder(look, room.x + 14.0, middle - picture / 2.0, picture)
    } else {
        String::new()
    };
    let named = if look.chosen("head") == "small" {
        [
            name_at(look, x, middle + title * 0.36, words),
            under(end + 14.0, middle, ink),
        ]
    } else {
        let base = middle + title * 0.18;
        [name_at(look, x, base, words), under(x + 1.0, base + 15.0, ink)]
    };
    [drawn, named.concat()].concat()
}

/// Where the name at the start of the head begins, and where it ends.
fn ends_of(look: &Look, room: Room, size: Size) -> (f64, f64) {
    let Size { title, picture, .. } = size;
    let start = room.x + 14.0 + if look.is_on("headPicture") { picture + 14.0 } else { 0.0 };
    let name = cased(look, NAME);
    let wide = wide_of(&name, font_of(look), weight_of(look)) + spaced_by(look, &name);
    (start, start + wide * title)
}

// ---------------------------------------------------------------------------------------------- What is counted

/// The kinds that are counted in the head: the color of each, how much of it there is, and how long its name is.
const KINDS: [(&str, f64, f64); 5] = [
    ("folder", 3.0, 34.0),
    ("blue", 2.0, 44.0),
    ("green", 1.0, 32.0),
    ("purple", 1.0, 30.0),
    ("orange", 1.0, 38.0),
];

fn kind_in(look: &Look, key: &str) -> String {
    if key == "folder" {
        look.color("folder").to_owned()
    } else {
        toned(look, key)
    }
}

/// The first kinds, each in a chip of its own, from the end of the head on and as far as there is room.
fn chips_of(look: &Look, room: Room, ink: &str, size: Size) -> String {
    let (round, middle) = (round_of(look, "Controls", 14.0, 14.0), room.y + room.high / 2.0);
    let (_, end) = ends_of(look, room, size);
    let least = end + if look.chosen("head") == "small" { 132.0 } else { 24.0 };
    let mut x = room.x + room.wide - 14.0;
    let mut chips = String::new();
    for (key, _, long) in KINDS.into_iter().take(3) {
        x -= long + 40.0;
        if x < least {
            continue;
        }
        let paint = format!("{} {}", filled(ink, 0.05), edge_of(look, 1.0));
        let chip = Room {
            x,
            y: middle - 14.0,
            wide: long + 34.0,
            high: 28.0,
        };
        chips += &boxed(look, ANYTHING, chip, round, &paint);
        chips += &disc(x + 14.0, middle, 4.0, &filled(&kind_in(look, key), 1.0));
        chips += &bar(x + 24.0, middle, long, ink, 0.4);
    }
    chips
}

/// A thin line under the head with as much of each kind's color as there is of the kind.
fn band_of(look: &Look, room: Room) -> String {
    let all = KINDS.iter().fold(0.0, |sum, (_, much, _)| sum + much);
    let long = room.wide - 28.0 - (nearest_f64(KINDS.len()) - 1.0) * 3.0;
    let mut x = room.x + 14.0;
    let parts = KINDS.map(|(key, much, _)| {
        let start = x;
        x += (long * much) / all + 3.0;
        let paint = filled(&kind_in(look, key), 0.75);
        rect(start, room.y + room.high - 3.0, x - start - 3.0, 2.5, 1.25, &paint)
    });
    parts.concat()
}
