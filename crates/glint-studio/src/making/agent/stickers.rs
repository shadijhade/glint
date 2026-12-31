//! The stickers that an agent wants to have on the window, as Glint takes them.

use super::drawing::INKS;
use super::values::{motif, nearest};
use super::wholes::{otherwise, read_whole};
use crate::making::check::text_of;
use crate::making::color::is_color;
use crate::making::js;
use crate::making::options::is_before;
use crate::making::poster::look::number_of;
use crate::making::wholes::{self, Takes};
use glint_model::style::Moves;
use serde_json::{Map, Value as Json};

/// Where a sticker can keep to.
pub const SPOTS: [&str; 9] = [
    "top-start",
    "top",
    "top-end",
    "start",
    "middle",
    "end",
    "bottom-start",
    "bottom",
    "bottom-end",
];
/// How far to the front it can be.
pub const LAYERS: [&str; 6] = ["window", "files", "head", "breakout", "sidebar", "top"];

/// How a sticker can move.
#[must_use]
pub fn moves() -> Vec<&'static str> {
    let most = if is_before() { 5 } else { Moves::ALL.len() };
    Moves::ALL.iter().take(most).map(|moves| moves.slot()).collect()
}

/// The numbers of a sticker: from which to which they go, and what they are where nothing is said.
const NUMBERS: [(&str, [f64; 3]); 6] = [
    ("x", [-4000.0, 4000.0, 24.0]),
    ("y", [-4000.0, 4000.0, 24.0]),
    ("size", [8.0, 2400.0, 120.0]),
    ("turn", [-360.0, 360.0, 0.0]),
    ("strength", [0.0, 100.0, 100.0]),
    ("room", [0.0, 4000.0, 0.0]),
];

/// From which to which the number `key` of a sticker goes, and what it is where nothing is said. It is nothing for what
/// is no number.
#[must_use]
pub fn numbers_of(key: &str) -> Option<[f64; 3]> {
    if key == "size" && is_before() {
        return Some([12.0, 1000.0, 120.0]);
    }
    let found = NUMBERS.iter().find(|(name, _)| *name == key);
    found.map(|(_, numbers)| *numbers)
}

/// What a sticker says with one of a few names.
fn named(key: &str) -> Option<Vec<&'static str>> {
    match key {
        "at" => Some(SPOTS.to_vec()),
        "on" => Some(LAYERS.to_vec()),
        "moves" => Some(moves()),
        _ => None,
    }
}

/// What a sticker says of the drawings that it shows one after another, of how it moves, and of the mode that it is in.
fn of_motion(key: &str) -> Option<&'static Takes> {
    wholes::sticker(key).filter(|_| !is_before())
}

/// All that a sticker can say, in words.
fn all() -> &'static str {
    if is_before() {
        "draw, at, on, x, y, size, turn, flip, color, strength, moves, mirrors, room and keepsClear"
    } else {
        "draw, at, on, x, y, size, turn, flip, color, strength, moves, speed, reach, pivot, parallax, frames, fps, \
         pingPong, mode, mirrors, room and keepsClear"
    }
}

/// Whether a color of a drawing by its name is one that a sticker can have too.
fn is_role(ink: &str) -> bool {
    INKS.contains(&ink) && !["color", "light", "dark"].contains(&ink)
}

/// A color of the window by its name, or one that is always the same.
///
/// # Errors
///
/// Why it is neither.
pub fn ink(value: &Json) -> Result<Json, String> {
    let said = text_of(value);
    let color = said.strip_prefix('@').unwrap_or(&said);
    if is_color(color) || is_role(color) {
        return Ok(color.into());
    }
    let roles = INKS.iter().copied().filter(|ink| is_role(ink));
    Err(format!(
        "it is \"#rrggbb\" or one of {}",
        roles.collect::<Vec<_>>().join(", ")
    ))
}

fn value_of(key: &str, value: &Json, drawings: &[String]) -> Result<Json, String> {
    if key == "draw" {
        return motif(value, drawings).map(|read| read.value);
    }
    if let Some([least, most, _]) = numbers_of(key) {
        let number = number_of(value);
        if value.as_str() == Some("") || number.is_nan() {
            return Err(format!("it is a number from {} to {}", js::text(least), js::text(most)));
        }
        return Ok(js::num(js::round(number.clamp(least, most))));
    }
    if ["flip", "mirrors", "keepsClear"].contains(&key) {
        let is_flag = value.is_boolean();
        return is_flag
            .then(|| value.clone())
            .ok_or_else(|| "it is true or false".into());
    }
    if key == "color" {
        return ink(value);
    }
    let said = text_of(value);
    let Some(all) = named(key) else {
        return Err(format!("a sticker has no \"{key}\", but {}", all()));
    };
    if all.contains(&said.as_str()) {
        return Ok(value.clone());
    }
    let near = nearest(&said, &all).map(|near| format!(". The nearest is \"{near}\""));
    Err(format!("it is one of {}{}", all.join(", "), near.unwrap_or_default()))
}

/// One sticker as Glint takes it, and what of it couldn't be taken. Without anything to draw there is none.
#[must_use]
pub fn sticker_in(given: &Map<String, Json>, drawings: &[String]) -> (Option<Map<String, Json>>, Vec<String>) {
    let mut refused = Vec::new();
    let mut sticker = Map::new();
    for (key, value) in given.iter().filter(|(_, value)| !value.is_null()) {
        if let Some(takes) = of_motion(key) {
            let read = read_whole(key, key, takes, value, drawings);
            refused.extend(read.refused);
            let made = read.value.and_then(|value| otherwise(None, takes, &value));
            sticker.extend(made.map(|made| (key.clone(), made)));
            continue;
        }
        match value_of(key, value, drawings) {
            Ok(value) => {
                sticker.insert(key.clone(), value);
            }
            Err(why) => refused.push(format!("{key}: {why}")),
        }
    }
    if given.get("draw").is_none_or(Json::is_null) {
        refused.push(r#"draw: it is missing. Write "own:moon", for one"#.into());
    }
    (sticker.contains_key("draw").then_some(sticker), refused)
}
