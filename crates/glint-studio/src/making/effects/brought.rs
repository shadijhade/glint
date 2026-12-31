//! What an effect brings beside its colors: a font, corners, a pattern, snow. It comes from half of the way on, one
//! thing after another, and whatever the theme draws itself stays.

use super::filter::{Brought, Recipe};
use crate::making::garden::options::CORNERS;
use crate::making::js;
use crate::making::options::{Usual, option, options};
use crate::making::record::Record;
use crate::making::theme::{Part, Theme, drawings_of, part_of_drawing, side_of, style_of, with_side, with_style};
use glint_model::num::nearest_f64;
use serde_json::{Map, Value as Json};

/// From here on there is more than colors.
pub const HALF: f64 = 0.5;

/// So much of the way it takes until all of it is there.
const COMING: f64 = 0.4;

/// What there is behind the window, by the option that says how strong it is.
const BEHIND: [(&str, &str); 4] = [
    ("glowStrength", "glowFrom"),
    ("sceneStrength", "scene"),
    ("patternStrength", "pattern"),
    ("weatherStrength", "weather"),
];

/// The options that say how strong something is.
fn levels() -> impl Iterator<Item = &'static str> {
    let levels = options().iter().filter(|(_, option)| option.is_level);
    levels.map(|(key, _)| *key)
}

/// How the head is laid out. A theme that draws something for its head has chosen this to go with it.
const HEAD: [&str; 4] = ["head", "headAlign", "headCover", "headPicture"];

/// `theme` with what `recipe` brings, so far on the way from 0 to 1.
#[must_use]
pub fn brought(theme: &Theme, recipe: &Recipe, far: f64) -> Theme {
    let things: Vec<(&str, Brought)> = recipe
        .brings
        .iter()
        .copied()
        .filter(|(key, _)| option(key).is_none_or(|option| !option.is_level))
        .collect();
    let coming: Vec<(&str, Brought)> = things
        .iter()
        .copied()
        .enumerate()
        .filter(|(nth, (key, value))| {
            far >= HALF + (COMING * nearest_f64(*nth)) / nearest_f64(things.len()) && !is_kept(theme, key, *value)
        })
        .map(|(_, thing)| thing)
        .collect();
    let comes: Vec<&str> = coming.iter().map(|(key, _)| *key).collect();
    let mut style: Record<Option<Json>> = Record::new();
    let mut beside = theme.clone();
    for (key, value) in &coming {
        if option(key).is_some() {
            style.set(*key, Some(value.json()));
        } else {
            beside.insert((*key).to_owned(), value.json());
        }
    }
    if comes.contains(&"corners") {
        for key in CORNERS {
            if !style.has(key) {
                style.set(key, None);
            }
        }
    }
    for key in levels() {
        if let Some(level) = level_of(theme, key, recipe, far, &comes) {
            style.set(key, Some(js::num(js::round(level))));
        }
    }
    // What came for both sides isn't covered by what one of them had.
    let own: Vec<&str> = comes
        .iter()
        .copied()
        .filter(|key| option(key).is_some_and(|option| option.has_sides))
        .collect();
    let mut made = [false, true]
        .into_iter()
        .fold(with_style(&beside, style), |next, is_dark| {
            with_side(&next, is_dark, own.iter().map(|key| (*key, None)))
        });
    if let Some(style) = made.get_mut("style").and_then(Json::as_object_mut) {
        apart_along(style, &own, |key, was| level_from(was, theme, key, recipe, far, &comes));
    }
    made
}

/// Has what a style says for one side alone and for times of day go along: how strong something is there, by what
/// `level` makes of that, and what `came` for all of them.
fn apart_along(style: &mut Map<String, Json>, came: &[&str], level: impl Fn(&str, f64) -> Option<f64>) {
    let along = |said: &mut Map<String, Json>| {
        for key in levels() {
            if let Some(own) = said.get_mut(key)
                && let Some(level) = level(key, number_of(own))
            {
                *own = js::num(js::round(level));
            }
        }
    };
    let sides = ["light", "dark"];
    for side in sides {
        if let Some(side) = style.get_mut(side).and_then(Json::as_object_mut) {
            along(side);
        }
    }
    let stops = style.get_mut("cycle").and_then(|cycle| cycle.get_mut("stops"));
    let stops = stops.and_then(Json::as_array_mut).into_iter().flatten();
    for stop in stops.filter_map(Json::as_object_mut) {
        along(stop);
        for side in sides {
            if let Some(side) = stop.get_mut(side).and_then(Json::as_object_mut) {
                side.retain(|key, _| !came.contains(&key.as_str()));
            }
        }
    }
}

/// The level of `key` so far on the way. What is new goes with the effect, and all else goes on from what it was.
fn level_of(theme: &Theme, key: &str, recipe: &Recipe, far: f64, coming: &[&str]) -> Option<f64> {
    let was = match style_of(theme).get(key) {
        Some(said) if !said.is_null() => number_of(said),
        _ => usual_of(key),
    };
    level_from(was, theme, key, recipe, far, coming)
}

/// The same where it was as strong as `was`.
fn level_from(was: f64, theme: &Theme, key: &str, recipe: &Recipe, far: f64, coming: &[&str]) -> Option<f64> {
    let keeps = recipe.keeps.unwrap_or(1.0);
    let thing = BEHIND.iter().find(|(level, _)| *level == key).map(|(_, thing)| *thing);
    let along = |end: f64| was + (end - was) * far;
    let has = thing.map_or_else(Vec::new, |thing| all_of(theme, thing));
    if let Some(thing) = thing
        && thing != "glowFrom"
        && !has.is_empty()
        && !coming.contains(&thing)
    {
        return Some(along(was * keeps));
    }
    let Some(goal) = recipe.brings_for(key) else {
        // An effect colors the window, and more than usual of the desktop over that would leave nothing of it to see.
        let usual = usual_of("desktop");
        return (key == "desktop" && was > usual).then(|| along(usual));
    };
    if let Some(thing) = thing
        && let Some(own) = recipe.brings_for(thing)
        && !has.iter().any(|said| own.is(said))
    {
        return coming.contains(&thing).then(|| goal.number() * far);
    }
    Some(along(goal.number()))
}

/// What a theme says as a level, as a number.
fn number_of(said: &Json) -> f64 {
    match said {
        Json::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        Json::String(text) => js::number(text),
        Json::Bool(flag) => f64::from(u8::from(*flag)),
        _ => f64::NAN,
    }
}

/// What `key` is when a theme says nothing, as a number.
fn usual_of(key: &str) -> f64 {
    match option(key).map(|option| option.usual) {
        Some(Usual::Level(level)) => level,
        Some(Usual::Text(text)) => js::number(text),
        Some(Usual::Flag(flag)) => f64::from(u8::from(flag)),
        None => f64::NAN,
    }
}

/// All that `theme` has for `key`, on both sides and for either of them.
fn all_of<'theme>(theme: &'theme Theme, key: &str) -> Vec<&'theme Json> {
    let all = [style_of(theme), side_of(theme, false), side_of(theme, true)]
        .into_iter()
        .filter_map(|part| part.get(key));
    all.filter(|value| value.as_str() != Some("none")).collect()
}

/// Whether `theme` keeps what it has for `key` and doesn't take this `value`: its scene while that is seen, a pattern
/// that it draws, a head that is made for a drawing, and icons that are more than flat.
fn is_kept(theme: &Theme, key: &str, value: Brought) -> bool {
    let style = style_of(theme);
    match key {
        "scene" => !all_of(theme, key).is_empty() && style.get("sceneStrength").and_then(Json::as_f64) != Some(0.0),
        "pattern" => all_of(theme, key).iter().any(|own| own.as_str() == Some("own")),
        "icons" => {
            let usual = option(key).map(|option| option.usual);
            let is_usual = |icons: &Json| matches!(usual, Some(Usual::Text(usual)) if icons.as_str() == Some(usual));
            value == Brought::Text("flat") && all_of(theme, key).iter().any(|icons| !is_usual(icons))
        }
        _ => {
            let has_drawing = style.get("headCover").and_then(Json::as_str) == Some("scene")
                || drawings_of(theme)
                    .keys()
                    .any(|name| part_of_drawing(name) == Part::Bars);
            HEAD.contains(&key) && has_drawing
        }
    }
}
