//! All colors of a look moved at once: each by as much as the eye bears of it, and those that say something hardly at
//! all.

use super::bud::{Blend, Look, Second, Shift, clamp};
use super::options::value_of;
use crate::making::color::{
    Fill, Lch, color_of, colors_of, each_of, fill_of, is_dark, lch_of, middle, text_of, turned, way_round,
};
use crate::making::math;
use crate::making::modes::{glowing, legible, names, nearness, of, on_wheel, printed, redrawn, repainted, sides_of};
use crate::making::record::Record;
use crate::making::theme::{
    Palette, Part, SIGNS, Seen, Theme, drawings_of, palette_of, part_of_drawing, style_of, with_style,
};
use serde_json::Value as Json;
use std::f64::consts::PI;

/// The colors that a side is told by.
const MAIN: [&str; 5] = ["window", "sheet", "text", "accent", "folder"];

/// What is under text, what is written or drawn on it, and what stands out from it.
const PAPERS: [&str; 4] = ["sheet", "panel", "card", "preview"];
const INKS: [&str; 4] = ["text", "quiet", "line", "patternColor"];
const ACCENTS: [&str; 5] = ["accent", "selection", "glow", "weatherColor", "folder"];

// What the eye bears of a color depends on which one it is. These tables have a number for every 30 degrees of hue.

/// How strong a ground can be. In the dark that is little for yellow and green, and in the light for green and cyan.
const DARK_GROUNDS: [f64; 12] = [0.9, 0.75, 0.6, 0.45, 0.45, 0.6, 0.8, 1.0, 1.05, 1.15, 1.05, 0.95];
const LIGHT_GROUNDS: [f64; 12] = [1.0, 1.0, 0.95, 0.85, 0.7, 0.6, 0.6, 0.75, 0.95, 1.0, 1.0, 1.0];

/// How strong an area can be before it outshines all others. A light one can be less so.
const AREAS: [f64; 12] = [0.2, 0.19, 0.18, 0.17, 0.16, 0.15, 0.12, 0.12, 0.14, 0.17, 0.19, 0.2];

/// How much a light ground looks like sand when it is a little too dark.
const SANDY: [f64; 12] = [0.1, 0.4, 0.8, 1.0, 0.9, 0.5, 0.1, 0.0, 0.0, 0.0, 0.0, 0.0];

/// What is known of a side when one of its colors is changed.
struct ColorWay {
    is_dark_side: bool,
    shift: Shift,
    /// How light the sheet is.
    sheet: f64,
    /// The hue of the grounds, or that of the accent where they have none.
    ground: f64,
    accent: f64,
    /// Whether all signs are of one color.
    is_one: bool,
    /// Whether the files lie on the window itself.
    is_open: bool,
}

/// Whether a turn makes other colors of all, and not only a little of the same ones.
#[must_use]
pub fn is_far(turn: f64) -> bool {
    turn.abs() > 25.0
}

/// `look` with all its colors changed, on each side that has some.
#[must_use]
pub fn recolored(look: &Look, shift: Shift, blend: Option<Second>) -> Theme {
    let theme = &look.theme;
    if blend.is_none() && shift == Shift::default() {
        return theme.clone();
    }
    [false, true].into_iter().fold(theme.clone(), |made, is_dark_side| {
        let named = palette_of(theme, is_dark_side);
        if !sides_of(theme).contains(&is_dark_side) && named.is_empty() {
            return made;
        }
        let all = look.on(is_dark_side);
        let way = way_of(theme, all, is_dark_side, shift);
        let mut colors = Palette::new();
        for key in MAIN.into_iter().chain(named.keys().filter(|key| !MAIN.contains(key))) {
            let was = of(all, key);
            let fill = each_of(was, |color| color_of(moved(key, lch_of(color), &way)));
            if names(&named, key) || fill != was {
                colors.set(key, fill);
            }
        }
        if let Some(blend) = blend {
            let window = colors.get("window").map_or_else(|| of(all, "window"), String::as_str);
            let window = blended_into(window, blend);
            colors.set("window", window);
        }
        legible(&repainted(&made, is_dark_side, &colors), is_dark_side)
    })
}

fn way_of(theme: &Theme, all: &Seen, is_dark_side: bool, shift: Shift) -> ColorWay {
    let accent = lch_of(&middle(of(all, "accent"))).h;
    let sheet = lch_of(of(all, "sheet"));
    let mut grounds: Vec<Lch> = colors_of(of(all, "window")).iter().map(|color| lch_of(color)).collect();
    grounds.push(sheet);
    let strongest = grounds
        .iter()
        .copied()
        .reduce(|one, other| if other.c > one.c { other } else { one })
        .unwrap_or(sheet);
    let ground = if strongest.c > 0.008 { strongest.h } else { accent };
    let has_dark = grounds.iter().any(|color| color.l < 0.5);
    let turn = if has_dark && is_far(shift.turn) {
        way_round(ground, not_olive(ground + shift.turn))
    } else {
        shift.turn
    };
    let is_warm_olive = has_dark && nearness(ground + turn, 150.0, 50.0) > 0.0;
    let warmth = if is_warm_olive {
        shift.warmth.min(0.0)
    } else {
        shift.warmth
    };
    let hues = SIGNS.map(|name| lch_of(of(all, name)).h);
    ColorWay {
        is_dark_side,
        shift: Shift { turn, warmth, ..shift },
        sheet: sheet.l,
        ground,
        accent,
        is_one: hues.iter().all(|h| way_round(*h, hues[0]).abs() < 25.0),
        is_open: value_of(theme, "sheet") == "open",
    }
}

/// Whether a dark ground of this hue is mud: a dark yellow is, as a warm green is.
fn is_olive(h: f64) -> bool {
    (62.0..=148.0).contains(&turned(h))
}

/// The hue of a dark ground, which is brown or green instead of mud.
fn not_olive(h: f64) -> f64 {
    let at = turned(h);
    if !is_olive(h) {
        at
    } else if at < 105.0 {
        58.0
    } else {
        150.0
    }
}

fn moved(key: &str, color: Lch, way: &ColorWay) -> Lch {
    if SIGNS.contains(&key) {
        return moved_sign(color, way);
    }
    if INKS.contains(&key) {
        return moved_ink(key, color, way);
    }
    let is_block = ["head", "toolbar", "title"].contains(&key) && color.c > 0.1;
    if ACCENTS.contains(&key) || is_block {
        moved_accent(key, color, way)
    } else {
        moved_ground(key, color, way)
    }
}

/// Red stays red and green stays green, as they say something. They only lean a little to where all others go.
fn moved_sign(color: Lch, way: &ColorWay) -> Lch {
    let shift = &way.shift;
    let turn = if way.is_one {
        shift.turn + shift.apart
    } else {
        clamp(0.12 * shift.turn, -9.0, 9.0)
    };
    Lch {
        l: color.l,
        c: color.c * math::pow(2.0, 0.5 * shift.strength),
        h: color.h + turn,
    }
}

fn moved_ground(key: &str, color: Lch, way: &ColorWay) -> Lch {
    let ColorWay { shift, sheet, .. } = way;
    let (is_paper, is_night) = (PAPERS.contains(&key), color.l < 0.5);
    let to = ground_hue(color, way);
    let h = if shift.turn != 0.0 && !is_night && color.c > 0.08 {
        not_lime(to)
    } else {
        to
    };
    // White has no room for a tint.
    let l = if shift.tint > 0.0 { color.l.min(0.985) } else { color.l };
    let c = ground_strength(Lch { l, ..color }, h, is_paper, way);
    let tinted = warmed(Lch { l, c, h }, shift.warmth * if is_paper { 0.01 } else { 0.02 });
    let under = color.l - sheet;
    // A dark window round light files stays as dark as it is, and a light one round dark files as light.
    if under.abs() > 0.4 {
        return tinted;
    }
    let by = if is_night {
        if shift.light > 0.0 { 0.075 } else { 0.05 }
    } else if is_paper && shift.light < 0.0 {
        0.02
    } else {
        0.05
    };
    let lit = l + by * shift.light + 0.7 * shift.contrast * under;
    if is_night {
        let l = clamp(lit, 0.11, color.l.max(0.34));
        return Lch { l, ..tinted };
    }
    let l = clamp(lit, if is_paper { 0.93 } else { 0.8 }, 1.0);
    clean(Lch { l, ..tinted }, color)
}

/// Where the hue of a ground goes. A faint one stays near that of the window, as cream beside pink turns into rose.
fn ground_hue(Lch { c, h, .. }: Lch, way: &ColorWay) -> f64 {
    let ColorWay { shift, ground, .. } = way;
    if c < 0.008 {
        return ground + shift.turn;
    }
    let off = way_round(*ground, h);
    let near = if c > 0.04 { off } else { clamp(off, -30.0, 30.0) };
    ground + shift.turn + off + (near - off) * (shift.turn.abs() / 60.0).min(1.0)
}

/// How strong a ground is with the hue `to`: as much so for the eye as it was, or more or less by the tint.
fn ground_strength(Lch { l, c, h }: Lch, to: f64, is_paper: bool, way: &ColorWay) -> f64 {
    let is_night = l < 0.5;
    let table = if is_night { &DARK_GROUNDS } else { &LIGHT_GROUNDS };
    let same = (c * on_wheel(table, to)) / on_wheel(table, h);
    let even = if is_far(way_round(h, to)) {
        same.min(0.6 * on_wheel(&AREAS, to))
    } else {
        same
    };
    let room = if is_night {
        0.28 * l
    } else if is_paper {
        0.03
    } else if way.is_open {
        0.05
    } else {
        0.075
    };
    let most = room * on_wheel(table, to);
    let tint = way.shift.tint;
    let more = tint.max(0.0) * if is_paper && !is_night { 0.008 } else { 0.018 };
    (even * math::pow(2.0, tint) + more).min(even.max(most))
}

/// What was made of a light `color`: lighter and weaker where it would look more like sand than that one.
fn clean(made: Lch, color: Lch) -> Lch {
    let sand = |Lch { l, h, .. }: Lch| on_wheel(&SANDY, h) * (0.97 - l);
    let more = (sand(made) - sand(color)).max(0.0);
    Lch {
        l: made.l + 0.8 * more,
        c: made.c * (1.0 - 2.5 * more),
        h: made.h,
    }
}

fn moved_ink(key: &str, color: Lch, way: &ColorWay) -> Lch {
    let ColorWay {
        shift,
        is_dark_side,
        sheet,
        ..
    } = way;
    let strong = Lch {
        c: color.c * math::pow(2.0, 0.6 * shift.tint),
        h: color.h + shift.turn,
        ..color
    };
    let Lch { c, h, .. } = warmed(strong, 0.006 * shift.warmth);
    let reach = if key == "text" {
        (if *is_dark_side { 0.99 } else { 0.12 }) - color.l
    } else {
        0.25 * (color.l - sheet)
    };
    let goes = if shift.contrast > 0.0 {
        0.7 * reach
    } else {
        0.12 * (color.l - sheet)
    };
    Lch {
        l: color.l + shift.contrast * goes,
        c: c.min(color.c.max(0.05)),
        h,
    }
}

fn moved_accent(key: &str, color: Lch, way: &ColorWay) -> Lch {
    let ColorWay {
        shift,
        is_dark_side,
        accent,
        ..
    } = way;
    let is_near = way_round(color.h, *accent).abs() < 40.0;
    let to = color.h + shift.turn + if is_near { shift.apart } else { 0.0 };
    let h = if key != "accent" && shift.turn != 0.0 {
        not_lime(to)
    } else {
        to
    };
    if color.c < 0.03 {
        return Lch { h, ..color };
    }
    // The accent has to be read on paper. All others are areas, and yellow is a bright color there.
    let is_read = key == "accent" && !is_dark_side;
    let brighter = if is_read {
        0.6 * (printed(h) - printed(color.h))
    } else {
        0.85 * (glowing(h) - glowing(color.h))
    };
    let l = color.l + brighter;
    let c = color.c * math::pow(2.0, shift.strength);
    let made = warmed(Lch { l, c, h }, 0.02 * shift.warmth);
    let is_new = key != "accent" && is_far(way_round(color.h, h));
    let most = if is_new {
        on_wheel(&AREAS, h) * if l > 0.8 { 0.75 } else { 1.0 }
    } else {
        0.3
    };
    Lch {
        l,
        c: made.c.min(most),
        h: if l < 0.76 { not_mud(made.h) } else { made.h },
    }
}

/// A strong yellow that isn't light is mud. It is orange or green instead.
fn not_mud(h: f64) -> f64 {
    let at = turned(h);
    if !(68.0..=134.0).contains(&at) {
        at
    } else if at < 98.0 {
        62.0
    } else {
        138.0
    }
}

/// An area in a yellow-green outshines all others. It is yellow or green instead.
fn not_lime(h: f64) -> f64 {
    let at = turned(h);
    if !(98.0..=146.0).contains(&at) {
        at
    } else if at < 116.0 {
        90.0
    } else {
        150.0
    }
}

/// A color with some orange in it, or with some blue where `warmth` is below 0.
fn warmed(Lch { l, c, h }: Lch, warmth: f64) -> Lch {
    if warmth == 0.0 {
        return Lch { l, c, h };
    }
    let (turn, warm) = (h * PI / 180.0, 62.0 * PI / 180.0);
    let red = c * math::cos(turn) + warmth * math::cos(warm);
    let yellow = c * math::sin(turn) + warmth * math::sin(warm);
    Lch {
        l,
        c: math::hypot2(red, yellow),
        h: turned(math::atan2(yellow, red) * 180.0 / PI),
    }
}

/// A window that goes over into a second color, or one that no longer does.
fn blended_into(window: &str, second: Second) -> String {
    let Second::There(Blend { by, light, at }) = second else {
        return middle(window);
    };
    let from = fill_of(window).from;
    let first = lch_of(&from);
    let Lch { l, c, h } = first;
    let is_night = is_dark(&from);
    let (least, most) = if is_night { (0.12, 0.34) } else { (0.84, 0.985) };
    let goes = if l + light > most || l + light < least {
        -light
    } else {
        light
    };
    let made = Lch {
        l: clamp(l + goes, least, most),
        c: (1.25 * c).max(if is_night { 0.03 } else { 0.02 }),
        h: if is_night && is_olive(h + by) { h - by } else { h + by },
    };
    text_of(&Fill {
        from,
        to: Some(color_of(if is_night { made } else { clean(made, first) })),
        at: Some(at),
    })
}

/// The colors in the theme's own drawings, which go round the wheel with all others.
#[must_use]
pub fn drawings_turned(theme: Theme, turn: f64, free: &[Part]) -> Theme {
    let has_drawings = style_of(&theme).get("drawings").is_some_and(Json::is_object);
    if turn == 0.0 || !has_drawings {
        return theme;
    }
    let mut drawings = drawings_of(&theme).clone();
    let all: Record<String> = drawings
        .iter()
        .filter(|(name, _)| free.contains(&part_of_drawing(name)))
        .filter_map(|(name, drawing)| Some((name.clone(), drawing.as_str()?.to_owned())))
        .collect();
    for (name, drawing) in redrawn(&all, |color| moved_paint(color, turn)) {
        drawings.insert(name, Json::from(drawing));
    }
    with_style(&theme, [("drawings", Some(Json::Object(drawings)))])
}

/// A color of a drawing. What is strong gets as light as its new hue is, and the rest is there for light and shade.
fn moved_paint(color: &str, turn: f64) -> String {
    let Lch { l, c, h } = lch_of(color);
    if c < 0.02 {
        return color.to_owned();
    }
    let to = if l < 0.5 && c > 0.03 {
        not_olive(h + turn)
    } else {
        h + turn
    };
    color_of(Lch {
        l: l + clamp((c - 0.06) / 0.08, 0.0, 0.85) * (glowing(to) - glowing(h)),
        c,
        h: to,
    })
}
