//! What a theme has stuck on its window, as far as a poster can have it: the theme's own drawings, and words.

use super::drawings::{Use, box_of, drawing_for, placed};
use super::look::{Look, Room, clipped, cornered, ink_of, n, number_of};
use super::still::specks_on;
use super::words::{REGULAR, Words, say, wide_of};
use crate::making::color::{is_color, middle};
use crate::making::js;
use crate::making::kept::{Kept, Stuck, has_room, kept_clear};
use crate::making::modes::says;
use serde_json::Value as Json;
use std::fmt::Write as _;

/// How large one is that doesn't say it, and how far it is from its corner or its side.
const SIZE: f64 = 120.0;
const FAR: f64 = 24.0;

/// What a sticker is.
enum Motif<'theme> {
    /// A drawing of the theme's own, by its name.
    Own(&'theme str),
    /// Words.
    Words(&'theme str),
}

/// What a sticker says in words under `key`.
fn word<'theme>(sticker: &'theme Json, key: &str) -> Option<&'theme str> {
    sticker.get(key).and_then(Json::as_str)
}

/// The number that a sticker says under `key`, or `usual` where it says nothing.
fn number(sticker: &Json, key: &str, usual: f64) -> f64 {
    let said = sticker.get(key).filter(|said| !said.is_null());
    said.map_or(usual, number_of)
}

/// What a sticker is, unless a poster doesn't know it.
fn motif_of(sticker: &Json) -> Option<Motif<'_>> {
    let draw = word(sticker, "draw")?;
    let own = draw.strip_prefix("own:").map(Motif::Own);
    own.or_else(|| draw.strip_prefix("words:").map(Motif::Words))
}

/// All that is stuck on one `layer` of the window, which is in this room and has this ground. `scale` is how large the
/// layer is beside the real one.
#[must_use]
pub fn stickers_on(look: &Look, layer: &str, room: Room, ground: &str, scale: f64) -> String {
    let under = Under { ground, scale };
    // What goes out of a header is on that as well.
    let layers: &[&str] = if layer == "head" {
        &["head", "breakout"]
    } else {
        &[layer]
    };
    let stuck = stuck_on(look, layers, room, None, under);
    // Those of the window are with all else that is behind it.
    if layer == "window" {
        return stuck;
    }
    [specks_on(look, layer, room, scale), stuck].concat()
}

/// How much of the top and of the foot of the sidebar nothing is on but a sticker.
#[must_use]
pub fn clear_in(look: &Look, sidebar: Room) -> Kept {
    // Those that a poster has: it knows the theme's own drawings, and words.
    let is_drawn = |sticker: &&Json| match motif_of(sticker) {
        Some(Motif::Own(name)) => drawing_for(look, name).is_some(),
        Some(Motif::Words(_)) => true,
        None => false,
    };
    let drawn: Vec<&Json> = look.stickers().iter().filter(is_drawn).collect();
    let tall_of = |sticker: &&Json| sticker.get("size").map_or(SIZE, number_of);
    kept_clear(&drawn, |sticker| Stuck::of(sticker), sidebar.into(), tall_of)
}

/// What goes out over the top of the header, which is `room`: the part of it that is over that.
#[must_use]
pub fn out_of_head(look: &Look, room: Room, ground: &str, scale: f64) -> String {
    let over = Room {
        y: 0.0,
        high: room.y,
        ..room
    };
    stuck_on(look, &["breakout"], room, Some(over), Under { ground, scale })
}

/// What the stickers of a layer are on: its color, and how large it is beside the real one.
#[derive(Clone, Copy)]
struct Under<'look> {
    ground: &'look str,
    scale: f64,
}

/// The stickers on `layers`, each in its place in `room`, and as much of them as there is within that, or within what is
/// `seen` of them instead.
fn stuck_on(look: &Look, layers: &[&str], room: Room, seen: Option<Room>, under: Under) -> String {
    let is_on = |sticker: &&Json| match sticker.get("on") {
        None => layers.contains(&"files"),
        Some(on) => on.as_str().is_some_and(|on| layers.contains(&on)),
    };
    let all = look.stickers().iter().filter(is_on);
    let drawn: String = all.map(|sticker| stuck(look, sticker, room, under)).collect();
    if drawn.is_empty() {
        return String::new();
    }
    let layer = layers.first().copied().unwrap_or_default();
    let id = if seen.is_some() {
        format!("on-over-{layer}")
    } else {
        format!("on-{layer}")
    };
    clipped(look, &id, &cornered(seen.unwrap_or(room), [0.0; 4]), &drawn)
}

fn stuck(look: &Look, sticker: &Json, room: Room, under: Under) -> String {
    let Under { ground, scale } = under;
    let [x, y, size] = [("x", FAR), ("y", FAR), ("size", SIZE)].map(|(key, usual)| number(sticker, key, usual) * scale);
    let Some(motif) = motif_of(sticker).filter(|_| has_room(&Stuck::of(sticker), room.into(), size)) else {
        return String::new();
    };
    let font = look.word("headFont");
    let drawing = match motif {
        Motif::Own(name) => match drawing_for(look, name).filter(|drawing| !drawing.is_empty()) {
            Some(drawing) => Some(drawing),
            None => return String::new(),
        },
        Motif::Words(_) => None,
    };
    let (across, down) = match motif {
        Motif::Words(words) => (wide_of(words, font, REGULAR) * 0.8, 1.0),
        Motif::Own(_) => box_of(drawing.unwrap_or_default()),
    };
    let wide = (size * across) / down;
    let at = word(sticker, "at").unwrap_or("bottom-end");
    let left = room.x + along(room.wide, wide, x, at.ends_with("start"), at.ends_with("end"));
    let top = room.y + along(room.high, size, y, at.starts_with("top"), at.starts_with("bottom"));
    let color = color_of(look, word(sticker, "color").unwrap_or("accent"), ground);
    let drawn = match motif {
        Motif::Own(name) => {
            let place = Room {
                x: left,
                y: top,
                wide,
                high: size,
            };
            let used = Use {
                name: &format!("stuck-{name}"),
                color: &color,
                ..Use::default()
            };
            placed(look, drawing.unwrap_or_default(), place, used)
        }
        Motif::Words(words) => {
            let how = Words {
                color: &color,
                font,
                ..Words::sized(size * 0.8)
            };
            say(words, left, top + size * 0.79, how)
        }
    };
    turned(sticker, &drawn, [left, top, wide, size])
}

/// What is `drawn` for a sticker, turned, flipped and as pale as that says. It is where `room` begins, and as wide and as
/// high as that.
fn turned(sticker: &Json, drawn: &str, room: [f64; 4]) -> String {
    let [left, top, wide, high] = room;
    let turn = sticker.get("turn").map_or(0.0, number_of);
    let mut moves = String::new();
    if turn != 0.0 && !turn.is_nan() {
        let middle = [left + wide / 2.0, top + high / 2.0].map(n);
        let _ = write!(moves, "rotate({} {})", n(turn), middle.join(" "));
    }
    if sticker.get("flip").is_some_and(says) {
        let _ = write!(moves, "translate({} 0) scale(-1 1)", n(left * 2.0 + wide));
    }
    let strength = sticker.get("strength").map_or(100.0, number_of);
    let mut said = String::new();
    if strength < 100.0 {
        let _ = write!(said, r#" opacity="{}""#, js::text(strength / 100.0));
    }
    if !moves.is_empty() {
        let _ = write!(said, r#" transform="{moves}""#);
    }
    if said.is_empty() {
        drawn.to_owned()
    } else {
        format!("<g{said}>{drawn}</g>")
    }
}

/// Where something so long begins in a room: `far` from the room's start, from its end, or past its middle.
fn along(room: f64, long: f64, far: f64, is_start: bool, is_end: bool) -> f64 {
    if is_start {
        far
    } else if is_end {
        room - long - far
    } else {
        (room - long) / 2.0 + far
    }
}

/// The color that a sticker says: one of the theme's by its name, or one of its own.
fn color_of(look: &Look, said: &str, ground: &str) -> String {
    if said == "text" {
        return ink_of(look, ground);
    }
    if is_color(said) {
        return said.to_owned();
    }
    let own = look.seen.get(said);
    middle(own.map_or_else(|| look.color("accent"), String::as_str))
}
