//! What goes along when a look gets other colors. Beside the colors that every Glint reads, a theme can say the blends
//! of several colors that they stand for, the colors of code, those of other times of day and those of kinds of places.
//! They would stay as they were, and Glint would go on drawing them.

use super::color::{
    Lch, color_of, colors_of, distance, each_of, fill_of, is_blend, lch_of, middle, mixed, text_of, way_round,
};
use super::js::{larger, smaller};
use super::math::{atan2, cos, hypot2, sin};
use super::palette::room_for;
use super::theme::{FILLS, PAPERS, side_key};
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Map, Value as Json};
use std::f64::consts::PI;

/// Each color that a theme can say as a blend too, and the name that it says that by.
const WHOLE: [(&str, &str); 13] = [
    ("window", "windowFill"),
    ("title", "titleFill"),
    ("sidebar", "sidebarFill"),
    ("sheet", "sheetFill"),
    ("head", "headFill"),
    ("toolbar", "toolbarFill"),
    ("preview", "previewFill"),
    ("panel", "panelFill"),
    ("card", "cardFill"),
    ("accent", "accentFill"),
    ("selection", "selectionFill"),
    ("line", "lineFill"),
    ("glow", "glowFill"),
];

/// What the names of the colors of code begin with, and what they are under among the colors of a side.
const CODE: &str = "syntax.";
const SYNTAX: &str = "syntax";

/// With less color than this, a color has no place on the wheel.
const GRAY: f64 = 0.004;

/// A color that is as near as this to another is that color.
const SAME: f64 = 0.1;

/// A color that gets lighter or darker by more than this is another one: no blend goes along with it.
const FAR: f64 = 0.3;

/// The name that a theme says the blend of `key` by, where that can be one.
#[must_use]
pub fn whole_key(key: &str) -> Option<&'static str> {
    WHOLE.iter().find(|(name, _)| *name == key).map(|(_, whole)| *whole)
}

/// The color that a theme says the blend `key` of.
#[must_use]
pub fn color_of_whole(key: &str) -> Option<&'static str> {
    WHOLE.iter().find(|(_, whole)| *whole == key).map(|(name, _)| *name)
}

/// The colors of code that one side of a theme names: "syntax.keyword" and what that is.
pub fn code_in(side: &Map<String, Json>) -> impl Iterator<Item = (String, String)> + '_ {
    let all = side.get(SYNTAX).and_then(Json::as_object).into_iter().flatten();
    all.filter_map(|(name, color)| Some((format!("{CODE}{name}"), color.as_str()?.to_owned())))
}

/// Whether `key` is a color of code.
#[must_use]
pub fn is_of_code(key: &str) -> bool {
    key.starts_with(CODE)
}

/// What `side` says for the color `key`: the blend, for a ground that is one.
#[must_use]
pub fn said_for<'side>(side: &'side Map<String, Json>, key: &str) -> Option<&'side str> {
    let blend = || {
        let whole = whole_key(key).filter(|_| FILLS.contains(&key))?;
        side.get(whole).and_then(Json::as_str).filter(|text| is_blend(text))
    };
    blend().or_else(|| side.get(key).and_then(Json::as_str))
}

/// Says `color` for `key` among the colors of a side. A blend that not every Glint draws is said twice: as the nearest
/// that they all do, and as it is under a name of its own. `None` is Glint's own.
pub fn put(side: &mut Map<String, Json>, key: &str, color: Option<&str>) {
    if let Some(name) = key.strip_prefix(CODE) {
        return put_code(side, name, color);
    }
    let was = side.get(key).and_then(Json::as_str).map(str::to_owned);
    let whole = whole_key(key).and_then(|whole| Some((whole, side.get(whole).and_then(Json::as_str)?.to_owned())));
    let Some(color) = color else {
        side.shift_remove(key);
        if let Some((whole, _)) = whole {
            side.shift_remove(whole);
        }
        return;
    };
    let is_paper = PAPERS.contains(&key);
    if let Some(name) = whole_key(key)
        && (is_blend(color) || (is_paper && fill_of(color).to.is_some()))
    {
        let nearest = if is_paper {
            middle(color)
        } else {
            text_of(&fill_of(color))
        };
        side.insert(key.to_owned(), Json::from(nearest));
        side.insert(name.to_owned(), Json::from(color));
        return;
    }
    side.insert(key.to_owned(), Json::from(color));
    let Some((whole, blend)) = whole.filter(|_| was.as_deref() != Some(color)) else {
        return;
    };
    // Only a paper is still told by the color that it had. The blend of a ground is the ground itself.
    let moved = was
        .filter(|_| is_paper)
        .and_then(|was| blend_along(&blend, &was, color));
    match moved {
        Some(moved) => side.insert(whole.to_owned(), Json::from(moved)),
        None => side.shift_remove(whole),
    };
}

fn put_code(side: &mut Map<String, Json>, name: &str, color: Option<&str>) {
    let mut all = side.get(SYNTAX).and_then(Json::as_object).cloned().unwrap_or_default();
    match color {
        Some(color) => all.insert(name.to_owned(), Json::from(color)),
        None => all.shift_remove(name),
    };
    if all.is_empty() {
        side.shift_remove(SYNTAX);
    } else {
        side.insert(SYNTAX.to_owned(), Json::Object(all));
    }
}

/// `color` moved as another was moved, from `was` to `is`: turned by as much on the wheel, and as much stronger or
/// paler. One that is only of the same kind doesn't get as much lighter or darker.
#[must_use]
pub fn along(color: &str, was: Lch, is: Lch, is_ground: bool) -> String {
    if was == is {
        return color.to_owned();
    }
    let own = lch_of(color);
    let has_place = was.c >= GRAY;
    let part = if distance(color, &color_of(was)) < SAME {
        1.0
    } else {
        0.3
    };
    let less = if has_place { smaller(1.0, is.c / was.c) } else { 1.0 };
    let more = larger(0.0, is.c - was.c) * if has_place { smaller(1.0, own.c / was.c) } else { 1.0 };
    let turn = if has_place && is.c >= GRAY {
        way_round(was.h, is.h)
    } else {
        0.0
    };
    let [from, to] = [own.h + turn, is.h].map(|h| h * PI / 180.0);
    let a = own.c * less * cos(from) + more * cos(to);
    let b = own.c * less * sin(from) + more * sin(to);
    let mut moved = Lch {
        l: smaller(1.0, larger(0.0, own.l + (is.l - was.l) * part)),
        c: hypot2(a, b),
        h: atan2(b, a) * 180.0 / PI,
    };
    if is_ground {
        moved.l = room_for(moved);
    }
    color_of(moved)
}

/// `fill` with each of its colors gone along as the middle of `from` went to that of `to`.
fn all_as(fill: &str, from: &str, to: &str) -> String {
    let [was, is] = [from, to].map(|fill| lch_of(&middle(fill)));
    each_of(fill, |color| along(color, was, is, false))
}

/// The blend with each of its colors gone along, unless the color became another one altogether.
fn blend_along(blend: &str, from: &str, to: &str) -> Option<String> {
    let [was, is] = [from, to].map(|fill| lch_of(&middle(fill)).l);
    ((was - is).abs() <= FAR).then(|| all_as(blend, from, to))
}

/// The color that is so far along some that stand in a row, from 0 to 1.
fn color_at(all: &[String], far: f64) -> String {
    let place = far * nearest_f64(all.len().saturating_sub(1));
    let first = saturating_usize(place.floor());
    let of = |nth: usize| all.get(nth).or_else(|| all.last()).map_or("", String::as_str);
    mixed(of(first), of(first + 1), place.fract())
}

/// What is so far on the way from one ground to another, where one of them is a blend: that one, or the nearer of two,
/// with each of its colors on its way between what the two have there. `way` gives what is between two colors.
#[must_use]
pub fn blend_between(one: &str, other: &str, far: f64, way: impl Fn(&str, &str, f64) -> String) -> Option<String> {
    let is_first = is_blend(one) && (far < 0.5 || !is_blend(other));
    if !is_first && !is_blend(other) {
        return None;
    }
    let (shape, beside) = if is_first { (one, other) } else { (other, one) };
    let beside = colors_of(beside);
    let last = nearest_f64(colors_of(shape).len().saturating_sub(1)).max(1.0);
    let mut nth = 0_usize;
    Some(each_of(shape, |color| {
        let there = color_at(&beside, nearest_f64(nth) / last);
        nth += 1;
        if is_first {
            way(color, &there, far)
        } else {
            way(&there, color, far)
        }
    }))
}

/// A color of a side that has become another one.
pub struct Moved {
    /// What it is for.
    pub key: String,
    /// What it was, if the side named it.
    pub from: Option<String>,
    /// What it is now.
    pub to: String,
}

/// Whether a style has colors for other times of day or for kinds of places.
#[must_use]
pub fn has_others(style: &Map<String, Json>) -> bool {
    style.contains_key("cycle") || style.contains_key("moods")
}

/// Has the colors of other times of day and those of kinds of places go along with the ones that `moved` on one side
/// of the look.
pub fn goes_along(style: &mut Map<String, Json>, is_dark: bool, moved: &[Moved]) {
    if let Some(stops) = style
        .get_mut("cycle")
        .and_then(|cycle| cycle.get_mut("stops"))
        .and_then(Json::as_array_mut)
    {
        for one in moved {
            let sides = stops
                .iter_mut()
                .filter_map(|stop| stop.get_mut(side_key(is_dark))?.as_object_mut());
            all_along(sides.collect(), one, |side, color| put(side, &one.key, Some(color)));
        }
    }
    if let Some(moods) = style.get_mut("moods").and_then(Json::as_object_mut) {
        for one in moved.iter().filter(|one| one.from.is_some()) {
            let moods = moods.values_mut().filter_map(Json::as_object_mut);
            // Every Glint that reads a mood draws blends, and so there it is said once.
            all_along(moods.collect(), one, |mood, color| {
                mood.insert(one.key.clone(), Json::from(color));
            });
        }
    }
}

/// Has the color `one` in each of `sides` go along with it. Where the look named none before, they stay around the new
/// one as they were around the middle of them all. `say` puts it there.
fn all_along(sides: Vec<&mut Map<String, Json>>, one: &Moved, say: impl Fn(&mut Map<String, Json>, &str)) {
    let own: Vec<Option<String>> = sides
        .iter()
        .map(|side| said_for(side, &one.key).map(str::to_owned))
        .collect();
    let Some(from) = one.from.clone().or_else(|| mean_of(own.iter().flatten())) else {
        return;
    };
    for (side, was) in sides.into_iter().zip(own) {
        if let Some(was) = was {
            say(side, &all_as(&was, &from, &one.to));
        }
    }
}

/// The color in the middle of some.
fn mean_of<'all>(all: impl Iterator<Item = &'all String>) -> Option<String> {
    let mut mean: Option<(String, usize)> = None;
    for color in all.flat_map(|fill| colors_of(fill)) {
        mean = Some(match mean {
            None => (color, 1),
            Some((so_far, many)) => {
                let share = 1.0 / nearest_f64(many + 1);
                (mixed(&so_far, &color, share), many + 1)
            }
        });
    }
    mean.map(|(color, _)| color)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::theme::{Theme, plain, side_of, style_of, with_colors, with_style};
    use serde_json::json;

    const DUSK: &str = "oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135";

    fn side(said: &Json) -> Map<String, Json> {
        said.as_object().cloned().expect("colors")
    }

    fn after(said: &Json, key: &str, color: Option<&str>) -> Json {
        let mut side = side(said);
        put(&mut side, key, color);
        Json::Object(side)
    }

    #[test]
    fn a_blend_is_said_twice_and_goes_when_its_ground_becomes_another() {
        let with_blend = json!({ "text": "#ffffff", "window": "#1b1030 to #ff4d8d at 135", "windowFill": DUSK });
        assert_eq!(after(&json!({ "text": "#ffffff" }), "window", Some(DUSK)), with_blend);
        assert_eq!(said_for(&side(&with_blend), "window"), Some(DUSK));
        // The same again changes nothing, and another color is all there is then.
        assert_eq!(
            after(&with_blend, "window", Some("#1b1030 to #ff4d8d at 135")),
            with_blend
        );
        assert_eq!(
            after(&with_blend, "window", Some("#101820")),
            json!({ "text": "#ffffff", "window": "#101820" })
        );
        assert_eq!(after(&with_blend, "window", None), json!({ "text": "#ffffff" }));
        // One of two colors with a straight way between them needs no second name, but where only one can stand.
        assert_eq!(
            after(&json!({}), "window", Some("#1b1030 to #ff4d8d")),
            json!({ "window": "#1b1030 to #ff4d8d" })
        );
        assert_eq!(
            after(&json!({}), "card", Some("#000000 to #ffffff")),
            json!({ "card": middle("#000000 to #ffffff"), "cardFill": "#000000 to #ffffff" })
        );
    }

    #[test]
    fn the_blend_of_a_paper_goes_along_with_its_color_until_that_is_another_one() {
        let paper = after(&json!({}), "sheet", Some("#f8f4ec to #ece4f4 at 90"));
        let warmer = after(&paper, "sheet", Some("#fbeedb"));
        let blend = warmer["sheetFill"].as_str().expect("a blend");
        assert_eq!(warmer["sheet"], "#fbeedb");
        assert!(distance(&middle(blend), "#fbeedb") < 0.02, "{blend}");
        assert_eq!(fill_of(blend).at, Some(90.0));
        assert_eq!(after(&paper, "sheet", Some("#101418")), json!({ "sheet": "#101418" }));
    }

    #[test]
    fn the_colors_of_code_stand_together() {
        let code = after(&json!({ "text": "#ffffff" }), "syntax.keyword", Some("#ff4d8d"));
        assert_eq!(code, json!({ "text": "#ffffff", "syntax": { "keyword": "#ff4d8d" } }));
        assert_eq!(
            code_in(&side(&code)).collect::<Vec<_>>(),
            [("syntax.keyword".to_owned(), "#ff4d8d".to_owned())]
        );
        assert_eq!(after(&code, "syntax.string", None), code);
        assert_eq!(after(&code, "syntax.keyword", None), json!({ "text": "#ffffff" }));
    }

    const LIGHTS: &str = "radial(#4080ff, #1b1030 at 25% 20%)";

    fn day() -> Theme {
        let night = json!({ "window": "#101830", "accent": "#4080ff" });
        with_style(
            &plain("Day"),
            [
                ("dark", Some(json!({ "accent": "#4080ff" }))),
                (
                    "cycle",
                    Some(json!({ "stops": [
                        { "hour": 6, "dark": { "window": "#302030", "glow": "#ff8040" }, "light": { "window": "#fff0e0" } },
                        { "hour": 20, "dark": night },
                    ] })),
                ),
                (
                    "moods",
                    Some(json!({ "music": { "accent": LIGHTS, "scene": "city" }, "code": { "head": "#203040" } })),
                ),
            ],
        )
    }

    #[test]
    fn other_times_of_day_and_kinds_of_places_get_the_color_too() {
        let made = with_colors(&day(), true, [("accent", Some("#40c060".to_owned()))]);
        let style = style_of(&made);
        assert_eq!(style["cycle"]["stops"][1]["dark"]["accent"], "#40c060");
        assert_eq!(style["cycle"]["stops"][1]["dark"]["window"], "#101830");
        assert_eq!(style["cycle"]["stops"][0], style_of(&day())["cycle"]["stops"][0]);
        // A mood says a blend by the name of the color itself.
        let accent = style["moods"]["music"]["accent"].as_str().expect("a color");
        assert_eq!(colors_of(accent)[0], "#40c060");
        assert!(accent.starts_with("radial("), "{accent}");
        assert_eq!(style["moods"]["music"], json!({ "accent": accent, "scene": "city" }));
        assert_eq!(style["moods"]["code"], json!({ "head": "#203040" }));
    }

    #[test]
    fn where_a_look_named_no_color_before_the_times_of_day_stay_around_the_new_one() {
        let made = with_colors(&day(), true, [("window", Some("#103020".to_owned()))]);
        let stops = &style_of(&made)["cycle"]["stops"];
        let windows = [0, 1].map(|nth| stops[nth]["dark"]["window"].as_str().expect("a color"));
        // Both are green by now, and the morning is still lighter and redder than the evening.
        for window in windows {
            assert!(distance(window, "#103020") < 0.15, "{window}");
        }
        let [morning, evening] = windows.map(lch_of);
        assert!(morning.l > evening.l, "{windows:?}");
        assert_eq!(stops[0]["light"], json!({ "window": "#fff0e0" }));
        // What a side doesn't say any more is said for no time of day either way.
        let without = with_colors(&day(), true, [("accent", None)]);
        assert_eq!(style_of(&without)["cycle"], style_of(&day())["cycle"]);
        assert_eq!(side_of(&without, true).get("accent"), None);
    }

    #[test]
    fn between_two_grounds_each_color_of_a_blend_goes_to_what_the_other_has_there() {
        let way = |one: &str, other: &str, far: f64| mixed(one, other, far);
        let between = |far| blend_between(DUSK, "#000000 to #ffffff at 135", far, way).expect("a blend");
        assert_eq!(between(0.0), DUSK);
        assert_eq!(
            colors_of(&between(1.0)),
            ["#000000", &mixed("#000000", "#ffffff", 0.5), "#ffffff"]
        );
        assert_eq!(blend_between("#102030", DUSK, 1.0, way).as_deref(), Some(DUSK));
        assert_eq!(blend_between("#102030", "#000000 to #ffffff", 0.5, way), None);
    }
}
