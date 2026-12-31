//! The files and the places of Glint in each look that its icons can have, large and as small as they are in a list,
//! where the sign fills nearly all of them.

use super::emblems::emblem_of;
use super::hues::body_of;
use super::tones::{BLACK, READS, WHITE, read_on, toward};
use crate::making::color::mixed;
use crate::making::js;
use crate::making::poster::look::{DOWN, Look, filled, lined, n, painted, path, rect, shaded};

/// Under this many pixels a picture is drawn from its small shape.
pub const SMALL: f64 = 28.0;

/// How many times as large a sign on 24 by 24 is in this size.
#[must_use]
pub fn scale_of(size: f64) -> String {
    js::text(js::round((size / 24.0) * 1e4) / 1e4)
}

/// What a picture is drawn with.
#[derive(Debug, Clone, Copy)]
pub struct Paints<'paints> {
    /// Its color.
    pub color: &'paints str,
    /// The color of outlines.
    pub ink: &'paints str,
    /// The ground that is seen through a hole in it.
    pub ground: &'paints str,
    /// Whether it is drawn from its small shape.
    pub is_small: bool,
    /// The strokes of its sign on a ground of 24 by 24.
    pub strokes: &'static str,
}

impl Paints<'_> {
    /// The sign at this place and in this size, in a color. Its lines are always round.
    fn sign(&self, x: f64, y: f64, size: f64, color: &str, wide: f64) -> String {
        self.faint_sign([x, y, size], color, wide, 1.0)
    }

    /// The same, of which only so much is seen.
    fn faint_sign(&self, [x, y, size]: [f64; 3], color: &str, wide: f64, much: f64) -> String {
        let at = format!(r#"transform="translate({} {}) scale({})""#, n(x), n(y), scale_of(size));
        let line = lined(color, wide, much);
        path(
            self.strokes,
            &format!(r#"{at} {line} stroke-linecap="round" stroke-linejoin="round""#),
        )
    }

    /// Whether what is seen on its ground has to be light.
    fn is_on_dark(&self) -> bool {
        read_on(WHITE, self.ground, READS) == WHITE
    }
}

fn pale(color: &str) -> String {
    toward(color, WHITE, 0.72)
}

fn bright(color: &str) -> String {
    toward(color, WHITE, 0.35)
}

fn deep(color: &str) -> String {
    toward(color, BLACK, 0.22)
}

fn dark(color: &str) -> String {
    toward(color, BLACK, 0.5)
}

/// What a shape is filled with where nothing is seen through it.
fn full(color: &str) -> String {
    filled(color, 1.0)
}

const PAGE: &str =
    "M13 3h15.5a3 3 0 0 1 2.1.9l8.5 8.5a3 3 0 0 1 .9 2.1V40a5 5 0 0 1-5 5H13a5 5 0 0 1-5-5V8a5 5 0 0 1 5-5z";
const FOLD: &str = "M29.5 3.3v7.2a4 4 0 0 0 4 4h6.2a3 3 0 0 0-.7-1.1l-8.4-8.4a3 3 0 0 0-1.1-.7z";
const TUBE: &str =
    "M9.7 4h20.4a3 3 0 0 1 2.1.9l8.2 8.2a3 3 0 0 1 .9 2.1V41a3 3 0 0 1-3 3H9.7a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3z";
const BLOB: &str = "M11 20L37 18.6L38 24L36.6 34L37.6 40L12 41L10.6 34L12 27z";

// ----------------------------------------------------------------------------------- The files on a ground of 48 by 48

fn glint_page(paints: &Paints, look: &Look) -> String {
    let body = body_of(paints.color);
    let [head, foot] = [toward(&body, WHITE, 0.2), toward(&body, BLACK, 0.08)];
    [
        path(PAGE, &painted(look, &format!("{head} to {foot} at 160"), 1.0)),
        path(FOLD, &filled(WHITE, 0.42)),
        paints.sign(14.5, 19.5, 19.0, WHITE, 2.4),
    ]
    .concat()
}

fn flat_page(paints: &Paints) -> String {
    let Paints {
        color,
        ground,
        is_small,
        ..
    } = *paints;
    let [corner, top] = if is_small {
        ["M31 3H32A8 8 0 0 1 40 11V12.3H31z", "M8 3H31V12H8z"]
    } else {
        ["M27 3H28A12 12 0 0 1 40 15V17H27z", "M8 3H28V17H8z"]
    };
    let [body, mark] = if is_small {
        [
            rect(8.0, 11.0, 32.0, 34.0, 0.0, &full(color)),
            paints.sign(8.0, 10.7, 32.0, ground, 2.3),
        ]
    } else {
        [
            rect(8.0, 15.0, 32.0, 30.0, 0.0, &full(color)),
            paints.sign(14.5, 20.25, 19.0, ground, 2.5),
        ]
    };
    [
        path(corner, &full(&bright(color))),
        path(top, &full(&deep(color))),
        body,
        mark,
    ]
    .concat()
}

fn line_page(paints: &Paints) -> String {
    let color = paints.color;
    if paints.is_small {
        let paint = format!(r#"{} stroke="{color}" stroke-width="2.7""#, filled(color, 0.13));
        return [path(TUBE, &paint), paints.sign(8.0, 10.7, 32.0, color, 2.3)].concat();
    }
    let paint = format!(r#"{} stroke="{color}" stroke-width="1.5""#, filled(color, 0.1));
    [
        path(PAGE, &paint),
        path("M29 3.8v7a3.6 3.6 0 0 0 3.6 3.6h7", &lined(color, 1.5, 1.0)),
        paints.sign(14.5, 20.0, 19.0, color, 2.0),
    ]
    .concat()
}

fn neon_page(paints: &Paints) -> String {
    let color = paints.color;
    let is_dark = paints.is_on_dark();
    let ink = if is_dark { WHITE.to_owned() } else { dark(color) };
    let [x, y, size] = if paints.is_small {
        [8.0, 10.7, 32.0]
    } else {
        [14.5, 20.0, 19.0]
    };
    [
        path(TUBE, &filled(color, if is_dark { 0.14 } else { 0.22 })),
        path(TUBE, &lined(color, 7.0, 0.18)),
        path(TUBE, &lined(color, 2.7, 1.0)),
        paints.faint_sign([x, y, size], color, 4.6, 0.45),
        paints.sign(x, y, size, &ink, 2.1),
    ]
    .concat()
}

fn glass_page(paints: &Paints, look: &Look) -> String {
    let color = paints.color;
    let body = path(PAGE, &painted(look, &format!("{color} to {}", deep(color)), 1.0));
    let corner = path("M29.3 3.3v10.4H40z", &filled(&dark(color), 0.8));
    if paints.is_small {
        let line = rect(8.0, 3.0, 21.0, 2.6, 0.0, &filled(WHITE, 0.5));
        [body, line, corner, paints.sign(8.0, 10.7, 32.0, WHITE, 2.3)].concat()
    } else {
        let edge = path(PAGE, &lined(WHITE, 1.0, 0.45));
        [body, edge, corner, paints.sign(14.5, 20.0, 19.0, WHITE, 2.4)].concat()
    }
}

fn block_page(paints: &Paints) -> String {
    let Paints {
        color, ink, is_small, ..
    } = *paints;
    if is_small {
        return [
            path("M8 13.7H40V45H8z", &full(ink)),
            path("M8 3H29.3V13.7H40V40H8z", &full(color)),
            path("M29.3 3L40 13.7H29.3z", &full(ink)),
            paints.sign(8.0, 8.0, 32.0, BLACK, 2.3),
        ]
        .concat();
    }
    [
        path("M38 14.2L40 16.2V45H11.6V43H38z", &full(ink)),
        path("M8 3H26.8L36.4 12.6V41.4H8z", &full(ink)),
        path("M10.4 5.4H26.8V12.6H34V39H10.4z", &full(color)),
        paints.sign(14.1, 18.1, 18.0, &pale(color), 2.6),
        paints.sign(13.2, 17.2, 18.0, BLACK, 2.6),
    ]
    .concat()
}

fn pixel_page(paints: &Paints) -> String {
    let color = paints.color;
    if paints.is_small {
        return [
            path("M6 0H33V3H36V6H39V9H42V12H45V48H3V3H6z", &full(&dark(color))),
            path("M6 3H30V12H42V45H6z", &full(WHITE)),
            path("M30 3H33V6H36V9H39V12H30z", &full(color)),
            paints.sign(8.0, 13.0, 30.0, &deep(color), 3.0),
        ]
        .concat();
    }
    [
        path(
            "M10 3H32V5H34V7H36V9H38V11H40V43H38V45H10V43H8V5H10z",
            &full(&dark(color)),
        ),
        path("M10 5H30V13H38V41H10z", &full(WHITE)),
        path("M30 5H32V7H34V9H36V11H30z", &full(color)),
        path("M36 15H38V43H10V41H36z", &full(&pale(color))),
        paints.sign(12.5, 18.0, 22.0, &deep(color), 3.0),
    ]
    .concat()
}

fn sketch_page(paints: &Paints) -> String {
    let Paints {
        color, ink, is_small, ..
    } = *paints;
    let (blob, wide) = if is_small {
        (
            "M8 7C14 5 24 7 30 6L40 16C39 26 41 36 39 42C28 44 16 43 8 42C7 30 9 18 8 7z",
            2.4,
        )
    } else {
        (BLOB, 1.6)
    };
    let edge = "M9 3.2L31 4L40.6 13.6L40 45L8 44.4L9.4 2.4M30.4 3.6L30.2 13.4L41 13.8";
    let sign = if is_small {
        paints.sign(8.5, 11.5, 32.0, ink, 2.3)
    } else {
        paints.sign(13.5, 19.5, 20.0, ink, 2.4)
    };
    [
        path(blob, &filled(color, 0.95)),
        path(edge, &lined(ink, wide, 1.0)),
        sign,
    ]
    .concat()
}

/// The looks that have a sign on a file's color, which can't be nearly white itself then.
const SOLID: [&str; 4] = ["flat", "glass", "block", "pixel"];

/// The color of a picture as the look of the icons can have it.
fn solid(look: &Look, color: &str) -> String {
    if SOLID.contains(&look.chosen("icons")) {
        read_on(color, WHITE, 1.7)
    } else {
        color.to_owned()
    }
}

/// A file of this color, on a ground of 48 by 48.
#[must_use]
pub fn page_of(look: &Look, paints: &Paints) -> String {
    let color = &solid(look, paints.color);
    let paints = &Paints { color, ..*paints };
    match look.chosen("icons") {
        "flat" => flat_page(paints),
        "line" => line_page(paints),
        "neon" => neon_page(paints),
        "glass" => glass_page(paints, look),
        "block" => block_page(paints),
        "pixel" => pixel_page(paints),
        "sketch" => sketch_page(paints),
        _ => glint_page(paints, look),
    }
}

// ---------------------------------------------------------------------------------- The places on a ground of 24 by 24

fn flat_place(paints: &Paints) -> String {
    let (way, at) = if paints.is_small {
        ("M1.3 1.3H17.3A5.3 5.3 0 0 1 22.7 6.7V22.7H1.3z", 4.0)
    } else {
        ("M2 2H16.5A5.5 5.5 0 0 1 22 7.5V22H2z", 5.0)
    };
    let ink = mixed(paints.color, paints.ink, 0.25);
    [
        path(way, &filled(paints.color, 0.2)),
        paints.sign(at, at, 24.0 - at * 2.0, &ink, 2.25),
    ]
    .concat()
}

fn line_place(paints: &Paints) -> String {
    let color = paints.color;
    if paints.is_small {
        return paints.sign(2.0, 2.0, 20.0, color, 2.0);
    }
    [
        path("M21.3 8.2A10 10 0 1 1 15.8 2.7", &lined(color, 0.7, 1.0)),
        paints.sign(5.8, 5.8, 12.4, color, 2.1),
    ]
    .concat()
}

fn neon_place(paints: &Paints) -> String {
    let color = paints.color;
    if paints.is_on_dark() {
        [
            paints.faint_sign([4.0, 4.0, 16.0], color, 5.0, 0.22),
            paints.sign(4.0, 4.0, 16.0, &bright(color), 2.25),
        ]
        .concat()
    } else {
        paints.sign(4.0, 4.0, 16.0, &deep(color), 2.25)
    }
}

fn glass_place(paints: &Paints, look: &Look) -> String {
    let color = paints.color;
    let (x, wide, round) = (1.4, 21.2, 8.0);
    let body = shaded(look, &[(0.0, color, 0.14), (1.0, color, 0.34)], DOWN);
    let inner = lined(&pale(color), 0.5, 0.5);
    [
        rect(x, x, wide, wide, round, &body),
        rect(x, x, wide, wide, round, &lined(color, 0.5, 0.7)),
        rect(x + 0.5, x + 0.5, wide - 1.0, wide - 1.0, round - 0.5, &inner),
        paints.sign(4.0, 4.0, 16.0, &mixed(color, paints.ink, 0.2), 2.2),
    ]
    .concat()
}

fn block_place(paints: &Paints) -> String {
    let color = paints.color;
    let (at, off) = if paints.is_small { (1.3, 4.0) } else { (2.9, 5.4) };
    let size = 24.0 - off * 2.0;
    [
        rect(at, at, 24.0 - at * 2.0, 24.0 - at * 2.0, 0.0, &full(color)),
        paints.sign(off + 0.6, off + 0.6, size, &pale(color), 2.35),
        paints.sign(off, off, size, BLACK, 2.35),
    ]
    .concat()
}

fn pixel_place(paints: &Paints) -> String {
    let color = paints.color;
    [
        path("M3 1.5H21V3H22.5V21H21V22.5H3V21H1.5V3H3z", &full(&dark(color))),
        path("M3 3H21V4.5H4.5V21H3z", &full(color)),
        rect(4.5, 4.5, 15.0, 15.0, 0.0, &full(&deep(color))),
        paints.sign(4.5, 4.5, 15.0, &pale(color), 2.8),
    ]
    .concat()
}

fn sketch_place(paints: &Paints) -> String {
    let blob = "M5.9 8.6C8 5 16 5.6 20.3 8.4C22 12 20.6 16 17.2 19.8C12 20.6 7 20 5.9 18.6C4.4 15 4.6 11 5.9 8.6z";
    [
        path(blob, &filled(paints.color, 0.8)),
        paints.sign(4.0, 4.0, 16.0, paints.ink, 2.25),
    ]
    .concat()
}

/// The place `name` in this color, on a ground of 24 by 24.
#[must_use]
pub fn place_of(look: &Look, name: &str, paints: &Paints, is_dark: bool) -> String {
    let color = &solid(look, paints.color);
    let paints = &Paints { color, ..*paints };
    match look.chosen("icons") {
        "flat" => flat_place(paints),
        "line" => line_place(paints),
        "neon" => neon_place(paints),
        "glass" => glass_place(paints, look),
        "block" => block_place(paints),
        "pixel" => pixel_place(paints),
        "sketch" => sketch_place(paints),
        _ => emblem_of(look, name, color, is_dark),
    }
}
