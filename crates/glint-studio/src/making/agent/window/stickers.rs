//! What a theme has stuck on its window, and its mark: its own drawings, signs, emoji and words. Of a drawing that
//! comes with Glint only the place and the size are seen.

use super::frame::{Frame, look_in};
use super::signs::strokes_of;
use super::tones::Tone;
use crate::making::color::{colors_of, is_color, middle};
use crate::making::js;
use crate::making::kept::{Kept, Stuck, has_room, kept_clear};
use crate::making::math;
use crate::making::modes::says;
use crate::making::poster::drawings::{Use, box_of, drawing_for, placed};
use crate::making::poster::look::{Room, clipped, cornered, lined, moved, n, number_of, path};
use crate::making::poster::still::specks_on;
use crate::making::poster::words::{At, REGULAR, Words, say, wide_of};
use serde_json::Value as Json;
use std::f64::consts::PI;
use std::fmt::Write as _;

/// What can be stuck somewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A drawing of the theme's own.
    Own,
    /// A drawing of Glint's.
    Art,
    /// A sign.
    Sign,
    /// An emoji.
    Emoji,
    /// Words.
    Words,
}

/// Something that can be stuck: what it is, and which one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Motif {
    /// What it is.
    pub kind: Kind,
    /// Its name, or the words or the emoji themselves.
    pub name: String,
}

/// What `said` stands for in a theme.
#[must_use]
pub fn motif_of(said: &str) -> Option<Motif> {
    let kinds = [("own:", Kind::Own), ("art:", Kind::Art), ("words:", Kind::Words)];
    let named = kinds
        .iter()
        .find_map(|(first, kind)| Some((*kind, said.strip_prefix(first)?)));
    let is_sign = |said: &str| {
        said.starts_with(|sign: char| sign.is_ascii_lowercase())
            && said
                .bytes()
                .all(|sign| sign.is_ascii_lowercase() || sign.is_ascii_digit() || sign == b'-')
    };
    let (kind, name) = match named {
        Some(named) => named,
        None if said.is_empty() => return None,
        None if is_sign(said) => (Kind::Sign, said),
        None => (Kind::Emoji, said),
    };
    Some(Motif {
        kind,
        name: name.to_owned(),
    })
}

/// The font that words are stuck in.
fn font_of(frame: &Frame) -> Option<&str> {
    frame.look.word("headFont").or_else(|| frame.look.word("font"))
}

/// The theme's own drawing that a motif is, if there is one.
fn drawing_of<'frame>(frame: &'frame Frame, motif: &Motif) -> Option<&'frame str> {
    if motif.kind != Kind::Own {
        return None;
    }
    drawing_for(&frame.look, &motif.name).filter(|drawing| !drawing.is_empty())
}

/// How wide `motif` is where it is so `high`.
#[must_use]
pub fn wide_of_motif(frame: &Frame, motif: &Motif, high: f64) -> f64 {
    if motif.kind == Kind::Words {
        return wide_of(&motif.name, font_of(frame), REGULAR) * high * 0.8;
    }
    let (wide, own) = drawing_of(frame, motif).map_or((1.0, 1.0), box_of);
    (high * wide) / own
}

/// Where a motif is: its middle, how high it is, and its color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot<'color> {
    /// Its middle from the left.
    pub x: f64,
    /// Its middle from the top.
    pub y: f64,
    /// How high it is.
    pub high: f64,
    /// Its color.
    pub color: &'color str,
}

/// Words in the middle of a place.
fn written<'words>(size: f64, color: &'words str, font: Option<&'words str>) -> Words<'words> {
    Words {
        color,
        font,
        at: At::Middle,
        ..Words::sized(size)
    }
}

/// `motif` with its middle at a spot, on a part of the window in the colors of `tone`.
#[must_use]
pub fn motif_at(frame: &Frame, tone: &Tone, motif: &Motif, spot: &Spot) -> String {
    let Spot { x, y, high, color } = *spot;
    let name = &motif.name;
    match motif.kind {
        Kind::Words => return say(name, x, y + high * 0.3, written(high * 0.8, color, font_of(frame))),
        Kind::Emoji => {
            let size = high * 0.78;
            return say(name, x, y + size * 0.36, written(size, color, Some("Segoe UI Emoji")));
        }
        Kind::Own | Kind::Art | Kind::Sign => {}
    }
    let wide = wide_of_motif(frame, motif, high);
    let room = Room {
        x: x - wide / 2.0,
        y: y - high / 2.0,
        wide,
        high,
    };
    if let Some(drawing) = drawing_of(frame, motif) {
        let used = Use {
            name: &format!("{}-stuck-{name}", tone.id),
            color,
            ..Use::default()
        };
        return placed(&look_in(frame, tone), drawing, room, used);
    }
    if motif.kind == Kind::Own {
        return String::new();
    }
    if let Some(strokes) = strokes_of(name).filter(|_| motif.kind == Kind::Sign) {
        let line = lined(color, 2.0, 1.0);
        let way = path(
            strokes,
            &format!(r#"{line} stroke-linecap="round" stroke-linejoin="round""#),
        );
        return moved(room.x, room.y, high / 24.0, &way, 0.0);
    }
    let what = if motif.kind == Kind::Art {
        "the drawing"
    } else {
        "the sign"
    };
    frame.hint(format!(r#"{what} "{name}" (a dashed frame stands in its place)"#));
    let dashes = format!(
        r#"rx="{}" {} stroke-dasharray="5 4""#,
        n(high * 0.12),
        lined(color, 1.5, 0.6)
    );
    let mut drawn = format!(
        r#"<rect x="{}" y="{}" width="{}" height="{}" {dashes}/>"#,
        n(room.x),
        n(room.y),
        n(room.wide),
        n(room.high)
    );
    if high >= 48.0 {
        let words = Words {
            color,
            at: At::Middle,
            ..Words::sized((high / 6.0).min(12.0))
        };
        drawn += &say(name, x, y + 4.0, words);
    }
    drawn
}

/// What a sticker says in words under `key`, or `usual` where it says nothing.
fn word<'theme>(sticker: &'theme Json, key: &str, usual: &'theme str) -> &'theme str {
    sticker.get(key).and_then(Json::as_str).unwrap_or(usual)
}

/// The number that a sticker says under `key`, or `usual` where it says nothing.
fn number(sticker: &Json, key: &str, usual: f64) -> f64 {
    let said = sticker.get(key).filter(|said| !said.is_null());
    said.map_or(usual, number_of)
}

/// The motif of a sticker.
fn drawn_as(sticker: &Json) -> Option<Motif> {
    motif_of(word(sticker, "draw", ""))
}

/// Whether a sticker goes by, over and over.
#[must_use]
pub fn passes(sticker: &Json) -> bool {
    word(sticker, "moves", "still") == "passes"
}

/// All that is stuck on one layer of the window, which is in this room and has the colors of `tone`.
#[must_use]
pub fn stuck_in(frame: &Frame, layer: &str, room: Room, tone: &Tone) -> String {
    let stuck = some_stuck_in(frame, layer, room, tone, |_| true);
    // Those of the window are with all else that is behind it.
    if layer == "window" {
        return stuck;
    }
    [specks_on(&frame.look, layer, room, 1.0), stuck].concat()
}

/// Those of them that are `asked` for.
#[must_use]
pub fn some_stuck_in(frame: &Frame, layer: &str, room: Room, tone: &Tone, asked: fn(&Json) -> bool) -> String {
    // What goes out of a header is on that as well.
    let layers: &[&str] = if layer == "head" {
        &["head", "breakout"]
    } else {
        &[layer]
    };
    stuck_on(frame, layers, room, None, tone, asked)
}

/// How much of the top and of the foot of the sidebar nothing is on but a sticker.
#[must_use]
pub fn clear_in(frame: &Frame, sidebar: Room) -> Kept {
    let tall_of = |one: &Json| box_in(frame, one).map_or(0.0, |one| one.high);
    kept_clear(frame.look.stickers(), Stuck::of, sidebar.into(), tall_of)
}

/// The box that holds all of a sticker once it is turned, and how far it is turned.
struct Turned {
    wide: f64,
    high: f64,
    turn: f64,
}

/// The box of a sticker. Without anything to draw there is none.
fn box_in(frame: &Frame, sticker: &Json) -> Option<Turned> {
    let motif = drawn_as(sticker)?;
    let (size, turn) = (number(sticker, "size", 120.0), number(sticker, "turn", 0.0));
    let own = wide_of_motif(frame, &motif, size);
    if is_written(motif.kind) {
        return Some(Turned {
            wide: own,
            high: size,
            turn: 0.0,
        });
    }
    let angle = (turn * PI) / 180.0;
    let [sin, cos] = [math::sin(angle).abs(), math::cos(angle).abs()];
    Some(Turned {
        wide: own * cos + size * sin,
        high: own * sin + size * cos,
        turn,
    })
}

/// Whether it is written with letters, and so neither turned nor flipped.
fn is_written(kind: Kind) -> bool {
    matches!(kind, Kind::Emoji | Kind::Words)
}

/// What goes out over the top of the header, which is `room`: the part of it that is over that.
#[must_use]
pub fn out_of_head(frame: &Frame, room: Room, tone: &Tone) -> String {
    let over = Room {
        y: 0.0,
        high: room.y,
        ..room
    };
    stuck_on(frame, &["breakout"], room, Some(over), tone, |_| true)
}

/// Those stickers on `layers` of the window that are `asked` for, each in its place in `room`, and as much of them as
/// there is within that, or within what is `seen` of them instead.
fn stuck_on(
    frame: &Frame,
    layers: &[&str],
    room: Room,
    seen: Option<Room>,
    tone: &Tone,
    asked: fn(&Json) -> bool,
) -> String {
    let all = frame.look.stickers().iter();
    let drawn: String = all
        .filter(|one| layers.contains(&word(one, "on", "files")) && asked(one))
        .map(|one| stuck(frame, one, room, tone))
        .collect();
    if drawn.is_empty() {
        return String::new();
    }
    let layer = layers.first().copied().unwrap_or_default();
    let id = if seen.is_some() {
        format!("on-over-{layer}")
    } else {
        format!("on-{layer}")
    };
    clipped(&frame.look, &id, &cornered(seen.unwrap_or(room), [0.0; 4]), &drawn)
}

fn stuck(frame: &Frame, sticker: &Json, room: Room, tone: &Tone) -> String {
    let strength = number(sticker, "strength", 100.0);
    let (Some(motif), Some(turned)) = (drawn_as(sticker), box_in(frame, sticker)) else {
        return String::new();
    };
    let Turned { wide, high, turn } = turned;
    if strength == 0.0 || !has_room(&Stuck::of(sticker), room.into(), high) {
        return String::new();
    }
    let at = word(sticker, "at", "bottom-end");
    let [x, y] = ["x", "y"].map(|key| number(sticker, key, 24.0));
    let left = room.x + along(room.wide, wide, x, at.ends_with("start"), at.ends_with("end"));
    let top = room.y + along(room.high, high, y, at.starts_with("top"), at.starts_with("bottom"));
    // What is far outside is left out, as a picture with it would have to be drawn in parts that are too large.
    let is_seen = left < room.x + room.wide && left + wide > room.x && top < room.y + room.high && top + high > room.y;
    if !is_seen {
        return String::new();
    }
    let [middle_x, middle_y] = [left + wide / 2.0, top + high / 2.0];
    let spot = Spot {
        x: middle_x,
        y: middle_y,
        high: number(sticker, "size", 120.0),
        color: &color_in(frame, tone, word(sticker, "color", "accent")),
    };
    let drawn = motif_at(frame, tone, &motif, &spot);
    let mut moves = String::new();
    if turn != 0.0 && !turn.is_nan() {
        let _ = write!(moves, "rotate({} {} {})", n(turn), n(middle_x), n(middle_y));
    }
    if sticker.get("flip").is_some_and(says) && !is_written(motif.kind) {
        let _ = write!(moves, "translate({} 0) scale(-1 1)", n(middle_x * 2.0));
    }
    let mut said = String::new();
    if strength < 100.0 {
        let _ = write!(said, r#" opacity="{}""#, js::text(strength / 100.0));
    }
    if !moves.is_empty() {
        let _ = write!(said, r#" transform="{moves}""#);
    }
    if said.is_empty() {
        drawn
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
fn color_in(frame: &Frame, tone: &Tone, said: &str) -> String {
    if is_color(said) {
        return said.to_owned();
    }
    let look = look_in(frame, tone);
    if said == "second" {
        let second = |key: &str| colors_of(look.color(key)).into_iter().nth(1);
        let own = second("accent").or_else(|| second("glow"));
        return own.unwrap_or_else(|| look.color("folder").to_owned());
    }
    let own = look.seen.get(said);
    middle(own.map_or_else(|| look.color("accent"), String::as_str))
}
