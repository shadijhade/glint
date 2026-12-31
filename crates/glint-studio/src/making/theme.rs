//! A theme as its file has it, taken apart and put together. Its `style` says only what isn't as Glint comes, and
//! what is taken out of it is as Glint comes again. Nothing here changes the theme that it is given: each gives a
//! new one.

use super::along::{Moved, code_in, goes_along, has_others, is_of_code, put, said_for};
use super::color::each_of;
use super::js;
use super::options::{is_before, place_of};
use super::record::Record;
use glint_model::style::{Drawings, Part as Drawn, Stickers};
use serde_json::{Map, Value as Json, json};
use std::sync::LazyLock;

/// A theme, as its file has it: `glint`, `version`, `name`, and beside others its `style`.
pub type Theme = Map<String, Json>;

/// The colors of the light or the dark side of a theme, by their names. What isn't chosen isn't there.
pub type Palette = Record<String>;

/// All colors as they are seen, with those that Glint works out where the theme names none.
pub type Seen = Record<String>;

/// The most drawings that a theme can have.
#[must_use]
pub fn most_drawings() -> usize {
    if is_before() { 64 } else { Drawings::MOST }
}

/// The most stickers that a theme can have.
#[must_use]
pub fn most_stickers() -> usize {
    if is_before() { 24 } else { Stickers::MOST }
}

/// All colors of both sides of a theme, as they are seen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sides {
    /// Those of its light side.
    pub light: Seen,
    /// Those of its dark side.
    pub dark: Seen,
}

impl Sides {
    /// Those of the side that is dark or light.
    #[must_use]
    pub const fn of(&self, is_dark: bool) -> &Seen {
        if is_dark { &self.dark } else { &self.light }
    }
}

/// What a theme can be taken apart into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// Its colors.
    Colors,
    /// What is behind the window.
    Background,
    /// Corners, lines, depth and glass.
    Shapes,
    /// How files and folders look.
    Files,
    /// The bars and the head over the files.
    Bars,
    /// The fonts.
    Text,
    /// What is stuck onto the window.
    Stickers,
}

impl Part {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Colors => "colors",
            Self::Background => "background",
            Self::Shapes => "shapes",
            Self::Files => "files",
            Self::Bars => "bars",
            Self::Text => "text",
            Self::Stickers => "stickers",
        }
    }

    /// The part that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        PARTS.into_iter().find(|part| part.name() == name)
    }
}

/// All parts, in their order.
pub const PARTS: [Part; 7] = [
    Part::Colors,
    Part::Background,
    Part::Shapes,
    Part::Files,
    Part::Bars,
    Part::Text,
    Part::Stickers,
];

/// The colors that can be grounds of two colors.
pub const FILLS: [&str; 9] = [
    "window",
    "title",
    "sidebar",
    "head",
    "toolbar",
    "preview",
    "accent",
    "selection",
    "glow",
];

/// The colors that are only one.
pub const PLAIN: [&str; 17] = [
    "sheet",
    "panel",
    "card",
    "text",
    "quiet",
    "line",
    "folder",
    "red",
    "orange",
    "yellow",
    "green",
    "teal",
    "blue",
    "purple",
    "pink",
    "patternColor",
    "weatherColor",
];

/// The colors that no Glint had to choose before blends could be more than two colors.
const LATER: [&str; 1] = ["driveBar"];

/// The papers and the lines. A theme can say them as a blend too, and says the color half way through it for who reads
/// only one.
pub const PAPERS: [&str; 4] = ["sheet", "panel", "card", "line"];

/// The colors of the signs, in the order of the wheel.
pub const SIGNS: [&str; 8] = ["red", "orange", "yellow", "green", "teal", "blue", "purple", "pink"];

/// The colors that belong to what is behind the window.
const BEHIND: [&str; 7] = [
    "glow",
    "glowFill",
    "patternColor",
    "weatherColor",
    "scene",
    "pattern",
    "weather",
];

/// The keys beside the style, and the part that each is in.
const BESIDE: [(&str, Part); 8] = [
    ("mode", Part::Colors),
    ("backdrop", Part::Background),
    ("font", Part::Text),
    ("headFont", Part::Text),
    ("codeFont", Part::Text),
    ("numberFont", Part::Text),
    ("textWeight", Part::Text),
    ("stripes", Part::Files),
];

/// Whether `key` is a color that Glint works out from the others as well as anybody could: that of the bars that show
/// how full a drive is, and those of code.
#[must_use]
pub fn is_later(key: &str) -> bool {
    LATER.contains(&key) || is_of_code(key)
}

/// Whether `key` is a color of a side: one of a part of the window, or one of code, as "syntax.keyword".
#[must_use]
pub fn is_color_key(key: &str) -> bool {
    FILLS.contains(&key) || PLAIN.contains(&key) || is_later(key)
}

static NOTHING: LazyLock<Map<String, Json>> = LazyLock::new(Map::new);

/// The object that `key` names in `all`, which can be empty.
fn object_in<'all>(all: &'all Map<String, Json>, key: &str) -> &'all Map<String, Json> {
    all.get(key).and_then(Json::as_object).unwrap_or(&NOTHING)
}

/// The style of `theme`, which can be empty.
#[must_use]
pub fn style_of(theme: &Theme) -> &Map<String, Json> {
    object_in(theme, "style")
}

/// What `theme` has for the light or the dark.
#[must_use]
pub fn side_of(theme: &Theme, is_dark: bool) -> &Map<String, Json> {
    object_in(style_of(theme), side_key(is_dark))
}

/// The key of a side in a style.
#[must_use]
pub const fn side_key(is_dark: bool) -> &'static str {
    if is_dark { "dark" } else { "light" }
}

/// The drawings of `theme` by their names, which can be none.
#[must_use]
pub fn drawings_of(theme: &Theme) -> &Map<String, Json> {
    object_in(style_of(theme), "drawings")
}

/// The colors that `theme` has chosen for the light or the dark, those of code after all others.
#[must_use]
pub fn palette_of(theme: &Theme, is_dark: bool) -> Palette {
    let side = side_of(theme, is_dark);
    let named = side.keys().filter(|key| is_color_key(key));
    let named = named.filter_map(|key| Some((key.clone(), said_for(side, key)?.to_owned())));
    named.chain(code_in(side)).collect()
}

/// The names of all colors that `theme` says for the light or the dark, whether they are colors or not.
#[must_use]
pub fn color_keys(theme: &Theme, is_dark: bool) -> Vec<String> {
    let side = side_of(theme, is_dark);
    let named = side.keys().filter(|key| is_color_key(key)).cloned();
    named.chain(code_in(side).map(|(key, _)| key)).collect()
}

/// `theme` with these keys of its style. One that is `None` is as Glint comes.
#[must_use]
pub fn with_style<Key: Into<String>>(theme: &Theme, style: impl IntoIterator<Item = (Key, Option<Json>)>) -> Theme {
    let mut all = style_of(theme).clone();
    for (key, value) in style {
        let key = key.into();
        match value {
            Some(value) => {
                all.insert(key, value);
            }
            None => {
                all.shift_remove(&key);
            }
        }
    }
    let mut theme = theme.clone();
    theme.insert("style".into(), Json::Object(all));
    theme
}

/// `theme` with one key of its style.
#[must_use]
pub fn with_one(theme: &Theme, key: &str, value: impl Into<Json>) -> Theme {
    with_style(theme, [(key, Some(value.into()))])
}

/// `theme` with this said for one side of it alone. What is `None` there is as it is on both sides.
#[must_use]
pub fn with_side<Key: Into<String>>(
    theme: &Theme,
    is_dark: bool,
    all: impl IntoIterator<Item = (Key, Option<Json>)>,
) -> Theme {
    let mut side = side_of(theme, is_dark).clone();
    for (key, value) in all {
        let key = key.into();
        match value {
            Some(value) => side.insert(key, value),
            None => side.shift_remove(&key),
        };
    }
    let side = (!side.is_empty()).then_some(Json::Object(side));
    with_style(theme, [(side_key(is_dark), side)])
}

/// `theme` with these colors on one side of it. One that is `None` is Glint's own. What the theme says of other times
/// of day and of kinds of places goes along with them.
#[must_use]
pub fn with_colors<Key: Into<String>>(
    theme: &Theme,
    is_dark: bool,
    colors: impl IntoIterator<Item = (Key, Option<String>)>,
) -> Theme {
    let mut side = side_of(theme, is_dark).clone();
    let has_others = has_others(style_of(theme));
    let mut moved = Vec::new();
    for (key, color) in colors {
        let key = key.into();
        if let Some(to) = color.as_ref().filter(|_| has_others && is_color_key(&key)) {
            let from = said_for(&side, &key).map(str::to_owned);
            moved.push(Moved {
                key: key.clone(),
                from,
                to: to.clone(),
            });
        }
        put(&mut side, &key, color.as_deref());
    }
    let side = (!side.is_empty()).then_some(Json::Object(side));
    let mut made = with_style(theme, [(side_key(is_dark), side)]);
    if let Some(style) = made.get_mut("style").and_then(Json::as_object_mut) {
        goes_along(style, is_dark, &moved);
    }
    made
}

/// `theme` with each color that it has chosen changed. `change` hears what it is for and on which side.
#[must_use]
pub fn map_colors(theme: &Theme, mut change: impl FnMut(&str, &str, bool) -> String) -> Theme {
    let mut theme = theme.clone();
    for is_dark in [false, true] {
        let colors: Vec<(String, Option<String>)> = palette_of(&theme, is_dark)
            .iter()
            .map(|(key, fill)| (key.to_owned(), Some(each_of(fill, |color| change(color, key, is_dark)))))
            .collect();
        theme = with_colors(&theme, is_dark, colors);
    }
    theme
}

/// What a drawing by this `name` is for.
#[must_use]
pub fn part_of_drawing(name: &str) -> Part {
    let first = name.split('-').next().unwrap_or_default();
    let is_one = |whole: &[&str]| {
        whole.iter().any(|kind| {
            name == *kind
                || name
                    .strip_prefix(kind)
                    .is_some_and(|side| side == "-dark" || side == "-light")
        })
    };
    if is_one(&["scene", "pattern"]) {
        Part::Background
    } else if is_one(&["head"]) {
        Part::Bars
    } else if ["folder", "file", "place"].contains(&first) || Drawings::is_of_ending(name) {
        Part::Files
    } else if Drawn::of_drawing(name) == Drawn::Shapes {
        Part::Shapes
    } else {
        Part::Stickers
    }
}

/// Which part of a theme the `key` of its style is in. The two sides are in more than one.
#[must_use]
pub fn part_of(key: &str) -> Option<Part> {
    place_of(key)
        .map(|(part, _)| part)
        .or_else(|| (key == "stickers").then_some(Part::Stickers))
}

/// Which part of a theme something is in that is said for the light or the dark alone.
#[must_use]
pub fn part_of_side(key: &str) -> Part {
    if BEHIND.contains(&key) {
        return Part::Background;
    }
    place_of(key).map_or(
        Part::Colors,
        |(part, has_sides)| if has_sides { part } else { Part::Colors },
    )
}

/// `parts` of `theme`, and all the rest as `base` has it. It is called what `base` is.
#[must_use]
pub fn taken(base: &Theme, theme: &Theme, parts: &[Part]) -> Theme {
    let is_taken = |part: Option<Part>| part.is_some_and(|part| parts.contains(&part));
    let of = |part: Option<Part>| if is_taken(part) { theme } else { base };
    let mut style = Map::new();
    for key in style_of(base).keys().chain(style_of(theme).keys()) {
        if ["light", "dark", "drawings"].contains(&key.as_str()) || style.contains_key(key) {
            continue;
        }
        // One that is nothing still has its place, as a key has in a script that names `undefined`.
        style.insert(
            key.clone(),
            style_of(of(part_of(key))).get(key).cloned().unwrap_or(Json::Null),
        );
    }
    style.retain(|_, value| !value.is_null());
    for is_dark in [false, true] {
        let mut side = Map::new();
        for key in side_of(base, is_dark).keys().chain(side_of(theme, is_dark).keys()) {
            if let Some(value) = side_of(of(Some(part_of_side(key))), is_dark)
                .get(key)
                .filter(|_| !side.contains_key(key))
            {
                side.insert(key.clone(), value.clone());
            }
        }
        if !side.is_empty() {
            style.insert(side_key(is_dark).into(), Json::Object(side));
        }
    }
    let mut drawings = Map::new();
    for (from, is_theme) in [(base, false), (theme, true)] {
        for (name, drawing) in drawings_of(from) {
            if is_taken(Some(part_of_drawing(name))) == is_theme {
                drawings.insert(name.clone(), drawing.clone());
            }
        }
    }
    if !drawings.is_empty() {
        style.insert("drawings".into(), Json::Object(drawings));
    }
    let mut made = base.clone();
    for (key, part) in BESIDE {
        match of(Some(part)).get(key) {
            Some(value) => {
                made.insert(key.into(), value.clone());
            }
            None => {
                made.shift_remove(key);
            }
        }
    }
    made.insert("style".into(), Json::Object(style));
    made
}

/// The parts in which two themes look otherwise.
#[must_use]
pub fn differs(one: &Theme, other: &Theme) -> Vec<Part> {
    PARTS
        .into_iter()
        .filter(|part| !is_same(one, &taken(one, other, &[*part])))
        .collect()
}

/// What a part of a theme looks like, as a text.
fn text_of_part(theme: &Theme, part: Part) -> String {
    let mut alone = taken(&plain(""), theme, &[part]);
    alone.shift_remove("mode");
    text_of_look(&alone)
}

/// Whether two themes have this `part` alike, whichever side they ask for.
#[must_use]
pub fn is_alike_in(part: Part, one: &Theme, other: &Theme) -> bool {
    text_of_part(one, part) == text_of_part(other, part)
}

/// Whether two themes look the same, whatever they are called.
#[must_use]
pub fn is_same(one: &Theme, other: &Theme) -> bool {
    text_of_look(one) == text_of_look(other)
}

/// What a theme looks like, as one text: the same for all that look the same.
#[must_use]
pub fn text_of_look(theme: &Theme) -> String {
    fn sorted(value: &Json) -> Json {
        match value {
            Json::Array(list) => Json::Array(list.iter().map(sorted).collect()),
            Json::Object(map) => {
                let mut entries: Vec<(&String, &Json)> = map.iter().collect();
                entries.sort_by(|(one, _), (other, _)| js::order(one, other));
                Json::Object(
                    entries
                        .into_iter()
                        .map(|(key, value)| (key.clone(), sorted(value)))
                        .collect(),
                )
            }
            other => other.clone(),
        }
    }
    let mut look = theme.clone();
    for key in ["name", "author", "about", "tags"] {
        look.shift_remove(key);
    }
    if look.get("style").is_none_or(Json::is_null) {
        look.insert("style".into(), json!({}));
    }
    js::stringify(&sorted(&Json::Object(look)))
}

/// Glint as it comes.
#[must_use]
pub fn plain(name: &str) -> Theme {
    js::object([
        ("glint", Some(json!("theme"))),
        ("version", Some(json!(1))),
        ("name", Some(json!(name))),
    ])
}

/// The theme that `value` is, if it is an object.
#[must_use]
pub fn theme_of(value: &Json) -> Option<Theme> {
    value.as_object().cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(value: Json) -> Theme {
        match value {
            Json::Object(theme) => theme,
            other => panic!("no theme: {other}"),
        }
    }

    fn dusk() -> Theme {
        theme(json!({
            "glint": "theme", "version": 1, "name": "Dusk", "mode": "dark", "font": "Inter", "stripes": true,
            "style": {
                "corners": "round", "icons": "line", "head": "large", "glowStrength": 80, "stickers": [{"art": "moon"}],
                "light": {"window": "#ffffff to #eeeeee at 90", "text": "#111111", "scene": "own", "glow": "#ffcc00"},
                "dark": {"window": "#101820", "accent": "#3366ff", "patternColor": "#223344"},
                "drawings": {"scene": "<svg a/>", "head-dark": "<svg b/>", "folder-music": "<svg c/>", "moon": "<svg d/>"},
            },
        }))
    }

    #[test]
    fn a_theme_gets_keys_of_its_style_and_colors_of_a_side() {
        let plain = plain("New");
        assert_eq!(
            js::stringify(&Json::Object(plain.clone())),
            r#"{"glint":"theme","version":1,"name":"New"}"#
        );
        let made = with_colors(
            &with_one(&plain, "corners", "round"),
            true,
            [("window", Some("#101820".to_owned()))],
        );
        assert_eq!(
            Json::Object(made.clone()),
            json!({"glint": "theme", "version": 1, "name": "New", "style": {"corners": "round", "dark": {"window": "#101820"}}})
        );
        let back = with_colors(&with_style(&made, [("corners", None)]), true, [("window", None)]);
        assert_eq!(
            Json::Object(back),
            json!({"glint": "theme", "version": 1, "name": "New", "style": {}})
        );
        assert_eq!(
            palette_of(&dusk(), false).keys().collect::<Vec<_>>(),
            ["window", "text", "glow"]
        );
        let darker = map_colors(&dusk(), |color, key, is_dark| {
            if key == "window" && !is_dark {
                "#000000".into()
            } else {
                color.to_owned()
            }
        });
        assert_eq!(side_of(&darker, false)["window"], "#000000");
        assert_eq!(side_of(&darker, true), side_of(&dusk(), true));
    }

    #[test]
    fn a_part_of_a_theme_is_taken_with_all_that_belongs_to_it() {
        assert_eq!(
            [
                "scene",
                "pattern-dark",
                "head",
                "head-light",
                "folder-music",
                "file",
                "place-home",
                "moon",
                "scene-x"
            ]
            .map(part_of_drawing),
            [
                Part::Background,
                Part::Background,
                Part::Bars,
                Part::Bars,
                Part::Files,
                Part::Files,
                Part::Files,
                Part::Stickers,
                Part::Stickers
            ]
        );
        assert_eq!(
            [
                part_of("corners"),
                part_of("stickers"),
                part_of("light"),
                part_of("toString")
            ],
            [Some(Part::Shapes), Some(Part::Stickers), None, None]
        );
        let base = plain("Base");
        let background = taken(&base, &dusk(), &[Part::Background]);
        assert_eq!(
            js::stringify(&Json::Object(background)),
            r##"{"glint":"theme","version":1,"name":"Base","style":{"glowStrength":80,"light":{"scene":"own","glow":"#ffcc00"},"dark":{"patternColor":"#223344"},"drawings":{"scene":"<svg a/>"}}}"##
        );
        let colors = taken(&base, &dusk(), &[Part::Colors, Part::Text, Part::Files]);
        assert_eq!(
            js::stringify(&Json::Object(colors)),
            r##"{"glint":"theme","version":1,"name":"Base","mode":"dark","font":"Inter","stripes":true,"style":{"icons":"line","light":{"window":"#ffffff to #eeeeee at 90","text":"#111111"},"dark":{"window":"#101820","accent":"#3366ff"},"drawings":{"folder-music":"<svg c/>"}}}"##
        );
        assert_eq!(differs(&base, &dusk()), PARTS);
        assert_eq!(differs(&dusk(), &with_one(&dusk(), "corners", "soft")), [Part::Shapes]);
        assert!(is_alike_in(
            Part::Colors,
            &dusk(),
            &with_one(&dusk(), "corners", "soft")
        ));
        assert!(!is_alike_in(
            Part::Shapes,
            &dusk(),
            &with_one(&dusk(), "corners", "soft")
        ));
    }

    #[test]
    fn themes_look_the_same_whatever_they_are_called_and_however_they_are_written() {
        let other = theme(json!({
            "version": 1.0, "glint": "theme", "name": "Another", "author": "Somebody", "tags": ["x"],
            "style": {"dark": {"window": "#101820"}, "glowStrength": 80.0},
        }));
        let one = theme(
            json!({"glint": "theme", "version": 1, "name": "One", "style": {"glowStrength": 80, "dark": {"window": "#101820"}}}),
        );
        assert!(is_same(&one, &other));
        assert_eq!(
            text_of_look(&one),
            r##"{"glint":"theme","style":{"dark":{"window":"#101820"},"glowStrength":80},"version":1}"##
        );
        assert_eq!(text_of_look(&plain("x")), r#"{"glint":"theme","style":{},"version":1}"#);
        assert!(!is_same(&one, &plain("One")));
    }
}
