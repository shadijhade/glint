//! The options that a child gets, what can't be together among them, and what becomes of what was drawn for its parent.

use super::bud::{Change, Options, World};
use crate::making::check::text_of;
use crate::making::color::{Lch, changed, color_of, colors_of, contrast, each_of, is_dark, lch_of, middle, way_round};
use crate::making::js;
use crate::making::mix::is_smeared;
use crate::making::modes::{of, says, sides_of, whole_of};
use crate::making::options::{Usual, option};
use crate::making::record::Record;
use crate::making::signs::joined;
use crate::making::theme::{
    Part, Theme, drawings_of, part_of, part_of_drawing, side_of, style_of, with_colors, with_one, with_style,
};
use serde_json::{Map, Value as Json, json};

/// The options that stand beside the style of a theme.
pub const BESIDE: [(&str, Part); 3] = [("font", Part::Text), ("headFont", Part::Text), ("stripes", Part::Files)];

/// The part of an option that stands beside the style.
fn part_beside(key: &str) -> Option<Part> {
    BESIDE.iter().find(|(name, _)| *name == key).map(|(_, part)| *part)
}

fn part_of_option(key: &str) -> Part {
    part_beside(key).or_else(|| part_of(key)).unwrap_or(Part::Background)
}

/// What an option is when a theme says nothing, if that is known.
fn usual_of(key: &str) -> Option<Json> {
    option(key).map(|option| match option.usual {
        Usual::Text(text) => Json::from(text),
        Usual::Level(level) => js::num(level),
        Usual::Flag(flag) => Json::from(flag),
    })
}

/// What an option is in a theme, also where the theme says nothing about it.
#[must_use]
pub fn value_of(theme: &Theme, key: &str) -> Json {
    let from = if part_beside(key).is_some() {
        theme
    } else {
        style_of(theme)
    };
    let said = from.get(key).filter(|value| !value.is_null());
    said.cloned()
        .or_else(|| usual_of(key))
        .unwrap_or_else(|| Json::from(""))
}

/// What an option counts as where it is reckoned with.
#[must_use]
pub fn number_of(value: &Json) -> f64 {
    match value {
        Json::Null => 0.0,
        Json::Bool(flag) => f64::from(u8::from(*flag)),
        Json::Number(number) => number.as_f64().unwrap_or(f64::NAN),
        other => js::number(&text_of(other)),
    }
}

/// How round each part of the window is by itself.
pub const CORNERS: [&str; 6] = [
    "cornerRows",
    "cornerTabs",
    "cornerControls",
    "cornerPanels",
    "cornerSheet",
    "cornerBar",
];

/// Whether some of these `drawings` are for a part of a theme.
#[must_use]
pub fn is_drawn(part: Part, drawings: &Map<String, Json>) -> bool {
    drawings.keys().any(|name| part_of_drawing(name) == part)
}

fn has_head_art(theme: &Theme) -> bool {
    is_drawn(Part::Bars, drawings_of(theme))
}

/// What a theme says of itself: the keys of its style, and those that stand beside it.
struct Said<'theme>(&'theme Theme);

impl Said<'_> {
    fn get(&self, key: &str) -> Option<&Json> {
        style_of(self.0).get(key).or_else(|| self.0.get(key))
    }

    /// Whether it says this `value` for `key` itself.
    fn is(&self, key: &str, value: &str) -> bool {
        self.get(key).is_some_and(|said| said == value)
    }

    /// Whether what it says for `key` has one of these `words` in it.
    fn has(&self, key: &str, words: [&str; 2]) -> bool {
        let said = self.get(key).and_then(Json::as_str).unwrap_or_default();
        words.iter().any(|word| said.contains(word))
    }

    /// The level `key`, which is 50 where it says nothing.
    fn level(&self, key: &str) -> f64 {
        self.get(key).map_or(50.0, number_of)
    }

    /// The color of one side for `key`, which is no text at all where it names none.
    fn color(&self, is_dark_side: bool, key: &str) -> &str {
        side_of(self.0, is_dark_side)
            .get(key)
            .and_then(Json::as_str)
            .unwrap_or_default()
    }

    /// Whether the head has a color of its own, on whichever side.
    fn has_head(&self) -> bool {
        [false, true].iter().any(|side| !self.color(*side, "head").is_empty())
    }

    /// Whether the cards of a side are too far from its sheet in light to be papers on it.
    fn has_shelf(&self) -> bool {
        [false, true].iter().any(|side| {
            let (card, sheet) = (self.color(*side, "card"), self.color(*side, "sheet"));
            !card.is_empty() && !sheet.is_empty() && contrast(card, sheet) > 1.6
        })
    }

    /// Whether light files are in a dark window on this side, or dark ones in a light window.
    fn is_framed(&self, is_dark_side: bool) -> bool {
        let (window, sheet) = (self.color(is_dark_side, "window"), self.color(is_dark_side, "sheet"));
        !window.is_empty() && !sheet.is_empty() && is_dark(&middle(window)) != is_dark(sheet)
    }

    /// Whether files can be read on the window itself.
    fn is_calm(&self) -> bool {
        !is_strong(self.color(false, "window")) && !self.is_framed(false) && !self.is_framed(true)
    }
}

fn is_strong(fill: &str) -> bool {
    !fill.is_empty() && colors_of(fill).iter().any(|color| lch_of(color).c > 0.06)
}

/// What there is instead of what can't be: an option, and what it says then.
type Instead = Option<(&'static str, Json)>;

/// Says what is there instead, if some of the options of a theme that is seen on these sides can't be together.
type Rule = fn(&Said<'_>, &[bool]) -> Instead;

/// `value` for `key`, where something `is` that can't be.
fn when(is: bool, key: &'static str, value: impl Into<Json>) -> Instead {
    is.then(|| (key, value.into()))
}

const RULES: [Rule; 17] = [
    |said, _| when(said.is("lines", "none") && said.is("depth", "none"), "depth", "soft"),
    |said, _| when(said.is("rows", "ruled") && said.is("lines", "none"), "rows", "plain"),
    // What is seen under the files has to be nearly as calm as a sheet.
    |said, _| when(said.is("sheet", "open") && !said.is_calm(), "sheet", "joined"),
    |said, _| when(said.level("seeThrough") > 15.0 && !said.is_calm(), "seeThrough", 0),
    // Text is hard to read on a paper that is as strong as a poster.
    |said, _| {
        when(
            !said.is("rows", "cards") && is_strong(said.color(false, "sheet")),
            "rows",
            "cards",
        )
    },
    // The color of cards can be the wood of a shelf, which nobody can write on.
    |said, _| when(said.is("rows", "cards") && said.has_shelf(), "rows", "plain"),
    |said, _| {
        when(
            said.has("tiles", ["card", "polaroid"]) && said.has_shelf(),
            "tiles",
            "shelf",
        )
    },
    |said, _| when(said.is("sheet", "open") && said.is("tabs", "folder"), "tabs", "top"),
    // The lines of a screen and dark edges look like dirt on paper.
    |said, sides| {
        let is_on_paper = sides.contains(&false) || said.is_framed(true);
        when(said.has("film", ["scan", "vignette"]) && is_on_paper, "film", "none")
    },
    |said, _| {
        when(
            said.is("scene", "clouds") && said.level("glowStrength") > 45.0,
            "glowStrength",
            45,
        )
    },
    // A pattern that was drawn to be seen between islands is under words where there are none, and under tabs.
    |said, _| {
        let is_beside = said.get("tabs").is_none_or(|tabs| tabs == "sidebar");
        let is_under_words = !said.is("sheet", "islands") || !is_beside;
        let is_strong = said.is("pattern", "own") && said.level("patternStrength") > 45.0;
        when(is_strong && is_under_words, "patternStrength", 45)
    },
    |said, _| {
        let is_filled = said.get("barFill").is_some_and(says);
        when(said.is("barShape", "flat") && is_filled, "barFill", "panel")
    },
    |said, _| when(is_smeared(said.0), "headWeight", "thin"),
    |said, _| when(said.is("head", "small") && has_head_art(said.0), "head", "regular"),
    |said, _| {
        when(
            said.is("headAlign", "center") && has_head_art(said.0),
            "headAlign",
            "start",
        )
    },
    // The words on a head fit its own color, which a picture would hide. In the reef, fish swim over the words.
    |said, _| {
        let has_scene = said.get("scene").is_some_and(says) && !said.is("scene", "reef");
        let is_plain = !has_scene || said.has_head();
        when(
            said.is("headCover", "scene") && is_plain && !has_head_art(said.0),
            "headCover",
            "none",
        )
    },
    |said, _| {
        let is_hidden = said.has_head() && has_head_art(said.0);
        when(said.is("headCover", "scene") && is_hidden, "headCover", "none")
    },
];

/// `theme` with the options that a child gets, in all parts that are `free`.
#[must_use]
pub fn dressed(theme: &Theme, change: &Change, free: &[Part]) -> Theme {
    let mut said = change.options.clone();
    said.retain(|key, _| free.contains(&part_of_option(key)));
    let is_new = |key: &str| {
        said.get(key)
            .is_some_and(|value| !js::same(value, &value_of(theme, key)))
    };
    let mut made = with_options(theme, &said);
    if is_new("corners") {
        made = with_options(
            &made,
            &CORNERS.map(|key| (key.to_owned(), json!(""))).into_iter().collect(),
        );
    }
    if is_new("icons") {
        made = without_drawings(&made, Part::Files);
    }
    if change.is_other {
        made = without_art(made, free);
    }
    if let Some(world) = &change.world {
        made = moved_into(&made, world, free);
    }
    joined(&made, theme, &[])
}

/// `theme` without what can't be together, in all parts that are `free`. What a parent has too was made on purpose.
#[must_use]
pub fn settled(theme: Theme, parents: &[&Theme], free: &[Part]) -> Theme {
    let instead_in = |one: &Theme, rule: &Rule| rule(&Said(one), sides_of(one));
    let mut made = theme;
    for rule in &RULES {
        let Some((key, value)) = instead_in(&made, rule) else {
            continue;
        };
        if parents.iter().any(|parent| instead_in(parent, rule).is_some()) {
            continue;
        }
        if free.contains(&part_of_option(key)) {
            made = with_options(&made, &js::object([(key, Some(value))]));
        }
    }
    if free.contains(&Part::Background) {
        well_lit(made, parents)
    } else {
        made
    }
}

/// `theme` with a light on its dark side that doesn't make mud of the window, unless a parent has it so.
fn well_lit(theme: Theme, parents: &[&Theme]) -> Theme {
    let night = night_of(&theme);
    let light = night.light.as_deref().unwrap_or_default();
    if light.is_empty() || parents.iter().any(|parent| night_of(parent) == night) {
        return theme;
    }
    let ground = lch_of(&middle(&night.window));
    let is_warm = ground.c > 0.02 && way_round(ground.h, 45.0).abs() < 65.0;
    let lit = each_of(light, |color| {
        let h = lch_of(color).h;
        let to = if is_warm && h > 95.0 && h < 200.0 {
            75.0
        } else if h > 95.0 && h < 148.0 {
            if h < 118.0 { 80.0 } else { 150.0 }
        } else {
            return color.to_owned();
        };
        changed(color, |lch| Lch { h: to, ..lch })
    });
    if lit == light {
        theme
    } else {
        with_colors(&with_one(&theme, "glowFrom", "own"), true, [("glow", Some(lit))])
    }
}

/// What the dark side of a theme has behind its files.
#[derive(PartialEq)]
struct Night {
    window: String,
    /// The light behind the window, if that isn't the light of the folder.
    light: Option<String>,
}

/// The window on the dark side of a theme and the light behind it, if that isn't the light of the folder.
fn night_of(theme: &Theme) -> Night {
    let dark = Record::of_texts(side_of(theme, true));
    let light = match style_of(theme).get("glowFrom").and_then(Json::as_str) {
        Some("own") => dark.get("glow").or_else(|| dark.get("accent")),
        Some("accent") => dark.get("accent"),
        _ => None,
    };
    Night {
        light: light.cloned(),
        window: of(&whole_of(&dark, true), "window").to_owned(),
    }
}

/// `theme` with these options. It doesn't say what is as Glint comes, and "" is that too.
fn with_options(theme: &Theme, options: &Options) -> Theme {
    let mut beside = theme.clone();
    let mut inside: Vec<(&str, Option<Json>)> = Vec::new();
    for (key, value) in options {
        let is_usual = value == "" || usual_of(key).is_some_and(|usual| js::same(value, &usual));
        if part_beside(key).is_none() {
            inside.push((key, (!is_usual).then(|| value.clone())));
        } else if is_usual {
            beside.shift_remove(key);
        } else {
            beside.insert(key.clone(), value.clone());
        }
    }
    with_style(&beside, inside)
}

/// `theme` without its own drawings for a part of it.
fn without_drawings(theme: &Theme, part: Part) -> Theme {
    let mut all = drawings_of(theme).clone();
    all.retain(|name, _| part_of_drawing(name) != part);
    with_style(theme, [("drawings", (!all.is_empty()).then_some(Json::Object(all)))])
}

/// `theme` without what was drawn for its head, and without what is stuck on it.
fn without_art(theme: Theme, free: &[Part]) -> Theme {
    let bare = if free.contains(&Part::Bars) {
        with_style(&without_drawings(&theme, Part::Bars), [("emblem", None)])
    } else {
        theme
    };
    if free.contains(&Part::Stickers) {
        with_style(&bare, [("stickers", None)])
    } else {
        bare
    }
}

/// How large a guest is in each head that has room for one.
const GUESTS: [(&str, u8); 3] = [("large", 76), ("huge", 100), ("poster", 124)];

/// `theme` in another world: with its weather, its light and its guest, and without what was drawn for the last one.
fn moved_into(theme: &Theme, world: &World, free: &[Part]) -> Theme {
    let sides = sides_of(theme);
    let is_even = sides.len() == 1 || world.day == world.night;
    let weather = match (is_even, sides) {
        (false, _) => "none",
        (true, [true, ..]) => world.night.as_str(),
        (true, _) => world.day.as_str(),
    };
    let [light, dark] = [false, true].map(|side| side_into(theme, side, world, !is_even).map(Json::Object));
    let made = without_drawings(&with_style(theme, [("light", light), ("dark", dark)]), Part::Background);
    let made = with_options(&made, &js::object([("weather", Some(json!(weather)))]));
    let has_room = free.contains(&Part::Bars) && free.contains(&Part::Stickers) && !has_head_art(&made);
    let Some(guest) = world.guest.as_ref().filter(|_| has_room) else {
        return made;
    };
    let now = value_of(&made, "head");
    let (head, size) = GUESTS.into_iter().find(|(head, _)| now == *head).unwrap_or(GUESTS[0]);
    let sticker = json!({
        "draw": format!("art:{guest}"), "at": "bottom-end", "x": 20, "y": 6, "size": size, "on": "head",
    });
    let options = js::object([
        ("head", Some(json!(head))),
        ("headAlign", Some(json!("start"))),
        ("headChips", Some(json!(false))),
    ]);
    with_one(&with_options(&made, &options), "stickers", json!([sticker]))
}

/// What a theme says for one side of it, in another world.
fn side_into(theme: &Theme, is_dark_side: bool, world: &World, has_own_weather: bool) -> Option<Options> {
    let mut made = side_of(theme, is_dark_side).clone();
    for key in [
        "scene",
        "pattern",
        "weather",
        "patternColor",
        "weatherColor",
        "glow",
        "glowFill",
    ] {
        made.shift_remove(key);
    }
    if has_own_weather {
        let weather = if is_dark_side { &world.night } else { &world.day };
        made.insert("weather".into(), json!(weather));
    }
    // The accent itself is a light in the dark, but by day it is only a dark spot.
    if sides_of(theme).contains(&is_dark_side) && (world.glow != 0.0 || !is_dark_side) {
        let whole = whole_of(&Record::of_texts(&made), is_dark_side);
        let accent = lch_of(&middle(of(&whole, "accent")));
        let h = accent.h + world.glow;
        let glow = if is_dark_side {
            Lch { h, ..accent }
        } else {
            Lch {
                l: 0.86,
                c: accent.c.min(0.1),
                h,
            }
        };
        made.insert("glow".into(), json!(color_of(glow)));
    }
    (!made.is_empty()).then_some(made)
}
