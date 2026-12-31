//! The effects that put a theme in another season, or in another year.

use super::dyes::{made, tinted, to, to_much};
use super::filter::Brought::{Level, Text};
use super::filter::{Dye, Dyes, Recipe, own};
use crate::english;
use crate::making::color::{Lch, changed, color_of, lch_of, mixed, way_round};
use std::rc::Rc;

/// Where each place on the wheel goes in autumn: green to olive and ocher, blue to teal, and violet to plum.
const TURNING: [[f64; 2]; 9] = [
    [0.0, 12.0],
    [30.0, 30.0],
    [60.0, 52.0],
    [95.0, 78.0],
    [145.0, 112.0],
    [190.0, 135.0],
    [260.0, 235.0],
    [300.0, 350.0],
    [360.0, 372.0],
];

/// The place on the wheel that `h` has in autumn.
fn in_autumn(h: f64) -> f64 {
    let at = TURNING.iter().position(|[end, _]| h <= *end).map_or(1, |at| at.max(1));
    let ([start, before], [end, after]) = (TURNING[at - 1], TURNING[at]);
    before + way_round(before, after) * ((h - start) / (end - start))
}

/// Each of them, in the order in which they are shown.
pub static TIME: [Recipe; 5] = [
    Recipe {
        id: "autumn",
        label: english!("Autumn"),
        detail: english!("Moss, ocher and rust, and leaves that fall"),
        dyes: |is_dark, _| {
            let leaf = made(move |lch| Lch {
                l: lch.l * 0.7 + if is_dark { 0.2 } else { 0.16 },
                c: (lch.c * if lch.h > 150.0 && lch.h < 280.0 { 0.5 } else { 0.85 }).min(0.16),
                h: in_autumn(lch.h),
            });
            if is_dark {
                Dyes {
                    window: to(0.26, 0.05, 118.0),
                    foot: Some(to(0.31, 0.085, 42.0)),
                    sheet: to(0.21, 0.022, 62.0),
                    panel: to(0.26, 0.03, 60.0),
                    text: to(0.94, 0.03, 85.0),
                    quiet: to(0.77, 0.05, 78.0),
                    accent: Rc::clone(&leaf),
                    sign: leaf,
                    own: Some(own([
                        ("weatherColor", "#e07a2c"),
                        ("patternColor", "#d98a3d"),
                        ("glow", "#e2662a to #d9a12e"),
                    ])),
                    at: None,
                    folder: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.9, 0.075, 112.0),
                    foot: Some(to(0.84, 0.09, 58.0)),
                    sheet: to(0.972, 0.018, 85.0),
                    panel: to(0.985, 0.013, 85.0),
                    text: to(0.29, 0.045, 45.0),
                    quiet: to(0.46, 0.055, 55.0),
                    accent: Rc::clone(&leaf),
                    sign: leaf,
                    own: Some(own([
                        ("weatherColor", "#d9641c"),
                        ("patternColor", "#a8551c"),
                        ("glow", "#ef8a3c to #e8b84a"),
                    ])),
                    at: None,
                    folder: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("weather", Text("leaves")),
            ("weatherStrength", Level(45.0)),
            ("glowFrom", Text("own")),
            ("glowShape", Text("horizon")),
            ("glowStrength", Level(45.0)),
            ("pattern", Text("leaves")),
            ("patternStrength", Level(60.0)),
            ("headFont", Text("Georgia")),
        ],
        keeps: Some(0.55),
    },
    Recipe {
        id: "first-snow",
        label: english!("First snow"),
        detail: english!("White and pale blue, and flakes that fall"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.2, 0.035, 258.0),
                    foot: Some(to(0.33, 0.035, 250.0)),
                    sheet: to(0.235, 0.03, 256.0),
                    panel: to(0.285, 0.034, 255.0),
                    text: to(0.98, 0.006, 240.0),
                    quiet: to(0.82, 0.022, 245.0),
                    accent: tinted(235.0, 0.08, 0.35),
                    sign: tinted(235.0, 0.05, 0.42),
                    folder: Some(to_much(0.85, 0.05, 236.0, 0.9)),
                    own: Some(own([("weatherColor", "#ffffff"), ("glow", "#dcecff")])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.93, 0.02, 240.0),
                    foot: Some(to(0.985, 0.004, 240.0)),
                    sheet: to(0.99, 0.003, 240.0),
                    panel: to(1.0, 0.0, 0.0),
                    text: to(0.3, 0.035, 250.0),
                    quiet: to(0.49, 0.035, 248.0),
                    accent: tinted(245.0, 0.1, 0.35),
                    sign: tinted(240.0, 0.08, 0.42),
                    folder: Some(to_much(0.82, 0.07, 236.0, 0.9)),
                    own: Some(own([("weatherColor", "#9fc0dd"), ("glow", "#ffffff")])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("weather", Text("snow")),
            ("weatherStrength", Level(65.0)),
            ("scene", Text("peaks")),
            ("sceneStrength", Level(60.0)),
            ("glowFrom", Text("own")),
            ("glowShape", Text("horizon")),
            ("glowStrength", Level(45.0)),
            ("lines", Text("none")),
            ("corners", Text("round")),
            ("icons", Text("glass")),
        ],
        keeps: Some(0.55),
    },
    Recipe {
        id: "sepia",
        label: english!("Sepia"),
        detail: english!("An old photograph, all in brown"),
        dyes: |is_dark, _| {
            let brown = |c: f64| -> Dye {
                Rc::new(move |color, _| {
                    let Lch { l, h, .. } = lch_of(color);
                    color_of(Lch {
                        l: if is_dark { 0.55 + l * 0.32 } else { 0.24 + l * 0.42 },
                        c,
                        h: 62.0 + way_round(62.0, h) * 0.06,
                    })
                })
            };
            if is_dark {
                Dyes {
                    window: to_much(0.265, 0.03, 66.0, 0.95),
                    sheet: to_much(0.29, 0.03, 70.0, 0.95),
                    panel: to_much(0.335, 0.034, 70.0, 0.95),
                    text: to_much(0.91, 0.045, 82.0, 0.95),
                    quiet: to_much(0.74, 0.05, 74.0, 0.95),
                    accent: brown(0.095),
                    sign: brown(0.065),
                    foot: None,
                    at: None,
                    folder: None,
                    line: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_much(0.89, 0.045, 80.0, 0.95),
                    sheet: to_much(0.94, 0.036, 84.0, 0.95),
                    panel: to_much(0.96, 0.028, 84.0, 0.95),
                    text: to_much(0.29, 0.045, 52.0, 0.95),
                    quiet: to_much(0.45, 0.055, 58.0, 0.95),
                    accent: brown(0.1),
                    sign: brown(0.07),
                    foot: None,
                    at: None,
                    folder: None,
                    line: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("vignette")),
            ("glowStrength", Level(0.0)),
            ("weather", Text("none")),
            ("headFont", Text("Georgia")),
            ("tiles", Text("polaroid")),
            ("icons", Text("flat")),
        ],
        keeps: Some(0.4),
    },
    Recipe {
        id: "faded-photo",
        label: english!("Faded photo"),
        detail: english!("A print from the seventies that hung in the sun"),
        dyes: |is_dark, _| {
            let washed: Dye = Rc::new(move |color, _| {
                let pale = color_of(Lch {
                    l: lch_of(color).l,
                    c: 0.05,
                    h: 60.0,
                });
                let sunned = mixed(color, &pale, 0.25);
                changed(&sunned, |lch| Lch {
                    l: lch.l * 0.6 + if is_dark { 0.3 } else { 0.25 },
                    c: lch.c * 0.55,
                    ..lch
                })
            });
            if is_dark {
                Dyes {
                    window: to(0.3, 0.032, 195.0),
                    foot: Some(to(0.34, 0.03, 30.0)),
                    at: Some(135.0),
                    sheet: to(0.325, 0.022, 195.0),
                    panel: to(0.365, 0.024, 192.0),
                    text: to(0.91, 0.032, 85.0),
                    quiet: to(0.78, 0.035, 75.0),
                    accent: Rc::clone(&washed),
                    sign: washed,
                    folder: None,
                    line: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to(0.89, 0.04, 70.0),
                    foot: Some(to(0.88, 0.035, 20.0)),
                    at: Some(135.0),
                    sheet: to(0.95, 0.024, 80.0),
                    panel: to(0.965, 0.018, 80.0),
                    text: to(0.37, 0.035, 200.0),
                    quiet: to(0.51, 0.03, 205.0),
                    accent: Rc::clone(&washed),
                    sign: washed,
                    folder: None,
                    line: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("grain")),
            ("glowStrength", Level(20.0)),
            ("depth", Text("soft")),
            ("corners", Text("slight")),
            ("tiles", Text("polaroid")),
            ("icons", Text("flat")),
        ],
        keeps: Some(0.5),
    },
    Recipe {
        id: "noir",
        label: english!("Noir"),
        detail: english!("Black and white with hard light, and rain"),
        dyes: |is_dark, _| {
            let gray: Dye = Rc::new(move |color, key| {
                if key == "red" {
                    color_of(Lch {
                        l: if is_dark { 0.62 } else { 0.48 },
                        c: 0.2,
                        h: 25.0,
                    })
                } else {
                    changed(color, |lch| Lch {
                        l: if is_dark { 0.5 + lch.l * 0.45 } else { lch.l * 0.75 },
                        c: 0.0,
                        ..lch
                    })
                }
            });
            if is_dark {
                Dyes {
                    window: to_much(0.28, 0.0, 0.0, 0.97),
                    foot: Some(to_much(0.09, 0.0, 0.0, 0.97)),
                    at: Some(115.0),
                    sheet: to_much(0.15, 0.0, 0.0, 0.97),
                    panel: to_much(0.21, 0.0, 0.0, 0.97),
                    text: to_much(0.99, 0.0, 0.0, 1.0),
                    quiet: to_much(0.75, 0.0, 0.0, 1.0),
                    accent: to_much(0.97, 0.0, 0.0, 1.0),
                    sign: gray,
                    line: Some(to_much(0.45, 0.0, 0.0, 1.0)),
                    own: Some(own([("weatherColor", "#ffffff"), ("glow", "#ffffff")])),
                    folder: None,
                }
            } else {
                Dyes {
                    window: to_much(0.95, 0.0, 0.0, 0.97),
                    foot: Some(to_much(0.76, 0.0, 0.0, 0.97)),
                    at: Some(115.0),
                    sheet: to_much(0.985, 0.0, 0.0, 0.97),
                    panel: to_much(1.0, 0.0, 0.0, 0.97),
                    text: to_much(0.08, 0.0, 0.0, 1.0),
                    quiet: to_much(0.4, 0.0, 0.0, 1.0),
                    accent: to_much(0.12, 0.0, 0.0, 1.0),
                    sign: gray,
                    line: Some(to_much(0.6, 0.0, 0.0, 1.0)),
                    own: Some(own([("weatherColor", "#444444"), ("glow", "#ffffff")])),
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("vignette")),
            ("weather", Text("rain")),
            ("weatherStrength", Level(45.0)),
            ("glowFrom", Text("own")),
            ("glowShape", Text("corner")),
            ("glowStrength", Level(60.0)),
            ("headFont", Text("Times New Roman")),
            ("marks", Text("solid")),
            ("depth", Text("deep")),
        ],
        keeps: Some(0.35),
    },
];
