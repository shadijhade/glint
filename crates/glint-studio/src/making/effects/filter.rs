//! What all effects do alike: each color goes evenly from what is seen to what the effect makes of it. What an effect
//! makes of which color, and what else it brings, is its recipe.

use super::brought::{HALF, brought};
use super::legible::legible;
use crate::making::color::{Fill, Lch, changed, each_of, fill_of, is_dark, lch_of, middle, mixed, text_of, way_round};
use crate::making::js;
use crate::making::theme::{Palette, SIGNS, Seen, Theme, palette_of, side_of, style_of, with_colors};
use serde_json::Value as Json;
use std::rc::Rc;
use std::sync::LazyLock;

/// What becomes of a color. It can hear what the color is for.
pub type Dye = Rc<dyn Fn(&str, &str) -> String>;

/// What an effect makes of the colors of one side.
pub struct Dyes {
    /// The window, with its title bar and its sidebar where those have colors of their own.
    pub window: Dye,
    /// What the window goes to at its foot, for one of two colors.
    pub foot: Option<Dye>,
    /// The way it goes there: 180 is down.
    pub at: Option<f64>,
    /// What the files lie on.
    pub sheet: Dye,
    /// Menus, cards and the toolbar.
    pub panel: Dye,
    /// The words.
    pub text: Dye,
    /// The words that say less.
    pub quiet: Dye,
    /// What is selected or on.
    pub accent: Dye,
    /// The colors that files are told apart by, and that of folders where those have no dye of their own.
    pub sign: Dye,
    /// The folders.
    pub folder: Option<Dye>,
    /// The lines of a theme that has a color for them.
    pub line: Option<Dye>,
    /// Colors that come with the effect, for a light or a pattern that it brings.
    pub own: Option<Palette>,
}

/// The colors that come with an effect, by what they are for.
pub(super) fn own<const COUNT: usize>(colors: [(&str, &str); COUNT]) -> Palette {
    colors.into_iter().map(|(key, color)| (key, color.to_owned())).collect()
}

/// What a theme says for one key beside its colors, once an effect has brought it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Brought {
    /// One of a choice, or a font.
    Text(&'static str),
    /// A number from 0 to 100.
    Level(f64),
    /// Yes or no.
    Flag(bool),
}

impl Brought {
    /// As a theme writes it.
    #[must_use]
    pub fn json(self) -> Json {
        match self {
            Self::Text(text) => Json::from(text),
            Self::Level(level) => js::num(level),
            Self::Flag(flag) => Json::from(flag),
        }
    }

    /// Whether this is what a theme has written as `value`.
    #[must_use]
    pub fn is(self, value: &Json) -> bool {
        match self {
            Self::Text(text) => value.as_str() == Some(text),
            Self::Level(level) => value.as_f64() == Some(level),
            Self::Flag(flag) => value.as_bool() == Some(flag),
        }
    }

    /// As a number, which a text or a yes can be too.
    #[must_use]
    pub fn number(self) -> f64 {
        match self {
            Self::Text(text) => js::number(text),
            Self::Level(level) => level,
            Self::Flag(flag) => f64::from(u8::from(flag)),
        }
    }
}

/// What an effect is called and what it does.
pub struct Recipe {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called.
    pub label: &'static str,
    /// What it does, in a few words.
    pub detail: &'static str,
    /// What it makes of the colors where the files lie on something light, or on something dark.
    pub dyes: fn(bool, &Seen) -> Dyes,
    /// What is between a color and what becomes of it, where that isn't the straight way.
    pub way: Option<fn(&str, &str, f64) -> String>,
    /// What a theme says beside its colors. The first of it comes half of the way, and the last near the end.
    pub brings: &'static [(&'static str, Brought)],
    /// How much of a scene, a pattern or a weather that the theme has is there in the end, from 0 to 1.
    pub keeps: Option<f64>,
}

impl Recipe {
    /// What it brings for `key`, if anything.
    #[must_use]
    pub fn brings_for(&self, key: &str) -> Option<Brought> {
        self.brings
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, value)| *value)
    }
}

/// All colors of both sides of a theme, as they are seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Sides {
    /// Those of the light side.
    pub light: Seen,
    /// Those of the dark side.
    pub dark: Seen,
}

/// The colors that every effect writes. All others follow from these, unless the theme names them.
static ALWAYS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let main = ["window", "sheet", "panel", "text", "quiet", "accent", "folder"];
    main.into_iter().chain(SIGNS).collect()
});

/// A ground that has a dye of its own.
#[derive(Clone, Copy)]
enum Ground {
    Window,
    Sheet,
    Panel,
}

/// The grounds, each with the dye that it takes.
const GROUNDS: [(&str, Ground); 9] = [
    ("window", Ground::Window),
    ("title", Ground::Window),
    ("sidebar", Ground::Window),
    ("sheet", Ground::Sheet),
    ("preview", Ground::Sheet),
    ("panel", Ground::Panel),
    ("card", Ground::Panel),
    ("head", Ground::Panel),
    ("toolbar", Ground::Panel),
];

/// From this strength on, a head or a toolbar is a colorful one.
const COLORFUL: f64 = 0.09;

/// The color that `key` names among `colors`. One that isn't there is no color at all.
pub(super) fn color_in<'all>(colors: &'all Palette, key: &str) -> &'all str {
    colors.get(key).map_or("", String::as_str)
}

/// `theme` with so much of an effect on it, from 0 to 100. `seen` is what it looks like without.
#[must_use]
pub fn filtered(theme: &Theme, recipe: &Recipe, strength: f64, seen: &Sides) -> Theme {
    let far = (strength / 100.0).clamp(0.0, 1.0);
    if far == 0.0 {
        return theme.clone();
    }
    let sides = [false, true]
        .into_iter()
        .filter(|is_dark_side| is_shown(theme, *is_dark_side));
    let colored = sides.fold(theme.clone(), |next, is_dark_side| {
        let seen = if is_dark_side { &seen.dark } else { &seen.light };
        let colors = dyed(theme, is_dark_side, seen, recipe, far);
        with_colors(
            &next,
            is_dark_side,
            colors.into_iter().map(|(key, color)| (key, Some(color))),
        )
    });
    brought(&colored, recipe, far)
}

/// Whether a side of `theme` is ever seen, or has been thought of.
fn is_shown(theme: &Theme, is_dark_side: bool) -> bool {
    let other = if is_dark_side { "light" } else { "dark" };
    let is_only_other = theme.get("mode").and_then(Json::as_str) == Some(other);
    !is_only_other || !side_of(theme, is_dark_side).is_empty()
}

/// What an effect makes of the colors of one side in the end, before anybody has looked whether they can be read.
struct Goal<'side> {
    seen: &'side Seen,
    /// What the effect makes of the colors beside files like these.
    dyes: &'side Dyes,
    /// What it makes of them beside files that are light where these are dark.
    others: &'side Dyes,
    own: &'side Palette,
    is_open: bool,
    is_on_dark: bool,
    is_bold: bool,
}

impl Goal<'_> {
    /// What becomes of the color that is for `key`.
    fn of(&self, key: &str) -> String {
        let fill = color_in(self.seen, key);
        if let Some(own) = self.own.get(key).filter(|own| !own.is_empty()) {
            return own.clone();
        }
        // The files of an open sheet lie on the window itself.
        if key == "sheet" && self.is_open {
            return middle(&self.of("window"));
        }
        if is_block(key, fill) {
            return block_of(key, fill, &self.dyes.accent, self.is_bold);
        }
        // What is light beside dark files stays so, and becomes what it would beside light ones.
        if let Some((_, ground)) = GROUNDS.iter().find(|(ground, _)| *ground == key) {
            let is_alike = is_dark(&middle(fill)) == self.is_on_dark;
            return ground_of(key, *ground, fill, if is_alike { self.dyes } else { self.others });
        }
        ink_of(key, fill, self.dyes)
    }
}

/// The colors of one side so far on their way: those that every effect writes, those it names, and the effect's own.
fn dyed(theme: &Theme, is_dark_side: bool, seen: &Seen, recipe: &Recipe, far: f64) -> Palette {
    let is_open = match recipe.brings_for("sheet") {
        Some(sheet) => sheet == Brought::Text("open"),
        None => style_of(theme).get("sheet").and_then(Json::as_str) == Some("open"),
    };
    let is_on_dark = is_dark(color_in(seen, "sheet"));
    let (dyes, others) = ((recipe.dyes)(is_on_dark, seen), (recipe.dyes)(!is_on_dark, seen));
    let none = Palette::new();
    let own = dyes.own.as_ref().unwrap_or(&none);
    let goal = Goal {
        seen,
        dyes: &dyes,
        others: &others,
        own,
        is_open,
        is_on_dark,
        is_bold: recipe.brings_for("marks") == Some(Brought::Text("solid")),
    };
    let named = palette_of(theme, is_dark_side);
    let brings = own.keys().filter(|_| far >= HALF);
    let mut keys: Vec<&str> = Vec::new();
    for key in ALWAYS.iter().copied().chain(named.keys()).chain(brings) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let wanted: Palette = keys.iter().map(|key| (*key, goal.of(key))).collect();
    let goals = legible(&wanted, seen, 1.0, &wanted);
    let now: Palette = keys
        .iter()
        .map(|key| {
            (
                *key,
                between(color_in(seen, key), color_in(&goals, key), far, recipe.way),
            )
        })
        .collect();
    legible(&now, seen, far, &goals)
}

/// Whether `fill` is a strong color with words on it: what is selected, or a colorful head or toolbar.
fn is_block(key: &str, fill: &str) -> bool {
    key == "selection" || (["head", "toolbar"].contains(&key) && lch_of(&fill_of(fill).from).c > COLORFUL)
}

/// What becomes of such a color. It stays as light as it is, for the words on it, unless the effect is a bold one.
fn block_of(key: &str, fill: &str, accent: &Dye, is_bold: bool) -> String {
    each_of(fill, |part| {
        let color = accent(part, key);
        if is_bold {
            color
        } else {
            changed(&color, |lch| Lch {
                l: lch_of(part).l,
                ..lch
            })
        }
    })
}

/// What becomes of a ground.
fn ground_of(key: &str, ground: Ground, fill: &str, dyes: &Dyes) -> String {
    let Fill { from, to, .. } = fill_of(fill);
    if ["window", "sidebar"].contains(&key)
        && let Some(foot) = &dyes.foot
    {
        let to = to.unwrap_or_else(|| from.clone());
        return text_of(&Fill {
            from: (dyes.window)(&from, key),
            to: Some(foot(&to, key)),
            at: dyes.at,
        });
    }
    let dye = match ground {
        Ground::Window => &dyes.window,
        Ground::Sheet => &dyes.sheet,
        Ground::Panel => &dyes.panel,
    };
    each_of(fill, |part| dye(part, key))
}

/// What becomes of a color that is no ground.
fn ink_of(key: &str, fill: &str, dyes: &Dyes) -> String {
    match key {
        "text" | "patternColor" => (dyes.text)(fill, key),
        "quiet" => (dyes.quiet)(fill, key),
        "line" => match &dyes.line {
            Some(line) => line(fill, key),
            None => mixed(fill, &(dyes.text)(fill, key), 0.2),
        },
        "folder" => (dyes.folder.as_ref().unwrap_or(&dyes.sign))(fill, key),
        "accent" | "glow" => each_of(fill, |part| (dyes.accent)(part, key)),
        _ => (dyes.sign)(fill, key),
    }
}

/// What is so far on the way from one ground to another, each of its colors on its own way.
#[expect(clippy::float_cmp, reason = "all of the way is 1 and nothing else")]
fn between(one: &str, other: &str, far: f64, way: Option<fn(&str, &str, f64) -> String>) -> String {
    if far == 1.0 {
        return other.to_owned();
    }
    let way = way.unwrap_or(mixed);
    let (from, to) = (fill_of(one), fill_of(other));
    if from.to.is_none() && to.to.is_none() {
        return way(&from.from, &to.from, far);
    }
    let start = from.at.or(to.at).unwrap_or(0.0);
    text_of(&Fill {
        from: way(&from.from, &to.from, far),
        to: Some(way(
            from.to.as_deref().unwrap_or(&from.from),
            to.to.as_deref().unwrap_or(&to.from),
            far,
        )),
        at: Some(start + way_round(start, to.at.unwrap_or(start)) * far),
    })
}
