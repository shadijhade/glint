//! The other side of a theme: a dark look for one that was made for the light, and a light one for the dark. Ink and
//! paper trade places in it: the grounds get what was the color of the words, and the words that of the grounds.

use super::color::{
    Fill, Lch, STRONGEST, color_of, colors_of, contrast, distance, fill_of, is_dark, lch_of, middle, mixed, readable,
    strongest, text_of, turned, way_round,
};
use super::record::Record;
use super::theme::{
    FILLS, PLAIN, Palette, SIGNS, Seen, Theme, drawings_of, palette_of, side_key, side_of, style_of, with_colors,
    with_style,
};
use glint_model::cut::Cut;
use glint_model::num::{nearest_f64, saturating_usize};
use serde_json::{Map, Value as Json};
use std::collections::HashMap;

/// What kind of color it is, without how light.
#[derive(Clone, Copy)]
struct Tint {
    c: f64,
    h: f64,
}

/// The side there is, and what its sheet and its words become on the one that is made.
#[derive(Clone, Copy)]
struct Way {
    to_dark: bool,
    /// Whether all signs are of one color, as on an old terminal.
    is_family: bool,
    sheet: Lch,
    text: Lch,
    /// The sheet or the window, whichever has more color.
    ground: Lch,
    new_sheet: Lch,
    new_text: Lch,
}

/// What becomes of a color that is all or one end of a fill.
#[derive(Clone, Copy)]
enum Maker {
    Sheet,
    Ground,
    Panel,
    Block,
    Card,
    Text,
    Accent,
    Folder,
    Between,
    Sign,
    Glow,
    Selection,
}

impl Maker {
    /// What becomes of a `color` that is all or one end of a fill with this `middle`.
    fn made(self, color: Lch, way: &Way, middle: &str, is_second: bool) -> Lch {
        match self {
            Self::Sheet => way.new_sheet,
            Self::Ground => ground_of(color, way, middle),
            Self::Panel => panel(color, way),
            Self::Block => block(color, way, middle),
            Self::Card => card(color, way),
            Self::Text => way.new_text,
            Self::Accent => accent(color, way, is_second),
            Self::Folder => folder(color, way),
            Self::Between => between(color, way),
            Self::Sign => sign(color, way),
            Self::Glow => glow(color, way),
            Self::Selection => selection(color, way),
        }
    }
}

/// The colors that a side has where nobody names one, and from which Glint works out the others.
const USUAL_LIGHT: [(&str, &str); 13] = [
    ("window", "#f3f3f4"),
    ("sheet", "#ffffff"),
    ("text", "#17171c"),
    ("accent", "#db2979"),
    ("folder", "#f59e0b"),
    ("red", "#ef4444"),
    ("orange", "#f97316"),
    ("yellow", "#eab308"),
    ("green", "#10b981"),
    ("teal", "#0d9488"),
    ("blue", "#2563eb"),
    ("purple", "#8b5cf6"),
    ("pink", "#ec4899"),
];
const USUAL_DARK: [(&str, &str); 13] = [
    ("window", "#121214"),
    ("sheet", "#1a1a1e"),
    ("text", "#f2f2f5"),
    ("accent", "#ec4699"),
    ("folder", "#f59e0b"),
    ("red", "#ef4444"),
    ("orange", "#f97316"),
    ("yellow", "#eab308"),
    ("green", "#10b981"),
    ("teal", "#2dd4bf"),
    ("blue", "#60a5fa"),
    ("purple", "#8b5cf6"),
    ("pink", "#ec4899"),
];

/// How light a color is where it glows in the dark, for every 30 degrees of the wheel.
const GLOWS: [f64; 12] = [0.69, 0.67, 0.76, 0.84, 0.84, 0.79, 0.8, 0.8, 0.75, 0.7, 0.68, 0.68];

/// What words are on, beside cards. The color of those is also the wood of shelves.
const PAPERS: [&str; 6] = ["sheet", "panel", "window", "title", "sidebar", "preview"];

/// What is made of the grounds and of what is drawn on them. The first ones are there when the others are made.
const GROUNDS: [(&str, Maker); 9] = [
    ("sheet", Maker::Sheet),
    ("window", Maker::Ground),
    ("panel", Maker::Panel),
    ("title", Maker::Ground),
    ("sidebar", Maker::Ground),
    ("preview", Maker::Ground),
    ("head", Maker::Block),
    ("toolbar", Maker::Block),
    ("card", Maker::Card),
];
const INKS: [(&str, Maker); 15] = [
    ("text", Maker::Text),
    ("accent", Maker::Accent),
    ("folder", Maker::Folder),
    ("quiet", Maker::Between),
    ("line", Maker::Between),
    ("red", Maker::Sign),
    ("orange", Maker::Sign),
    ("yellow", Maker::Sign),
    ("green", Maker::Sign),
    ("teal", Maker::Sign),
    ("blue", Maker::Sign),
    ("purple", Maker::Sign),
    ("pink", Maker::Sign),
    ("patternColor", Maker::Between),
    ("weatherColor", Maker::Between),
];
const LIGHTS: [(&str, Maker); 2] = [("glow", Maker::Glow), ("selection", Maker::Selection)];

/// `value`, or the end that it is beyond. What is no number stays none.
fn clamp(value: f64, least: f64, most: f64) -> f64 {
    if value.is_nan() {
        value
    } else {
        value.max(least).min(most)
    }
}

/// The color that `key` names in `all`, which is no text at all where it names none.
pub(crate) fn of<'all>(all: &'all Record<String>, key: &str) -> &'all str {
    all.get(key).map_or("", String::as_str)
}

/// Whether `key` names a color in `all`.
pub(super) fn names(all: &Record<String>, key: &str) -> bool {
    !of(all, key).is_empty()
}

const fn usual(is_dark_side: bool) -> &'static [(&'static str, &'static str); 13] {
    if is_dark_side { &USUAL_DARK } else { &USUAL_LIGHT }
}

/// What a side has for `key` where nobody names it.
fn usual_of(is_dark_side: bool, key: &str) -> &'static str {
    let named = usual(is_dark_side).iter().find(|(name, _)| *name == key);
    named.map_or("", |(_, color)| color)
}

/// The sides that a theme is seen on: whether each of them is the dark one.
#[must_use]
pub fn sides_of(theme: &Theme) -> &'static [bool] {
    match theme.get("mode").and_then(Json::as_str) {
        Some("light") => &[false],
        Some("dark") => &[true],
        _ => &[false, true],
    }
}

/// 1 for a hue that is `at`, less for one beside it, and 0 for those that are more than `within` away.
#[must_use]
pub fn nearness(h: f64, at: f64, within: f64) -> f64 {
    let near = 1.0 - way_round(h, at).abs() / within;
    if near.is_nan() { near } else { near.max(0.0) }
}

/// What `table` has for the hue `h`. Its numbers are for hues that are as far from each other all round the wheel.
#[must_use]
pub fn on_wheel(table: &[f64], h: f64) -> f64 {
    let at = (turned(h) * nearest_f64(table.len())) / 360.0;
    if at.is_nan() || table.is_empty() {
        return f64::NAN;
    }
    let first = saturating_usize(at.floor());
    let of = |place: usize| table.get(place).copied().unwrap_or(f64::NAN);
    let (one, next) = (of(first), of((first + 1) % table.len()));
    one + (next - one) * (at % 1.0)
}

/// How light a color of the hue `h` is where it glows in the dark.
#[must_use]
pub fn glowing(h: f64) -> f64 {
    on_wheel(&GLOWS, h)
}

/// How light a color of the hue `h` is where it is plain to see on paper.
#[must_use]
pub fn printed(h: f64) -> f64 {
    0.24 + 0.47 * glowing(h)
}

/// All colors of a side that names these `colors`, near enough to what Glint makes of them.
#[must_use]
pub fn whole_of(colors: &Palette, is_dark_side: bool) -> Seen {
    let named = |key: &str| colors.get(key).cloned();
    let usual_here = |key: &str| usual_of(is_dark_side, key).to_owned();
    let window = named("window")
        .or_else(|| named("sheet"))
        .unwrap_or_else(|| usual_here("window"));
    let goes_on = names(colors, "window") && is_dark(&middle(&window)) == is_dark_side;
    let sheet = named("sheet").unwrap_or_else(|| {
        if goes_on {
            mixed(&middle(&window), "#ffffff", if is_dark_side { 0.04 } else { 0.6 })
        } else {
            usual_here("sheet")
        }
    });
    let panel = named("panel").unwrap_or_else(|| mixed(&sheet, "#ffffff", if is_dark_side { 0.05 } else { 0.5 }));
    let text = named("text").unwrap_or_else(|| usual_here("text"));
    let accent = named("accent").unwrap_or_else(|| usual_here("accent"));
    let mut all: Seen = usual(is_dark_side)
        .iter()
        .map(|(key, color)| (*key, (*color).to_owned()))
        .collect();
    let worked_out = [
        ("title", window.clone()),
        ("sidebar", window.clone()),
        ("preview", sheet.clone()),
        ("head", sheet.clone()),
        ("toolbar", panel.clone()),
        (
            "card",
            if is_dark_side {
                mixed(&sheet, &text, 0.03)
            } else {
                sheet.clone()
            },
        ),
        ("quiet", mixed(&text, &sheet, 0.36)),
        ("line", mixed(&sheet, &text, 0.11)),
        ("selection", accent.clone()),
        ("glow", accent.clone()),
        ("patternColor", text),
        ("weatherColor", accent),
    ];
    for (key, color) in worked_out {
        all.set(key, color);
    }
    for (key, color) in colors.iter() {
        all.set(key, color.clone());
    }
    for (key, color) in [("window", window), ("sheet", sheet), ("panel", panel)] {
        all.set(key, color);
    }
    all
}

/// `theme` with grounds that are light or dark enough on one side of it, and with all that is on them plain to read.
#[must_use]
pub fn legible(theme: &Theme, is_dark_side: bool) -> Theme {
    let mut colors = palette_of(theme, is_dark_side);
    let end_of = |is_dark_ground: bool| [if is_dark_ground { "#ffffff" } else { "#000000" }];
    for key in ["sheet", "panel"] {
        change(&mut colors, key, &end_of(is_dark_side), 9.2, 9.2);
    }
    if names(&colors, "window") {
        let end = end_of(is_dark(&middle(of(&colors, "window"))));
        change(&mut colors, "window", &end, 9.2, 9.2);
    }
    let whole = whole_of(&colors, is_dark_side);
    // What is on a block of another kind has a color that Glint works out.
    let own = |keys: &[&str]| {
        let mut found: Vec<String> = Vec::new();
        for color in keys.iter().flat_map(|key| colors_of(of(&whole, key))) {
            if !found.contains(&color) {
                found.push(color);
            }
        }
        found.retain(|color| is_dark(color) == is_dark_side);
        found
    };
    let (all, files) = (own(&PAPERS), own(under_files(theme)));
    let everywhere: Vec<String> = all.iter().chain(&files).cloned().collect();
    change(&mut colors, "text", &everywhere, 7.0, 7.0);
    change(&mut colors, "quiet", &everywhere, 4.5, 4.5);
    change(&mut colors, "accent", &own(&["sheet", "panel"]), 4.5, 3.0);
    for key in std::iter::once("folder").chain(SIGNS) {
        if files.iter().any(|ground| is_weaker(key, ground, is_dark_side)) && !colors.has(key) {
            colors.set(key, of(&whole, key).to_owned());
        }
        let least = if key == "folder" { 1.7 } else { 3.0 };
        change(&mut colors, key, &files, least, least);
    }
    with_colors(
        theme,
        is_dark_side,
        colors.into_iter().map(|(key, color)| (key, Some(color))),
    )
}

/// The color that `key` names in `colors`, as it is read on all of `on`. The second color of an accent is only a part
/// of a bar. Nothing is written in it.
fn change<Ground: AsRef<str>>(colors: &mut Palette, key: &str, on: &[Ground], least: f64, second: f64) {
    if !names(colors, key) {
        return;
    }
    let Fill { from, to, at } = fill_of(of(colors, key));
    let read = Fill {
        from: readable(&from, on, least),
        to: to.map(|to| readable(&to, on, second)),
        at,
    };
    colors.set(key, text_of(&read));
}

/// Whether a sign as Glint has it is harder to see on `ground` than on Glint's own sheet, for which it was chosen.
fn is_weaker(key: &str, ground: &str, is_dark_side: bool) -> bool {
    let color = usual_of(is_dark_side, key);
    contrast(color, ground) < (0.8 * contrast(color, usual_of(is_dark_side, "sheet"))).min(3.0)
}

/// The names of the colors that the files lie on.
#[must_use]
pub fn under_files(theme: &Theme) -> &'static [&'static str] {
    let style = style_of(theme);
    let is = |key: &str, value: &str| style.get(key).and_then(Json::as_str) == Some(value);
    if is("rows", "cards") {
        &["card"]
    } else if is("sheet", "open") {
        &["sheet", "window"]
    } else {
        &["sheet"]
    }
}

fn way_of(colors: &Palette, seen: &Seen, to_dark: bool) -> Way {
    let (sheet, text) = (lch_of(of(seen, "sheet")), lch_of(of(seen, "text")));
    let around = colors_of(of(seen, "window"))
        .into_iter()
        .filter(|color| is_dark(color) != to_dark);
    let ground = around
        .map(|color| lch_of(&color))
        .fold(sheet, |one, other| if other.c > one.c { other } else { one });
    let hues: Vec<f64> = SIGNS
        .iter()
        .filter(|name| names(colors, name))
        .map(|name| lch_of(of(colors, name)).h)
        .collect();
    let is_family = hues.len() > 3
        && hues
            .first()
            .is_some_and(|first| hues.iter().all(|h| way_round(*h, *first).abs() < 25.0));
    let (new_sheet, mut new_text) = if to_dark {
        night(sheet, text, ground)
    } else {
        day(sheet, text, ground)
    };
    if to_dark && is_family {
        new_text = Lch {
            h: text.h,
            c: 1.8 * text.c,
            ..new_text
        };
    }
    Way {
        to_dark,
        is_family,
        sheet,
        text,
        ground,
        new_sheet,
        new_text,
    }
}

/// The dark sheet is as the ink was, or as the paper where the ink had no color. The words are as the paper was.
fn night(sheet: Lch, text: Lch, ground: Lch) -> (Lch, Lch) {
    let l = clamp(0.095 + 0.5 * text.l, 0.15, 0.3);
    // Black ink is there on purpose, and a dark gray one because nobody thought of it.
    let (own, lent) = (0.9 * text.c, 0.8 * ground.c * clamp((text.l - 0.08) / 0.12, 0.0, 1.0));
    let tint = if own >= 0.5 * lent {
        Tint {
            h: text.h,
            c: own.min(0.28 * l),
        }
    } else {
        Tint {
            h: ground.h,
            c: lent.min(0.2 * l),
        }
    };
    let paper = if sheet.c < 0.008 { ground } else { sheet };
    let words = if paper.c < 0.006 {
        Tint {
            h: text.h,
            c: 0.25 * text.c,
        }
    } else {
        Tint {
            h: paper.h,
            c: paper.c.min(0.036),
        }
    };
    let Tint { c, h } = browned(tint);
    (
        Lch { l, c, h },
        Lch {
            l: 0.975 - 0.12 * text.l,
            c: words.c,
            h: words.h,
        },
    )
}

/// The light sheet is as the words were, or as the ground if that was a plain color. The ink is as the ground was.
fn day(sheet: Lch, text: Lch, ground: Lch) -> (Lch, Lch) {
    let is_plain = ground.c > 0.07 || text.c < 0.006;
    let paper = if is_plain {
        Tint {
            h: ground.h,
            c: (0.3 * ground.c).min(0.03),
        }
    } else {
        Tint {
            h: text.h,
            c: (0.7 * text.c).min(0.024),
        }
    };
    let ink = if ground.c < 0.006 {
        Tint {
            h: text.h,
            c: 0.6 * text.c,
        }
    } else {
        Tint {
            h: ground.h,
            c: 1.3 * ground.c,
        }
    };
    (
        Lch {
            l: 1.0 - 0.09 * sheet.l - 0.75 * paper.c.min(0.02),
            c: paper.c,
            h: paper.h,
        },
        Lch {
            l: 0.18 + 0.4 * sheet.l,
            c: ink.c.min(0.09),
            h: ink.h,
        },
    )
}

/// A dark yellow is mud, and so it goes toward brown.
fn browned(Tint { c, h }: Tint) -> Tint {
    if h > 62.0 && h < 118.0 {
        Tint {
            c: 0.8 * c,
            h: 58.0 + 0.15 * (h - 62.0),
        }
    } else {
        Tint { c, h }
    }
}

/// As light as `l`, and as strong as it was: what had all the strength it could have has it again.
fn relit(color: Lch, l: f64, h: f64) -> Lch {
    if color.c < 0.02 {
        return Lch { l, c: color.c, h };
    }
    let full = color.c / strongest(color.l, color.h, STRONGEST);
    Lch {
        l,
        c: color.c.max(0.9 * (full * full) * strongest(l, h, STRONGEST)),
        h,
    }
}

fn ground_of(color: Lch, way: &Way, middle: &str) -> Lch {
    let Way {
        to_dark,
        sheet,
        ground,
        new_sheet,
        ..
    } = *way;
    let whole = lch_of(middle);
    // A dark window round light files stays dark, and what is a plain block of color stays that.
    if is_dark(middle) == to_dark {
        let down = if to_dark && whole.c < 0.1 {
            (whole.l - new_sheet.l + 0.02).max(0.0)
        } else {
            0.0
        };
        return Lch {
            l: color.l - down,
            ..color
        };
    }
    if !to_dark && whole.c > 0.13 && whole.l > 0.4 {
        return color;
    }
    let is_other = whole.c > 0.03 && way_round(whole.h, ground.h).abs() > 50.0;
    if whole.c > 0.075 || is_other {
        return if to_dark { deep(color) } else { pale(color) };
    }
    let under = sheet.l - color.l;
    let down = if to_dark {
        clamp(0.6 * under, -0.05, 0.06)
    } else {
        clamp(1.3 * under + 0.02, -0.015, 0.08)
    };
    Lch {
        l: new_sheet.l - down,
        c: if to_dark { new_sheet.c } else { 1.6 * new_sheet.c },
        h: new_sheet.h,
    }
}

fn deep(Lch { c, h, .. }: Lch) -> Lch {
    Lch {
        l: 0.26 + 0.4 * c.min(0.1),
        c: 0.85 * c,
        h,
    }
}

fn pale(Lch { c, h, .. }: Lch) -> Lch {
    Lch {
        l: (0.95 - 1.1 * c).max(0.82),
        c: (1.1 * c).min(0.11),
        h,
    }
}

fn panel(color: Lch, way: &Way) -> Lch {
    let Way {
        to_dark,
        sheet,
        new_sheet,
        ..
    } = *way;
    if !to_dark {
        return Lch {
            l: (new_sheet.l + 0.018).min(1.0),
            c: 0.6 * new_sheet.c,
            h: new_sheet.h,
        };
    }
    Lch {
        l: new_sheet.l + clamp(1.2 * (color.l - sheet.l), 0.035, 0.05),
        c: 1.1 * new_sheet.c,
        h: new_sheet.h,
    }
}

/// What has a color of its own keeps it. Black stays black, white becomes ink, and what is near the sheet stays so.
fn block(color: Lch, way: &Way, middle: &str) -> Lch {
    let Way {
        to_dark,
        sheet,
        new_sheet,
        new_text,
        ..
    } = *way;
    let Lch { l, c, .. } = lch_of(middle);
    if c > 0.1 || (c > 0.05 && l > 0.3 && l < 0.85) {
        return color;
    }
    if to_dark && is_dark(middle) {
        return Lch {
            l: color.l.min(new_sheet.l - 0.07),
            ..color
        };
    }
    if !to_dark && (!is_dark(middle) || l < sheet.l - 0.08) {
        return new_text;
    }
    let turned_over = if to_dark {
        clamp(1.26 - color.l, new_sheet.l, 0.5)
    } else {
        clamp(1.26 - color.l, 0.75, 0.99)
    };
    Lch {
        l: turned_over,
        ..color
    }
}

fn card(Lch { l, c, h }: Lch, way: &Way) -> Lch {
    let Way { to_dark, new_sheet, .. } = *way;
    if c > 0.05 {
        let lit = if to_dark {
            0.1 + 0.55 * l
        } else {
            clamp((l - 0.1) / 0.55, 0.5, 0.85)
        };
        return Lch { l: lit, c, h };
    }
    Lch {
        l: if to_dark {
            new_sheet.l + 0.05
        } else {
            (new_sheet.l + 0.02).min(1.0)
        },
        ..new_sheet
    }
}

/// What is between the sheet and the words is as near to each as it was.
fn between(color: Lch, way: &Way) -> Lch {
    let Way {
        sheet,
        text,
        new_sheet,
        new_text,
        ..
    } = *way;
    let far = clamp((color.l - sheet.l) / (text.l - sheet.l), 0.0, 1.0);
    Lch {
        l: new_sheet.l + far * (new_text.l - new_sheet.l),
        ..color
    }
}

/// Orange is redder on paper than where it glows, and yellow can be read there only as bronze.
fn accent(color: Lch, way: &Way, is_second: bool) -> Lch {
    if color.c < 0.04 {
        return Lch {
            l: clamp(1.13 - color.l, 0.2, 0.95),
            ..color
        };
    }
    if way.to_dark {
        return relit(color, glowing(color.h), color.h + 10.0 * nearness(color.h, 52.0, 25.0));
    }
    let h = color.h - 24.0 * nearness(color.h, 90.0, 55.0);
    let lit = if is_second {
        printed(h) + 0.07
    } else {
        0.42 + 0.75 * color.c
    };
    relit(color, lit, h)
}

fn sign(color: Lch, way: &Way) -> Lch {
    let (from, to) = if way.to_dark {
        (printed(color.h), glowing(color.h))
    } else {
        (glowing(color.h), printed(color.h))
    };
    let kept = if way.is_family { -0.8 } else { 0.4 };
    relit(color, to + (color.l - from) * kept, color.h)
}

fn folder(color: Lch, way: &Way) -> Lch {
    if way.is_family {
        return sign(color, way);
    }
    let lit = if way.to_dark {
        clamp(color.l + 0.04, 0.58, 0.85)
    } else {
        clamp(color.l - 0.04, 0.42, 0.76)
    };
    Lch { l: lit, ..color }
}

fn glow(Lch { l, c, h }: Lch, way: &Way) -> Lch {
    if way.to_dark {
        return Lch {
            l: clamp(1.14 - 0.6 * l, 0.42, 0.75),
            c: clamp(1.6 * c, 0.05, 0.2),
            h,
        };
    }
    Lch {
        l: clamp(1.95 - 1.67 * l, 0.8, 0.95),
        c: 0.75 * c,
        h,
    }
}

fn selection(Lch { l, c, h }: Lch, way: &Way) -> Lch {
    if c > 0.13 {
        let lit = if way.to_dark && l < 0.8 {
            (l - 0.15).max(0.5)
        } else {
            l.max(0.7)
        };
        return Lch { l: lit, c, h };
    }
    let lit = if way.to_dark {
        clamp(1.38 - l, 0.42, 0.62)
    } else {
        clamp(1.38 - l, 0.8, 0.9)
    };
    Lch { l: lit, c, h }
}

/// The `colors` of a side as they are on the other one. `seen` are all colors of the side that they are from.
fn crossed(colors: &Palette, seen: &Seen, to_dark: bool) -> Palette {
    let way = way_of(colors, seen, to_dark);
    let grounds = ["window", "sheet", "text"];
    let all = if grounds.iter().any(|key| names(colors, key)) {
        let from_seen: Palette = grounds.iter().map(|key| (*key, of(seen, key).to_owned())).collect();
        from_seen.merged(colors)
    } else {
        colors.clone()
    };
    let mut made = Palette::new();
    for makers in [&GROUNDS[..], &INKS[..], &LIGHTS[..]] {
        let there: Vec<(&str, Maker)> = makers.iter().filter(|(key, _)| names(&all, key)).copied().collect();
        for (at, (key, maker)) in there.iter().enumerate() {
            // What was the same color as another stays that. Only menus have to stand out from the sheet.
            let same = there
                .iter()
                .take(if *key == "panel" { 0 } else { at })
                .find(|(other, _)| are_alike(of(&all, key), of(&all, other)));
            let color = match same {
                Some((same, _)) => of(&made, same).to_owned(),
                None => made_by(*maker, of(&all, key), &way),
            };
            made.set(*key, color);
        }
    }
    made
}

fn made_by(maker: Maker, fill: &str, way: &Way) -> String {
    let Fill { from, to, at } = fill_of(fill);
    let whole = middle(fill);
    let change = |color: &str, is_second: bool| color_of(maker.made(lch_of(color), way, &whole, is_second));
    text_of(&Fill {
        from: change(&from, false),
        to: to.map(|to| change(&to, true)),
        at,
    })
}

fn are_alike(one: &str, other: &str) -> bool {
    let (from, to) = (colors_of(one), colors_of(other));
    from.len() == to.len()
        && from
            .iter()
            .zip(&to)
            .all(|(color, other)| distance(color, other) < 0.012)
}

/// `theme` with these colors on one side of it, and none of those that it had there.
#[must_use]
pub fn repainted(theme: &Theme, is_dark_side: bool, colors: &Palette) -> Theme {
    let is_color_key = |key: &str| FILLS.contains(&key) || PLAIN.contains(&key);
    let old: Vec<&String> = side_of(theme, is_dark_side)
        .keys()
        .filter(|key| is_color_key(key))
        .collect();
    // A color that was there keeps its place, and a new one comes after all that there is.
    let kept = old.iter().map(|key| ((*key).clone(), colors.get(key).cloned()));
    let new = colors.iter().filter(|(key, _)| !old.iter().any(|old| old == key));
    let all: Vec<(String, Option<String>)> = kept
        .chain(new.map(|(key, color)| (key.to_owned(), Some(color.clone()))))
        .collect();
    with_colors(theme, is_dark_side, all)
}

pub(super) fn is_word(sign: u8) -> bool {
    sign.is_ascii_alphanumeric() || sign == b'_'
}

/// Where `sign` is in `text`, at `from` or after it.
pub(super) fn next_of(text: &str, sign: u8, from: usize) -> Option<usize> {
    let rest = text.as_bytes().get(from..)?;
    rest.iter().position(|byte| *byte == sign).map(|by| from + by)
}

/// Whether `text` has `word` at `at`, in small or in capital letters.
pub(super) fn has_at(text: &str, at: usize, word: &str) -> bool {
    let there = text.as_bytes().get(at..at + word.len());
    there.is_some_and(|there| there.eq_ignore_ascii_case(word.as_bytes()))
}

/// Where `word` is in `text`, at `from` or after it, in small or in capital letters.
fn find_word(text: &str, word: &str, from: usize) -> Option<usize> {
    (from..text.len()).find(|at| has_at(text, *at, word))
}

/// Whether the "#" at `start` comes after "(" or after "href=" and a quote. There it begins the name of a part.
fn is_name_at(text: &str, start: usize) -> bool {
    let before = text.cut(..start);
    let Some(last) = before.chars().next_back() else {
        return false;
    };
    if last == '(' {
        return true;
    }
    let is_on_the_line = last.len_utf16() == 1 && !matches!(last, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    let link = "href=";
    let at = (before.len() - last.len_utf8()).checked_sub(link.len());
    is_on_the_line && at.is_some_and(|at| has_at(before, at, link))
}

/// `text` with each color in it as `paint` has it. A color in a drawing is "#" and six or three digits. After "(" or
/// "href=" the same signs are the name of a part of it.
fn painted(text: &str, mut paint: impl FnMut(&str) -> String) -> String {
    let bytes = text.as_bytes();
    let mut made = String::with_capacity(text.len());
    let (mut done, mut from) = (0, 0);
    while let Some(start) = next_of(text, b'#', from) {
        let word = bytes.get(start + 1..).unwrap_or_default();
        let long = word.iter().take_while(|sign| is_word(**sign)).count();
        let are_digits = word.iter().take(long).all(u8::is_ascii_hexdigit);
        if (long == 6 || long == 3) && are_digits && !is_name_at(text, start) {
            let end = start + 1 + long;
            made.push_str(text.cut(done..start));
            made.push_str(&paint(text.cut(start..end)));
            (done, from) = (end, end);
        } else {
            from = start + 1;
        }
    }
    made.push_str(text.cut(done..));
    made
}

/// The masks that are in a drawing, each from `<mask` to the next `</mask>`.
fn masks_in(drawing: &str) -> Vec<&str> {
    let (open, close) = ("<mask", "</mask>");
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = find_word(drawing, open, from) {
        let after = start + open.len();
        let is_whole = drawing.as_bytes().get(after).is_none_or(|next| !is_word(*next));
        let end = find_word(drawing, close, after).filter(|_| is_whole);
        if let Some(end) = end.map(|end| end + close.len()) {
            found.push(drawing.cut(start..end));
            from = end;
        } else {
            from = start + 1;
        }
    }
    found
}

/// Where the gradient ends that begins at `start`: one that is not empty, from its tag with something in it to the
/// next end of one of its kind.
fn gradient_at(drawing: &str, start: usize) -> Option<usize> {
    let bytes = drawing.as_bytes();
    let kind = ["linear", "radial"]
        .into_iter()
        .find(|kind| has_at(drawing, start + 1, kind))?;
    let open = format!("<{kind}Gradient");
    if !has_at(drawing, start, &open) {
        return None;
    }
    let after = start + open.len();
    if is_word(*bytes.get(after)?) {
        return None;
    }
    let closes = next_of(drawing, b'>', after)?;
    let is_twice = bytes.get(closes + 1) == Some(&b'>');
    let has_more = closes > after && bytes.get(closes - 1) != Some(&b'/');
    if !is_twice && !has_more {
        return None;
    }
    let close = format!("</{kind}Gradient>");
    find_word(drawing, &close, closes + 1).map(|end| end + close.len())
}

/// The gradients that are in a drawing.
fn gradients_in(drawing: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = next_of(drawing, b'<', from) {
        if let Some(end) = gradient_at(drawing, start) {
            found.push(drawing.cut(start..end));
            from = end;
        } else {
            from = start + 1;
        }
    }
    found
}

/// The name that a part of a drawing has: what is between quotes after its first "id=".
fn id_of(part: &str) -> Option<&str> {
    let bytes = part.as_bytes();
    part.match_indices("id=").find_map(|(at, word)| {
        let before = at.checked_sub(1).and_then(|before| bytes.get(before));
        let name = part.cut(at + word.len()..).strip_prefix(['\'', '"'])?;
        let name = name.cut(..name.find(['\'', '"']).unwrap_or(name.len()));
        (before.is_none_or(|before| !is_word(*before)) && !name.is_empty()).then_some(name)
    })
}

/// The masks in a drawing, and the gradients that these are filled with.
fn masks_of(drawing: &str) -> Vec<&str> {
    let mut masks = masks_in(drawing);
    if masks.is_empty() {
        return masks;
    }
    let gradients: Vec<&str> = gradients_in(drawing)
        .into_iter()
        .filter(|gradient| {
            let fill = format!("url(#{})", id_of(gradient).unwrap_or("undefined"));
            masks.iter().any(|mask| mask.contains(&fill))
        })
        .collect();
    masks.extend(gradients);
    masks
}

/// `text` with each of `masks` where its number stands, as "<0>" does for the first.
fn unmasked(text: &str, masks: &[&str]) -> String {
    let bytes = text.as_bytes();
    let mut made = String::with_capacity(text.len());
    let (mut done, mut from) = (0, 0);
    while let Some(start) = next_of(text, b'<', from) {
        let number = bytes.get(start + 1..).unwrap_or_default();
        let long = number.iter().take_while(|sign| sign.is_ascii_digit()).count();
        if long > 0 && number.get(long) == Some(&b'>') {
            let number = text.cut(start + 1..start + 1 + long);
            // A number that is not written as numbers are counted names nothing, and neither does one past the last.
            let is_counted = number == "0" || !number.starts_with('0');
            let at = number.parse::<usize>().ok().filter(|_| is_counted);
            let mask = at.and_then(|at| masks.get(at));
            made.push_str(text.cut(done..start));
            made.push_str(mask.copied().unwrap_or("undefined"));
            (done, from) = (start + long + 2, start + long + 2);
        } else {
            from = start + 1;
        }
    }
    made.push_str(text.cut(done..));
    made
}

/// `drawings` with each color in them changed. Those with a name, such as "@accent", follow the theme by themselves,
/// and in a mask a color says how much is seen.
#[must_use]
pub fn redrawn(drawings: &Record<String>, mut change: impl FnMut(&str) -> String) -> Record<String> {
    let mut known: HashMap<String, String> = HashMap::new();
    let mut paint = |color: &str| {
        let full = if color.len() > 4 {
            color.to_owned()
        } else {
            let twice = color.chars().skip(1).flat_map(|digit| [digit, digit]);
            std::iter::once('#').chain(twice).collect()
        };
        if let Some(made) = known.get(&full) {
            return made.clone();
        }
        let made = change(&full);
        known.insert(full, made.clone());
        made
    };
    let all = drawings.iter().map(|(name, drawing)| {
        let masks = masks_of(drawing);
        let mut bare = drawing.clone();
        for (at, mask) in masks.iter().enumerate() {
            bare = bare.replacen(mask, &format!("<{at}>"), 1);
        }
        (name, unmasked(&painted(&bare, &mut paint), &masks))
    });
    all.collect()
}

/// A picture that was drawn for the night, by day, or the other way round. What is lighter than the rest of it still
/// is, and what is gray has something of the `window`.
#[expect(
    clippy::float_cmp,
    reason = "a color has the place of the light that was worked out for the same color before"
)]
fn relit_scene(scene: &str, window: &str) -> String {
    let drawings: Record<String> = [("scene", scene.to_owned())].into_iter().collect();
    let mut lights: Vec<f64> = Vec::new();
    let _as_it_was = redrawn(&drawings, |color| {
        lights.push(lch_of(color).l);
        color.to_owned()
    });
    lights.sort_by(f64::total_cmp);
    let end_of = |end: Option<&f64>| end.copied().unwrap_or(f64::NAN);
    let (least, most) = (end_of(lights.first()), end_of(lights.last()));
    let around = lch_of(window);
    // Words have to be read over all of it.
    let (low, high) = if is_dark(window) {
        (0.13, 0.36)
    } else {
        (clamp(around.l - 0.1, 0.8, 0.87), 0.985)
    };
    let made = redrawn(&drawings, |color| {
        let Lch { l, c, h } = lch_of(color);
        let place = lights.iter().position(|light| *light == l);
        let rank = place.map_or(-1.0, nearest_f64) / nearest_f64(lights.len().saturating_sub(1).max(1));
        let far = f64::midpoint(rank, (l - least) / (most - least).max(0.01));
        let tint = if c < 0.03 {
            Tint {
                c: c.max(around.c),
                h: around.h,
            }
        } else {
            Tint { c: c.min(0.1), h }
        };
        color_of(Lch {
            l: low + far * (high - low),
            c: tint.c,
            h: tint.h,
        })
    });
    of(&made, "scene").to_owned()
}

/// `theme` with its own scene in the light of the window that it has on one side. The scene was drawn for the side
/// that is `good`, where it was behind this `window`.
#[must_use]
pub fn with_scene(theme: &Theme, is_dark_side: bool, good: bool, window: &str) -> Theme {
    let known = |all: &Map<String, Json>, key: &str| all.get(key).filter(|value| !value.is_null()).cloned();
    let scene = known(side_of(theme, is_dark_side), "scene").or_else(|| style_of(theme).get("scene").cloned());
    if scene.unwrap_or_else(|| "none".into()) != "own" {
        return theme.clone();
    }
    let drawings = drawings_of(theme);
    let name_on = |side: bool| if side { "scene-dark" } else { "scene-light" };
    let drawn = |name: &str| known(drawings, name).or_else(|| drawings.get("scene").cloned());
    // Of two scenes there is one for each side, whatever their names are.
    let scenes = ["scene", "scene-dark", "scene-light"];
    let has_both = drawings.keys().filter(|name| scenes.contains(&name.as_str())).count() > 1;
    let from = if has_both { is_dark_side } else { good };
    let Some(Json::String(drawing)) = drawn(name_on(from)).filter(|drawing| drawing != "") else {
        return theme.clone();
    };
    let now = middle(of(&whole_of(&palette_of(theme, is_dark_side), is_dark_side), "window"));
    let was_dark = if from == good { is_dark(&middle(window)) } else { from };
    let made = if is_dark(&now) == was_dark {
        drawing
    } else {
        relit_scene(&drawing, &now)
    };
    if drawn(name_on(is_dark_side)).is_some_and(|had| had == made.as_str()) {
        return theme.clone();
    }
    let mut drawings = drawings.clone();
    drawings.insert(name_on(is_dark_side).into(), Json::from(made));
    with_style(theme, [("drawings", Some(Json::Object(drawings)))])
}

/// Whether a value of a theme says something: it is there, and neither empty nor nothing nor "no".
pub(crate) fn says(value: &Json) -> bool {
    match value {
        Json::Null => false,
        Json::Bool(flag) => *flag,
        Json::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        Json::String(text) => !text.is_empty(),
        Json::Array(_) | Json::Object(_) => true,
    }
}

/// `theme` for the light and the dark, where one side is made from the good one, whose colors are `seen`.
#[must_use]
pub fn other_side(theme: &Theme, is_dark_side: bool, seen: &Seen) -> Theme {
    let mut theme = theme.clone();
    theme.shift_remove("mode");
    let colors = crossed(&palette_of(&theme, is_dark_side), seen, !is_dark_side);
    let painted = legible(&repainted(&theme, !is_dark_side, &colors), !is_dark_side);
    let (good, other) = (side_of(&theme, is_dark_side), side_of(&theme, !is_dark_side));
    let has = |all: &Map<String, Json>, key: &str| all.get(key).is_some_and(says);
    let mut side = side_of(&painted, !is_dark_side).clone();
    for key in ["scene", "pattern", "weather"] {
        if has(good, key) && !has(other, key) && !has(style_of(&theme), key) {
            side.insert(key.into(), good.get(key).cloned().unwrap_or_default());
        }
    }
    let side = (!side.is_empty()).then_some(Json::Object(side));
    let made = with_style(&painted, [(side_key(!is_dark_side), side)]);
    with_scene(&made, !is_dark_side, is_dark_side, of(seen, "window"))
}

/// `theme` with a light side in the colors of its dark one, and a dark side in those of its light one. If it is seen on
/// one side alone, it is seen on the other one now.
#[must_use]
pub fn swapped(theme: &Theme) -> Theme {
    let seen_on = |is_dark_side: bool| whole_of(&palette_of(theme, is_dark_side), is_dark_side);
    if let [good] = *sides_of(theme) {
        let mut made = other_side(theme, good, &seen_on(good));
        made.insert("mode".into(), Json::from(if good { "light" } else { "dark" }));
        return made;
    }
    [false, true].into_iter().fold(theme.clone(), |made, is_dark_side| {
        let colors = crossed(&palette_of(theme, !is_dark_side), &seen_on(!is_dark_side), is_dark_side);
        legible(&repainted(&made, is_dark_side, &colors), is_dark_side)
    })
}

/// `text` in the letters of English alone, every other sign as JSON can write it: the lists that the tests compare
/// with are written so, and no editor takes a sign in them for the end of a line.
#[cfg(test)]
pub(crate) fn plainly(text: &str) -> String {
    use std::fmt::Write as _;
    let mut plain = String::new();
    for unit in text.encode_utf16() {
        match u8::try_from(unit) {
            Ok(letter @ b' '..=b'~') => plain.push(char::from(letter)),
            _ => {
                let _ = write!(plain, "\\u{unit:04x}");
            }
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use crate::making::js;
    use crate::making::seen::seen_of;
    use crate::making::theme::{plain, theme_of};
    use serde_json::json;

    const SVG: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 40 20'>";
    const MASK: &str = "<mask id='fade'><path fill='#ffffff' d='M0 0h40v20z'/></mask>";
    const SEA: &str = "<path fill='#b9d9e6' d='M0 9h40v9z'/>";
    const CLOUD: &str = "<path fill='#fff' d='M3 3h4v4z'/>";
    const BOAT: &str = "<path fill='@accent' d='M9 9h3v3z'/>";

    fn theme(value: &Json) -> Theme {
        theme_of(value).expect("a theme")
    }

    /// A light window with a sea drawn behind it.
    fn bay() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Bay",
            "mode": "light",
            "style": {
                "light": {
                    "window": "#d7e8ef to #f6efe2 at 120",
                    "sheet": "#fbfdff",
                    "text": "#17293b",
                    "quiet": "#4f6273",
                    "accent": "#1f6fa8",
                    "folder": "#d98e2b",
                    "red": "#c2352b",
                    "weather": "petals",
                },
                "scene": "own",
                "corners": "round",
                "drawings": { "scene": format!("{SVG}{MASK}<g mask='url(#fade)'>{SEA}{CLOUD}{BOAT}</g></svg>") },
            },
        }))
    }

    /// A dark window with two colors in its accent.
    fn ember() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Ember",
            "mode": "dark",
            "style": { "dark": {
                "window": "#1d1116", "sheet": "#26171c", "text": "#f7e9e4", "accent": "#ff5c7a to #ffb347 at 90",
            } },
        }))
    }

    /// Light files in a dark window.
    fn den() -> Theme {
        theme(&json!({
            "glint": "theme", "version": 1, "name": "Den",
            "mode": "light",
            "style": { "light": {
                "window": "#241a12", "sheet": "#f6eddc", "text": "#2a1f16", "accent": "#2f6b4a", "card": "#5a3d28",
            } },
        }))
    }

    fn looks() -> [Theme; 3] {
        [bay(), ember(), den()]
    }

    fn is_for_dark(theme: &Theme) -> bool {
        theme.get("mode").and_then(Json::as_str) == Some("dark")
    }

    fn name_of(theme: &Theme) -> &str {
        theme.get("name").and_then(Json::as_str).unwrap_or_default()
    }

    /// `theme` with the side that it isn't made for, too.
    fn both(theme: &Theme) -> Theme {
        other_side(theme, is_for_dark(theme), &seen_of(theme, is_for_dark(theme)))
    }

    /// A side with any colors at all, on which the text can be read.
    fn any_side(seed: f64, is_dark_side: bool) -> Palette {
        fn any(throws: &mut Dice, least: f64, most: f64, strength: f64) -> String {
            let l = throws.between(least, most);
            let c = throws.between(0.0, strength);
            let h = throws.between(0.0, 360.0);
            color_of(Lch { l, c, h })
        }
        let mut throws = dice(seed);
        let ground = |throws: &mut Dice| {
            if is_dark_side {
                any(throws, 0.1, 0.32, 0.09)
            } else {
                any(throws, 0.86, 1.0, 0.09)
            }
        };
        let sheet = ground(&mut throws);
        let kept: Vec<&str> = ["accent", "folder"]
            .into_iter()
            .chain(SIGNS)
            .filter(|_| throws.does(0.7))
            .collect();
        let others: Vec<(&str, String)> = kept
            .into_iter()
            .map(|key| (key, any(&mut throws, 0.3, 0.9, 0.25)))
            .collect();
        let window = if throws.does(0.5) {
            let one = ground(&mut throws);
            let other = ground(&mut throws);
            format!("{one} to {other} at 90")
        } else {
            ground(&mut throws)
        };
        let text = readable(&any(&mut throws, 0.0, 1.0, 0.05), &[sheet.as_str()], 7.0);
        [("window", window), ("sheet", sheet), ("text", text)]
            .into_iter()
            .chain(others)
            .collect()
    }

    /// `theme` with these colors on one side of it.
    fn painted_with(theme: &Theme, is_dark_side: bool, colors: Palette) -> Theme {
        with_colors(
            theme,
            is_dark_side,
            colors.into_iter().map(|(key, color)| (key, Some(color))),
        )
    }

    /// A theme for one side, with any colors at all.
    fn any_theme(seed: u32, is_dark_side: bool) -> Theme {
        let mut any = painted_with(&plain("Any"), is_dark_side, any_side(f64::from(seed), is_dark_side));
        any.insert("mode".into(), json!(if is_dark_side { "dark" } else { "light" }));
        any
    }

    /// All that a side of `theme` names is plain to read on it.
    fn assert_read(theme: &Theme, is_dark_side: bool, what: &str) {
        let (seen, named) = (seen_of(theme, is_dark_side), palette_of(theme, is_dark_side));
        let sheet = of(&seen, "sheet");
        assert_eq!(is_dark(sheet), is_dark_side, "{what}");
        let window: Vec<String> = colors_of(of(&seen, "window"))
            .into_iter()
            .filter(|color| is_dark(color) == is_dark_side)
            .collect();
        let read = |key: &str, least: f64, grounds: &[&str]| {
            let colors = if names(&named, key) {
                colors_of(of(&named, key))
            } else {
                Vec::new()
            };
            for color in colors {
                for ground in grounds {
                    assert!(contrast(&color, ground) >= least, "{key}, {what}");
                }
            }
        };
        let around: Vec<&str> = std::iter::once(sheet)
            .chain(window.iter().map(String::as_str))
            .collect();
        read("text", 7.0, &around);
        read("quiet", 4.5, &[sheet]);
        for key in std::iter::once("accent").chain(SIGNS) {
            read(key, 3.0, &[sheet]);
        }
    }

    #[test]
    fn the_other_side_can_be_read_and_is_truly_light_or_dark_whatever_the_good_one_is_like() {
        for theme in looks() {
            assert_read(&both(&theme), !is_for_dark(&theme), name_of(&theme));
        }
        for seed in 1..=200 {
            let is_dark_side = seed % 2 == 0;
            let any = any_theme(seed, is_dark_side);
            assert_read(&both(&any), !is_dark_side, &format!("seed {seed}"));
        }
    }

    #[test]
    fn the_good_side_stays_as_it_was_and_the_theme_is_for_both() {
        for theme in looks() {
            let before = js::stringify(&Json::Object(theme.clone()));
            let made = both(&theme);
            assert_eq!(
                side_of(&made, is_for_dark(&theme)),
                side_of(&theme, is_for_dark(&theme))
            );
            assert!(!made.contains_key("mode"));
            assert_eq!(style_of(&made).get("corners"), style_of(&theme).get("corners"));
            assert_eq!(js::stringify(&Json::Object(theme)), before);
        }
    }

    fn hue_of(fill: &str) -> f64 {
        lch_of(&colors_of(fill)[0]).h
    }

    fn assert_akin(one: &str, other: &str) {
        assert!(way_round(hue_of(one), hue_of(other)).abs() < 30.0, "{one} and {other}");
        assert_eq!(colors_of(one).len(), colors_of(other).len());
    }

    fn accent_on(theme: &Theme, is_dark_side: bool) -> &str {
        let accent = side_of(theme, is_dark_side).get("accent");
        accent.and_then(Json::as_str).expect("an accent")
    }

    #[test]
    fn both_sides_are_of_one_family() {
        for theme in looks() {
            let made = both(&theme);
            assert_akin(accent_on(&made, false), accent_on(&made, true));
        }
        assert_eq!(side_of(&both(&bay()), true).get("weather"), Some(&json!("petals")));
    }

    /// The colors that are written in `text` with six small digits.
    fn colors_in(text: &str) -> Vec<String> {
        let written = text.split('#').skip(1).filter_map(|after| {
            let digits: String = after.chars().take(6).collect();
            let is_color = digits.len() == 6 && digits.chars().all(|digit| matches!(digit, '0'..='9' | 'a'..='f'));
            is_color.then(|| format!("#{digits}"))
        });
        written.collect()
    }

    #[test]
    fn a_scene_gets_a_night_of_its_own_with_its_masks_and_the_themes_colors_as_they_were() {
        let made = both(&bay());
        let drawings = drawings_of(&made);
        assert_eq!(drawings.get("scene"), drawings_of(&bay()).get("scene"));
        let night = drawings.get("scene-dark").and_then(Json::as_str).expect("a night");
        assert!(night.contains(MASK) && night.contains(BOAT));
        let lights: Vec<f64> = colors_in(&night.replacen(MASK, "", 1))
            .iter()
            .map(|color| lch_of(color).l)
            .collect();
        let (sea, cloud) = (lights[0], lights[1]);
        assert!(sea < cloud && cloud < 0.4, "{sea} and {cloud}");
    }

    #[test]
    fn a_theme_with_two_scenes_keeps_them() {
        let mut drawings = drawings_of(&bay()).clone();
        drawings.insert("scene-dark".into(), json!(format!("{SVG}{CLOUD}</svg>")));
        let theme = with_style(&bay(), [("drawings", Some(Json::Object(drawings.clone())))]);
        assert_eq!(drawings_of(&both(&theme)), &drawings);
    }

    #[test]
    fn swapped_each_side_has_the_family_of_the_other() {
        let side = |theme: &Theme, is_dark_side: bool| Record::of_texts(side_of(theme, is_dark_side));
        let light = painted_with(&plain("Tide"), false, side(&bay(), false));
        let theme = painted_with(&light, true, side(&ember(), true));
        let made = swapped(&theme);
        assert_akin(accent_on(&made, false), accent_on(&ember(), true));
        assert_akin(accent_on(&made, true), accent_on(&bay(), false));
        for is_dark_side in [false, true] {
            assert_read(&made, is_dark_side, "Tide");
        }

        assert_eq!(swapped(&bay()).get("mode"), Some(&json!("dark")));
        assert_read(&swapped(&bay()), true, "Bay");
    }

    #[test]
    fn in_a_drawing_each_color_is_changed_and_nothing_that_only_looks_like_one() {
        let drawing =
            format!("{SVG}<path id='abc' fill='#abc' stroke='#AABBCC'/><use href='#abc' fill='url(#abc)'/></svg>");
        let mut heard: Vec<String> = Vec::new();
        let made = redrawn(&[("sign", drawing)].into_iter().collect(), |color| {
            let small = color.to_lowercase();
            if !heard.contains(&small) {
                heard.push(small);
            }
            "#101010".into()
        });
        let sign = of(&made, "sign");
        assert_eq!(heard, ["#aabbcc"]);
        assert!(sign.contains("fill='#101010' stroke='#101010'") && sign.contains("href='#abc' fill='url(#abc)'"));
    }

    fn text_of_theme(theme: &Theme) -> String {
        js::stringify(&Json::Object(theme.clone()))
    }

    /// What is made here for one line of the script's list: the line names what, and for which side.
    fn made_for(words: &[&str], theme: &Theme, drawing: &str) -> String {
        let side = |at: usize| words[at] == "true";
        let print = |text: String| format!("{} {}", hash_of(&text), js::length(&text));
        match words[0] {
            "sides" => js::stringify(&json!(sides_of(theme))),
            "under" => js::stringify(&json!(under_files(theme))),
            "whole" => js::stringify(&whole_of(&palette_of(theme, side(1)), side(1)).to_json().into()),
            "legible" => text_of_theme(&legible(theme, side(1))),
            "other" => text_of_theme(&other_side(theme, side(1), &seen_of(theme, side(1)))),
            "repainted" => {
                let colors: Palette = [
                    ("text", "#101010"),
                    ("window", "#fefefe to #eeeeee at 30"),
                    ("glow", "#ff00ff"),
                    ("scene", "none"),
                ]
                .into_iter()
                .map(|(key, color)| (key, color.to_owned()))
                .collect();
                text_of_theme(&repainted(theme, side(1), &colors))
            }
            "scene" => print(text_of_theme(&with_scene(
                theme,
                side(1),
                side(2),
                &words[3..].join(" "),
            ))),
            "swapped" => text_of_theme(&swapped(theme)),
            "wheel" => {
                let h = js::number(words[1]);
                let all = [
                    nearness(h, 52.0, 25.0),
                    nearness(h, 90.0, 55.0),
                    on_wheel(&[1.0, 2.0, 4.0], h),
                    glowing(h),
                    printed(h),
                ];
                all.map(js::text).join(" ")
            }
            "redrawn" => {
                let drawings = [("one", drawing.to_owned()), ("two", format!("{drawing}#abc"))];
                let mut heard = Vec::new();
                let made = redrawn(&drawings.into_iter().collect(), |color| {
                    heard.push(color.to_owned());
                    mixed(color, "#ff0000", 0.5)
                });
                js::stringify(&json!({ "made": made.to_json(), "heard": heard }))
            }
            "seed" => {
                let seed: u32 = words[1].parse().expect("a seed");
                let is_dark_side = seed % 2 == 0;
                let any = any_theme(seed, is_dark_side);
                let other = text_of_theme(&other_side(&any, is_dark_side, &seen_of(&any, is_dark_side)));
                let light = painted_with(&plain("Two"), false, any_side(f64::from(seed), false));
                let two = painted_with(&light, true, any_side(f64::from(seed + 1000), true));
                let turned = text_of_theme(&swapped(&two));
                let back = hash_of(&text_of_theme(&swapped(&any)));
                format!("{} {} {back}", print(other), print(turned))
            }
            other => panic!("no such line: {other}"),
        }
    }

    #[test]
    fn the_other_side_is_made_as_the_script_makes_it() {
        let gold = include_str!("gold/basex_modes.txt").replace("\r\n", "\n");
        let mut theme = Theme::new();
        let mut drawing = String::new();
        for (nth, line) in gold.trim_end_matches('\n').split('\n').enumerate() {
            let (tag, gold) = line.split_once('\t').expect("a tag");
            match tag {
                "theme" => theme = serde_json::from_str(gold).expect("a theme"),
                "drawing" => [drawing] = serde_json::from_str(gold).expect("a drawing"),
                _ => {
                    let words: Vec<&str> = tag.split(' ').collect();
                    let made = plainly(&made_for(&words, &theme, &drawing));
                    assert_eq!(made, gold, "line {}: {tag}", nth + 1);
                }
            }
        }
    }
}
