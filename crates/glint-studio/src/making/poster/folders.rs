//! The folders on a poster: those that the theme has drawn itself, or Glint's in the look it has chosen. The large one
//! has papers in it.

use super::drawings::{Use, drawing_for, placed};
use super::look::{Look, Room, filled, ink_of, lined, moved, painted, path, rect, stroked};
use crate::making::color::{Lch, changed, distance, middle, mixed, readable};
use crate::making::math;
use crate::making::theme::{SIGNS, palette_of};

/// What is behind the papers in a folder, and what is before them, on a ground of 48 by 48.
struct Folder {
    back: String,
    front: String,
}

/// The color of a folder, with a pale and a deep one of it, and the color of outlines.
struct Shades {
    color: String,
    pale: String,
    deep: String,
    ink: String,
}

const TAB: &str = "M4 12.5a4 4 0 0 1 4-4h9.1a4 4 0 0 1 3.1 1.5l2 2.5a2 2 0 0 0 1.6.8H40a4 4 0 0 1 4 4V36a4 4 0 0 1-4 4H8\
                   a4 4 0 0 1-4-4z";
const OPEN: &str = "M5.5 24V13a4 4 0 0 1 4-4h7.8a4 4 0 0 1 3.1 1.5l2.3 2.9a4 4 0 0 0 3.1 1.5H38.5a4 4 0 0 1 4 4";

/// The folder that Glint comes with.
fn usual(shades: &Shades, look: &Look) -> Folder {
    let Shades { color, pale, deep, .. } = shades;
    let back = format!("{} to {deep}", mixed(color, deep, 0.75));
    let back = path(TAB, &painted(look, &back, 1.0));
    let front = painted(look, &format!("{pale} to {color} at 165"), 1.0);
    let light = format!(r#"{} stroke-linecap="round""#, lined("#ffffff", 1.4, 0.55));
    Folder {
        back,
        front: [rect(4.0, 17.0, 40.0, 23.5, 4.5, &front), path("M8.5 17.7H39.5", &light)].concat(),
    }
}

fn flat(shades: &Shades) -> Folder {
    Folder {
        back: [
            path("M4 8H19V19H4z", &filled(&shades.deep, 1.0)),
            path("M18.9 8A9 9 0 0 1 28 17V19H18.9z", &filled(&shades.pale, 1.0)),
        ]
        .concat(),
        front: rect(4.0, 17.0, 40.0, 23.5, 0.0, &filled(&shades.color, 1.0)),
    }
}

/// What shines from the lines of a sign in neon: one line over another, each less wide.
fn neon(color: &str, size: f64) -> Vec<String> {
    // So many that one doesn't see where each ends.
    let count = if size > 100.0 { 32_u32 } else { 9 };
    let all = f64::from(count);
    let much = 1.0 - math::pow(0.93, 9.0 / all);
    let mut paints: Vec<String> = (0..count)
        .map(|at| lined(color, 12.0 - (f64::from(at) * 9.0) / all, much))
        .collect();
    paints.push(lined(color, 2.8, 1.0));
    paints.push(lined(&mixed(color, "#ffffff", 0.75), 1.0, 1.0));
    paints
}

fn glass(shades: &Shades, look: &Look) -> Folder {
    let Shades { color, pale, deep, .. } = shades;
    let back = format!("{} to {deep}", mixed(color, deep, 0.4));
    let back = path(TAB, &painted(look, &back, 1.0));
    let front = painted(look, &format!("{pale} to {color} at 160"), 0.74);
    Folder {
        back,
        front: [
            rect(2.0, 17.0, 44.0, 24.5, 7.0, &front),
            rect(2.7, 17.7, 42.6, 23.1, 6.4, &lined("#ffffff", 1.2, 0.55)),
        ]
        .concat(),
    }
}

fn block(shades: &Shades) -> Folder {
    let ink = filled(&shades.ink, 1.0);
    Folder {
        back: [
            path("M7.6 11.6H22.6L31.6 20.6H44.5V41H7.6zM4 8H19L28 17H40.4V36.9H4z", &ink),
            path("M6.4 10.4H18L25 17.4H6.4z", &filled(&shades.pale, 1.0)),
        ]
        .concat(),
        front: [
            rect(4.0, 17.0, 36.4, 19.9, 0.0, &ink),
            rect(6.4, 19.4, 31.6, 15.1, 0.0, &filled(&shades.color, 1.0)),
        ]
        .concat(),
    }
}

fn pixel(shades: &Shades) -> Folder {
    let deep = filled(&shades.deep, 1.0);
    Folder {
        back: path("M6 8H20V10H22V12H42V14H44V38H42V40H6V38H4V10H6z", &deep),
        front: [
            path("M4 16H44V38H42V40H6V38H4z", &deep),
            rect(6.0, 18.0, 36.0, 20.0, 0.0, &filled(&shades.color, 1.0)),
            path("M6 18H42V20H8V38H6z", &filled(&shades.pale, 1.0)),
        ]
        .concat(),
    }
}

fn sketch(shades: &Shades) -> Folder {
    let line = lined(&shades.ink, 1.7, 1.0);
    Folder {
        back: [
            path("M7 10.5L18.5 9.5L23.5 14L42 15V24L7 25z", &filled(&shades.deep, 0.9)),
            path(
                "M5.2 40V9.8L18 8.6L23.4 13.4L43.6 13.8V20",
                &format!(r#"{line} stroke-linejoin="round""#),
            ),
        ]
        .concat(),
        front: [
            path("M6.5 20.5L41.5 19L40.5 38L8 39z", &filled(&shades.color, 1.0)),
            path(
                "M3.6 19.4L44.6 18M43.2 16.5L42.6 41M4.2 40.2L44.8 39M36 22L40 27M33 22L40 31",
                &format!(r#"{line} stroke-linecap="round""#),
            ),
        ]
        .concat(),
    }
}

/// A folder of lines only. Each of its two shapes is drawn with all of `paints`, one over the other.
fn in_lines(look: &Look, color: &str, paints: &[String]) -> Folder {
    let front = |paint: &str| rect(5.5, 19.0, 37.0, 21.0, 4.0, paint);
    let back = |paint: &str| path(OPEN, &format!(r#"{paint} stroke-linecap="round""#));
    let ground = mixed(&middle(look.color("window")), color, 0.12);
    let mut all = front(&filled(&ground, 0.88));
    all.extend(paints.iter().map(|paint| front(paint)));
    Folder {
        back: paints.iter().map(|paint| back(paint)).collect(),
        front: all,
    }
}

/// Glint's folder in this size, by the look of its icons.
fn folder_in(look: &Look, size: f64) -> Folder {
    let color = look.color("folder");
    let shades = Shades {
        color: color.to_owned(),
        pale: mixed(color, "#ffffff", 0.36),
        deep: changed(color, |Lch { l, c, h }| Lch {
            l: l - 0.11,
            c: c * 1.02,
            h: h - 7.0,
        }),
        ink: ink_of(look, look.color("sheet")),
    };
    match look.chosen("icons") {
        "flat" => flat(&shades),
        "line" => in_lines(look, color, &[lined(color, 2.6, 1.0)]),
        "neon" => in_lines(look, color, &neon(color, size)),
        "glass" => glass(&shades, look),
        "block" => block(&shades),
        "pixel" => pixel(&shades),
        "sketch" => sketch(&shades),
        _ => usual(&shades, look),
    }
}

/// The folder that the theme has drawn itself.
fn own_in(look: &Look) -> Option<&str> {
    drawing_for(look, "folder").filter(|own| !own.is_empty())
}

/// A folder: the theme's own, or Glint's.
#[must_use]
pub fn folder(look: &Look, x: f64, y: f64, size: f64) -> String {
    if let Some(own) = own_in(look) {
        let used = Use {
            name: "folder",
            color: look.color("folder"),
            ..Use::default()
        };
        return placed(look, own, Room::even(x, y, size), used);
    }
    let Folder { back, front } = folder_in(look, size);
    moved(x, y, size / 48.0, &[back, front].concat(), 0.0)
}

/// A folder to look at: the theme's own, or Glint's with papers in the theme's colors in it.
#[must_use]
pub fn full_folder(look: &Look, x: f64, y: f64, size: f64) -> String {
    if own_in(look).is_some() {
        return folder(look, x, y, size);
    }
    let Folder { back, front } = folder_in(look, size);
    let (one, other) = bright_of(look);
    let last = look.color(if look.is_dark { "text" } else { "sheet" });
    let papers = [
        moved(8.0, 6.5, 1.0, &paper(look, &one, None), -9.0),
        moved(26.5, 3.5, 1.0, &paper(look, &other, None), 9.0),
        moved(
            16.2,
            2.0,
            1.0,
            &paper(look, last, Some(&middle(look.color("accent")))),
            0.0,
        ),
    ]
    .concat();
    moved(x, y, size / 48.0, &[back, papers, front].concat(), 0.0)
}

/// Two colors of the theme that are far from its folders and from each other.
fn bright_of(look: &Look) -> (String, String) {
    let accent = look.accent();
    let signs: Vec<String> = SIGNS.iter().map(|key| toned(look, key)).collect();
    let nearest = |one: &str, from: &[&str]| {
        from.iter()
            .map(|other| distance(one, other))
            .fold(f64::INFINITY, f64::min)
    };
    let farthest = |from: &[&str]| {
        let mut best = &accent;
        for one in &signs {
            if nearest(one, from) > nearest(best, from) {
                best = one;
            }
        }
        best.clone()
    };
    let (own, sheet) = (look.color("folder"), look.color("sheet"));
    let one = farthest(&[own, sheet]);
    let other = farthest(&[own, sheet, &one]);
    (one, other)
}

/// A sheet of paper, 16 wide and 24 high, with a few lines on it: in this `ink`, or in what is read there.
fn paper(look: &Look, color: &str, ink: Option<&str>) -> String {
    let icons = look.chosen("icons");
    let ink = ink.map_or_else(|| readable(color, &[color], 2.0), str::to_owned);
    let edge = if icons == "block" || icons == "sketch" {
        stroked(&ink_of(look, look.color("sheet")), 1.8, 1.0)
    } else {
        String::new()
    };
    let is_sharp = ["flat", "block", "pixel", "sketch"].contains(&icons);
    let line = |y: f64, wide: f64, much: f64| {
        let round = if is_sharp { 0.0 } else { 0.75 };
        rect(3.0, y, wide, 1.5, round, &filled(&ink, much))
    };
    let round = if is_sharp { 0.0 } else { 1.8 };
    [
        rect(0.0, 0.0, 16.0, 24.0, round, &format!("{} {edge}", filled(color, 1.0))),
        line(4.0, 6.0, 0.9),
        line(7.5, 10.0, 0.4),
        line(10.5, 8.0, 0.4),
    ]
    .concat()
}

/// The color of a sign as it is seen: as the theme names it, softer, or one for all. Glint has told the others so.
#[must_use]
pub fn toned(look: &Look, key: &str) -> String {
    let color = look.color(key);
    if !palette_of(&look.theme, look.is_dark).has(key) {
        return color.to_owned();
    }
    match look.chosen("tones") {
        "pastel" => mixed(color, "#ffffff", 0.35),
        "muted" => mixed(color, look.color("quiet"), 0.45),
        "two" => look.accent(),
        "one" => look.color("folder").to_owned(),
        "ink" => look.color("text").to_owned(),
        _ => color.to_owned(),
    }
}
