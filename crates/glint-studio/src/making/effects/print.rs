//! The effects that put a theme on paper or on a board: printed, or drawn by hand.

use super::dyes::{away_from, made, nearest, only, to, to_much};
use super::filter::Brought::{Flag, Level, Text};
use super::filter::{Dye, Dyes, Recipe, color_in, own};
use crate::english;
use crate::making::color::{Lch, changed, color_of, lch_of, middle, mixed};
use std::rc::Rc;

/// The inks of a stencil printer: blue, pink, red, orange, yellow, green, teal and violet.
const INKS: [&str; 8] = [
    "#0078bf", "#ff48b0", "#ff5c4d", "#ff7a2f", "#f5c400", "#00a95c", "#00838a", "#765ba7",
];

/// The strong color of a poster, for a theme whose accent is gray.
const RED: f64 = 28.0;

/// Each of them, in the order in which they are shown.
pub static PRINT: [Recipe; 5] = [
    Recipe {
        id: "newsprint",
        label: english!("Newsprint"),
        detail: english!("Black ink on cheap gray paper, under a headline"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to_much(0.2, 0.007, 85.0, 0.94),
                    sheet: to_much(0.228, 0.008, 85.0, 0.94),
                    panel: to_much(0.27, 0.008, 85.0, 0.94),
                    text: to_much(0.91, 0.014, 90.0, 0.95),
                    quiet: to_much(0.74, 0.014, 88.0, 0.92),
                    accent: made(|lch| Lch {
                        l: lch.l * 0.6 + 0.29,
                        c: lch.c * 0.75,
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.5 + 0.4,
                        c: (lch.c * 0.15).min(0.018),
                        ..lch
                    }),
                    line: Some(to(0.55, 0.01, 85.0)),
                    foot: None,
                    at: None,
                    folder: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_much(0.9, 0.014, 92.0, 0.94),
                    sheet: to_much(0.935, 0.013, 92.0, 0.94),
                    panel: to_much(0.955, 0.011, 92.0, 0.94),
                    text: to_much(0.18, 0.006, 60.0, 0.95),
                    quiet: to_much(0.4, 0.008, 70.0, 0.92),
                    accent: made(|lch| Lch {
                        l: lch.l * 0.5 + 0.22,
                        c: lch.c * 0.8,
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.5 + 0.18,
                        c: (lch.c * 0.15).min(0.018),
                        ..lch
                    }),
                    line: Some(to(0.5, 0.008, 80.0)),
                    foot: None,
                    at: None,
                    folder: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("grain")),
            ("glowStrength", Level(0.0)),
            ("pattern", Text("dots")),
            ("patternStrength", Level(30.0)),
            ("weather", Text("none")),
            ("headFont", Text("Times New Roman")),
            ("headWeight", Text("heavy")),
            ("lines", Text("clear")),
            ("rows", Text("ruled")),
            ("depth", Text("none")),
            ("corners", Text("square")),
            ("marks", Text("line")),
            ("strokes", Text("thin")),
            ("font", Text("Georgia")),
        ],
        keeps: Some(0.35),
    },
    Recipe {
        id: "two-inks",
        label: english!("Two inks"),
        detail: english!("Two flat colors on rough paper, and a third where they meet"),
        dyes: |is_dark, seen| {
            let first = nearest(&middle(color_in(seen, "accent")), &INKS);
            let h = lch_of(first).h;
            let far: Vec<&str> = INKS.into_iter().filter(|ink| away_from(ink, h) > 70.0).collect();
            let second = nearest(color_in(seen, "folder"), &far);
            let both = changed(&mixed(first, second, 0.5), |lch| Lch { l: lch.l * 0.75, ..lch });
            let inked: Dye = Rc::new(move |color, _| nearest(color, &[first, second, &both]).to_owned());
            if is_dark {
                Dyes {
                    window: to_much(0.2, 0.02, h, 0.94),
                    sheet: to_much(0.225, 0.02, h, 0.94),
                    panel: to_much(0.265, 0.022, h, 0.94),
                    text: to_much(0.95, 0.015, 90.0, 0.95),
                    quiet: to_much(0.78, 0.03, h, 0.95),
                    accent: only(first),
                    folder: Some(only(second)),
                    sign: inked,
                    own: Some(own([("patternColor", second)])),
                    foot: None,
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to_much(0.94, 0.018, 92.0, 0.94),
                    sheet: to_much(0.965, 0.014, 92.0, 0.94),
                    panel: to_much(0.98, 0.01, 92.0, 0.94),
                    text: only(&color_of(Lch { l: 0.3, c: 0.1, h })),
                    quiet: only(&color_of(Lch { l: 0.46, c: 0.1, h })),
                    accent: only(first),
                    folder: Some(only(second)),
                    sign: inked,
                    own: Some(own([("patternColor", second)])),
                    foot: None,
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("grain")),
            ("glowStrength", Level(0.0)),
            ("pattern", Text("dots")),
            ("patternStrength", Level(90.0)),
            ("weather", Text("none")),
            ("tones", Text("kinds")),
            ("marks", Text("solid")),
            ("headWeight", Text("heavy")),
            ("lines", Text("none")),
            ("depth", Text("hard")),
            ("icons", Text("flat")),
        ],
        keeps: Some(0.35),
    },
    Recipe {
        id: "swiss-poster",
        label: english!("Swiss poster"),
        detail: english!("Much space, one strong color and a very large name"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to_much(0.16, 0.0, 0.0, 0.95),
                    sheet: to_much(0.16, 0.0, 0.0, 0.95),
                    panel: to_much(0.22, 0.0, 0.0, 0.95),
                    text: to_much(0.98, 0.0, 0.0, 0.95),
                    quiet: to_much(0.76, 0.0, 0.0, 0.95),
                    accent: made(|lch| Lch {
                        l: 0.68,
                        c: 0.24,
                        h: if lch.c < 0.03 { RED } else { lch.h },
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.5 + 0.42,
                        c: (lch.c * 0.12).min(0.015),
                        ..lch
                    }),
                    folder: Some(only("#ffffff")),
                    line: Some(to(0.9, 0.0, 0.0)),
                    foot: None,
                    at: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_much(0.985, 0.0, 0.0, 0.95),
                    sheet: to_much(0.985, 0.0, 0.0, 0.95),
                    panel: to_much(1.0, 0.0, 0.0, 0.95),
                    text: to_much(0.14, 0.0, 0.0, 0.95),
                    quiet: to_much(0.42, 0.0, 0.0, 0.95),
                    accent: made(|lch| Lch {
                        l: 0.58,
                        c: 0.25,
                        h: if lch.c < 0.03 { RED } else { lch.h },
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.5 + 0.12,
                        c: (lch.c * 0.12).min(0.015),
                        ..lch
                    }),
                    folder: Some(only("#0a0a0a")),
                    line: Some(to(0.14, 0.0, 0.0)),
                    foot: None,
                    at: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("none")),
            ("weather", Text("none")),
            ("pattern", Text("none")),
            ("glowStrength", Level(0.0)),
            ("seeThrough", Level(0.0)),
            ("depth", Text("none")),
            ("corners", Text("square")),
            ("marks", Text("solid")),
            ("lines", Text("bold")),
            ("rows", Text("ruled")),
            ("headFont", Text("Arial")),
            ("headWeight", Text("heavy")),
            ("headCover", Text("block")),
            ("headAlign", Text("start")),
            ("headBand", Flag(false)),
            ("headChips", Flag(false)),
            ("headPicture", Flag(false)),
            ("head", Text("poster")),
            ("icons", Text("flat")),
            ("font", Text("Arial")),
        ],
        keeps: Some(0.2),
    },
    Recipe {
        id: "blueprint",
        label: english!("Blueprint"),
        detail: english!("Thin lines on squared paper, in blue and white"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to_much(0.33, 0.1, 253.0, 0.92),
                    sheet: to_much(0.345, 0.1, 253.0, 0.92),
                    panel: to_much(0.29, 0.09, 253.0, 0.92),
                    text: to_much(0.965, 0.015, 245.0, 0.95),
                    quiet: to_much(0.83, 0.05, 248.0, 0.92),
                    accent: made(|lch| Lch {
                        l: 0.84,
                        c: lch.c.min(0.12),
                        ..lch
                    }),
                    sign: to_much(0.88, 0.045, 248.0, 0.75),
                    line: Some(to(0.7, 0.08, 250.0)),
                    own: Some(own([("patternColor", "#a9cdf2")])),
                    foot: None,
                    at: None,
                    folder: None,
                }
            } else {
                Dyes {
                    window: to_much(0.95, 0.014, 240.0, 0.92),
                    sheet: to_much(0.975, 0.008, 240.0, 0.92),
                    panel: to_much(0.99, 0.005, 240.0, 0.92),
                    text: to_much(0.36, 0.115, 258.0, 0.95),
                    quiet: to_much(0.5, 0.09, 256.0, 0.92),
                    accent: made(|lch| Lch {
                        l: 0.52,
                        c: lch.c.max(0.12),
                        ..lch
                    }),
                    sign: to_much(0.48, 0.12, 256.0, 0.75),
                    line: Some(to(0.75, 0.07, 252.0)),
                    own: Some(own([("patternColor", "#3f78c4")])),
                    foot: None,
                    at: None,
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("pattern", Text("grid")),
            ("patternStrength", Level(75.0)),
            ("glowStrength", Level(0.0)),
            ("film", Text("none")),
            ("weather", Text("none")),
            ("lines", Text("clear")),
            ("depth", Text("none")),
            ("rows", Text("ruled")),
            ("headFont", Text("Bahnschrift")),
            ("headCase", Text("upper")),
            ("corners", Text("square")),
            ("marks", Text("outline")),
            ("strokes", Text("thin")),
            ("address", Text("line")),
            ("icons", Text("line")),
            ("font", Text("Bahnschrift")),
        ],
        keeps: Some(0.3),
    },
    Recipe {
        id: "chalkboard",
        label: english!("Chalkboard"),
        detail: english!("Colored chalk on a green board"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to_much(0.285, 0.035, 165.0, 0.94),
                    sheet: to_much(0.31, 0.034, 166.0, 0.94),
                    panel: to_much(0.35, 0.034, 166.0, 0.94),
                    text: to_much(0.94, 0.012, 100.0, 0.95),
                    quiet: to_much(0.79, 0.02, 140.0, 0.95),
                    accent: made(|lch| Lch {
                        l: 0.86,
                        c: lch.c.min(0.11),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: 0.86,
                        c: lch.c.min(0.09),
                        ..lch
                    }),
                    line: Some(to(0.62, 0.02, 160.0)),
                    own: Some(own([("patternColor", "#dfe8df")])),
                    foot: None,
                    at: None,
                    folder: None,
                }
            } else {
                Dyes {
                    window: to_much(0.86, 0.022, 160.0, 0.94),
                    sheet: to_much(0.935, 0.012, 150.0, 0.94),
                    panel: to_much(0.955, 0.01, 150.0, 0.94),
                    text: to_much(0.32, 0.03, 165.0, 0.95),
                    quiet: to_much(0.47, 0.028, 165.0, 0.95),
                    accent: made(|lch| Lch {
                        l: 0.52,
                        c: lch.c.min(0.13),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: 0.6,
                        c: lch.c.min(0.13),
                        ..lch
                    }),
                    line: Some(to(0.6, 0.02, 160.0)),
                    own: Some(own([("patternColor", "#4d6a5c")])),
                    foot: None,
                    at: None,
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("grain")),
            ("pattern", Text("hatch")),
            ("patternStrength", Level(70.0)),
            ("glowStrength", Level(0.0)),
            ("weather", Text("none")),
            ("headFont", Text("Segoe Print")),
            ("lines", Text("clear")),
            ("depth", Text("none")),
            ("marks", Text("outline")),
            ("strokes", Text("thick")),
            ("corners", Text("slight")),
            ("icons", Text("sketch")),
        ],
        keeps: Some(0.35),
    },
];
