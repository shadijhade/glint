//! The effects that show a theme on another screen: an old one, one of paper, one of glowing tubes.

use super::dyes::{away_from, made, nearest, only, to, to_much};
use super::filter::Brought::{Level, Text};
use super::filter::{Dye, Dyes, Recipe, color_in, own};
use crate::english;
use crate::making::color::{Lch, STRONGEST, color_of, lch_of, middle, strongest, way_round};
use crate::making::js;
use std::rc::Rc;

/// Colors for a light ground, and those for a dark one.
struct Few {
    on_light: [&'static str; 8],
    on_dark: [&'static str; 8],
}

/// The colors of a screen that had only a few: those for a light ground, and those for a dark one.
const FEW: Few = Few {
    on_light: [
        "#800000", "#c04000", "#a08000", "#008000", "#008080", "#000080", "#800080", "#c00060",
    ],
    on_dark: [
        "#ff5555", "#ff9933", "#ffff55", "#55ff55", "#55ffff", "#8080ff", "#ff55ff", "#ff5599",
    ],
};

/// The colors of the small pictures of Windows 11, for a light ground and for a dark one.
const FLUENT: Few = Few {
    on_light: [
        "#c42b1c", "#ca5010", "#9d5d00", "#0f7b0f", "#038387", "#0078d4", "#744da9", "#bf0077",
    ],
    on_dark: [
        "#ff99a4", "#ffa365", "#fce100", "#6ccb5f", "#4cc9cc", "#4cc2ff", "#b9a0ff", "#f08bcb",
    ],
};

/// From cold to hot: how light, how strong, and where on the wheel.
const HEAT: [[f64; 3]; 8] = [
    [0.0, 0.02, 275.0],
    [0.2, 0.09, 288.0],
    [0.35, 0.15, 305.0],
    [0.5, 0.19, 350.0],
    [0.62, 0.21, 28.0],
    [0.74, 0.18, 55.0],
    [0.86, 0.16, 85.0],
    [1.0, 0.05, 105.0],
];

/// The color of what is so hot, from 0 to 1.
fn heat(l: f64) -> String {
    let at = HEAT.iter().position(|[end, ..]| l <= *end).map_or(1, |at| at.max(1));
    let ([cold, weak, place], [hot, strong, next]) = (HEAT[at - 1], HEAT[at]);
    let part = (l - cold) / (hot - cold);
    color_of(Lch {
        l,
        c: weak + (strong - weak) * part,
        h: place + way_round(place, next) * part,
    })
}

/// The strongest color at the place `h` on the wheel that is neither darker nor lighter than this.
fn tube(h: f64, darkest: f64, lightest: f64) -> String {
    let lights = [0.0, 0.2, 0.4, 0.6, 0.8, 1.0].map(|part| darkest + (lightest - darkest) * part);
    let (mut c, mut l) = (f64::NEG_INFINITY, darkest);
    for light in lights {
        let strength = strongest(light, h, STRONGEST);
        if strength > c {
            (c, l) = (strength, light);
        }
    }
    color_of(Lch { l, c, h })
}

/// The color of a glow from the place `h` on the wheel to another.
fn from(h: f64, l: f64, c: f64, other: f64) -> String {
    let near = color_of(Lch { l, c, h });
    let far = color_of(Lch {
        l: l + 0.05,
        c: c * 0.72,
        h: other,
    });
    format!("{near} to {far}")
}

/// Each of them, in the order in which they are shown.
pub static SCREEN: [Recipe; 7] = [
    Recipe {
        id: "neon",
        label: english!("Neon"),
        detail: english!("Glowing tubes, and the light that they throw"),
        dyes: |is_dark, seen| {
            let accent = lch_of(&middle(color_in(seen, "accent")));
            let h = if accent.c < 0.03 { 340.0 } else { accent.h };
            let other = h + if way_round(h, 200.0) > 0.0 { 130.0 } else { -130.0 };
            let lit: Dye = Rc::new(move |color, _| {
                let its = lch_of(color);
                let place = if its.c < 0.03 { h } else { its.h };
                if is_dark {
                    tube(place, 0.68, 0.9)
                } else {
                    tube(place, 0.52, 0.64)
                }
            });
            if is_dark {
                Dyes {
                    window: to_much(0.2, 0.07, h, 0.92),
                    foot: Some(to_much(0.17, 0.06, other, 0.92)),
                    at: Some(145.0),
                    sheet: to_much(0.145, 0.03, 290.0, 0.92),
                    panel: to_much(0.19, 0.04, 290.0, 0.92),
                    text: to_much(0.97, 0.018, 300.0, 0.95),
                    quiet: to_much(0.8, 0.06, 295.0, 0.92),
                    accent: Rc::clone(&lit),
                    sign: lit,
                    line: Some(only(&color_of(Lch { l: 0.42, c: 0.14, h }))),
                    own: Some(own([("glow", &from(h, 0.68, 0.27, other))])),
                    folder: None,
                }
            } else {
                Dyes {
                    window: to_much(0.93, 0.04, h, 0.92),
                    foot: Some(to_much(0.94, 0.035, other, 0.92)),
                    at: Some(145.0),
                    sheet: to_much(0.985, 0.006, 300.0, 0.92),
                    panel: to_much(1.0, 0.0, 0.0, 0.92),
                    text: to_much(0.25, 0.08, 292.0, 0.95),
                    quiet: to_much(0.45, 0.09, 292.0, 0.92),
                    accent: Rc::clone(&lit),
                    sign: lit,
                    line: Some(only(&color_of(Lch { l: 0.85, c: 0.08, h }))),
                    own: Some(own([("glow", &from(h, 0.72, 0.24, other))])),
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("glowFrom", Text("own")),
            ("glowShape", Text("corners")),
            ("glowStrength", Level(85.0)),
            ("film", Text("none")),
            ("tones", Text("kinds")),
            ("lines", Text("clear")),
            ("marks", Text("outline")),
            ("depth", Text("deep")),
            ("corners", Text("round")),
            ("icons", Text("neon")),
        ],
        keeps: Some(0.45),
    },
    Recipe {
        id: "old-terminal",
        label: english!("Old terminal"),
        detail: english!("One glowing color, line by line"),
        dyes: |is_dark, seen| {
            let accent = middle(color_in(seen, "accent"));
            let h = if lch_of(&accent).c > 0.03 && away_from(&accent, 50.0) < 45.0 {
                72.0
            } else {
                148.0
            };
            let one: Dye = Rc::new(move |color, _| {
                let l = lch_of(color).l;
                color_of(if is_dark {
                    Lch {
                        l: 0.62 + l * 0.28,
                        c: 0.17,
                        h,
                    }
                } else {
                    Lch {
                        l: 0.3 + l * 0.32,
                        c: 0.11,
                        h,
                    }
                })
            });
            let lamp = color_of(if is_dark {
                Lch { l: 0.5, c: 0.12, h }
            } else {
                Lch { l: 0.8, c: 0.1, h }
            });
            let lamps = Some(own([("glow", &lamp), ("weatherColor", &lamp)]));
            if is_dark {
                Dyes {
                    window: to_much(0.115, 0.03, h, 0.96),
                    sheet: to_much(0.14, 0.032, h, 0.96),
                    panel: to_much(0.185, 0.04, h, 0.96),
                    text: to_much(0.89, 0.17, h, 0.96),
                    quiet: to_much(0.7, 0.14, h, 0.96),
                    accent: only(&color_of(Lch { l: 0.84, c: 0.2, h })),
                    sign: one,
                    line: Some(only(&color_of(Lch { l: 0.42, c: 0.09, h }))),
                    own: lamps,
                    foot: None,
                    at: None,
                    folder: None,
                }
            } else {
                Dyes {
                    window: to_much(0.91, 0.035, h, 0.96),
                    sheet: to_much(0.95, 0.025, h, 0.96),
                    panel: to_much(0.97, 0.018, h, 0.96),
                    text: to_much(0.32, 0.085, h, 0.96),
                    quiet: to_much(0.47, 0.09, h, 0.96),
                    accent: only(&color_of(Lch { l: 0.45, c: 0.12, h })),
                    sign: one,
                    line: Some(only(&color_of(Lch { l: 0.68, c: 0.08, h }))),
                    own: lamps,
                    foot: None,
                    at: None,
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("scan")),
            ("glowFrom", Text("own")),
            ("glowShape", Text("lamp")),
            ("glowStrength", Level(60.0)),
            ("weather", Text("code")),
            ("weatherStrength", Level(14.0)),
            ("headFont", Text("Consolas")),
            ("codeFont", Text("Consolas")),
            ("lines", Text("clear")),
            ("depth", Text("none")),
            ("marks", Text("solid")),
            ("corners", Text("square")),
            ("strokes", Text("sharp")),
            ("font", Text("Consolas")),
            ("icons", Text("pixel")),
            ("density", Text("compact")),
            ("motion", Text("quick")),
        ],
        keeps: Some(0.4),
    },
    Recipe {
        id: "nineties",
        label: english!("1995"),
        detail: english!("Gray with a blue title bar, and every pixel is seen"),
        dyes: |is_dark, _| {
            let one: Dye = Rc::new(move |color, _| {
                if lch_of(color).c < 0.03 {
                    "#808080".to_owned()
                } else {
                    nearest(color, if is_dark { &FEW.on_dark } else { &FEW.on_light }).to_owned()
                }
            });
            let title = "#000080 to #0f78c0 at 90";
            if is_dark {
                Dyes {
                    window: to_much(0.355, 0.065, 195.0, 0.95),
                    sheet: to_much(0.19, 0.0, 0.0, 0.95),
                    panel: to_much(0.33, 0.0, 0.0, 0.95),
                    text: only("#ffffff"),
                    quiet: to_much(0.82, 0.0, 0.0, 0.95),
                    accent: Rc::clone(&one),
                    sign: one,
                    folder: Some(only("#ffd23e")),
                    line: Some(to(0.75, 0.0, 0.0)),
                    own: Some(own([("title", title)])),
                    foot: None,
                    at: None,
                }
            } else {
                Dyes {
                    window: to_much(0.815, 0.003, 250.0, 0.95),
                    sheet: to_much(1.0, 0.0, 0.0, 0.95),
                    panel: to_much(0.83, 0.003, 250.0, 0.95),
                    text: only("#000000"),
                    quiet: to_much(0.38, 0.0, 0.0, 0.95),
                    accent: Rc::clone(&one),
                    sign: one,
                    folder: Some(only("#f2b900")),
                    line: Some(to(0.5, 0.0, 0.0)),
                    own: Some(own([("title", title)])),
                    foot: None,
                    at: None,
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
            ("buttons", Text("windows")),
            ("depth", Text("hard")),
            ("lines", Text("clear")),
            ("corners", Text("square")),
            ("marks", Text("solid")),
            ("address", Text("box")),
            ("headFont", Text("Tahoma")),
            ("strokes", Text("sharp")),
            ("font", Text("Tahoma")),
            ("icons", Text("pixel")),
            ("density", Text("compact")),
            ("motion", Text("quick")),
        ],
        keeps: Some(0.25),
    },
    Recipe {
        id: "windows-11",
        label: english!("Windows 11"),
        detail: english!("Quiet grays, fine signs, and the tabs in the title bar"),
        dyes: |is_dark, _| {
            let kept: Dye = Rc::new(|color, _| color.to_owned());
            let sign: Dye = Rc::new(move |color, _| {
                if lch_of(color).c < 0.03 {
                    color.to_owned()
                } else {
                    nearest(color, if is_dark { &FLUENT.on_dark } else { &FLUENT.on_light }).to_owned()
                }
            });
            if is_dark {
                Dyes {
                    window: only("#202020"),
                    sheet: only("#282828"),
                    panel: only("#2c2c2c"),
                    text: only("#ffffff"),
                    quiet: only("#cecece"),
                    accent: kept,
                    sign,
                    folder: Some(only("#fbbf33")),
                    line: Some(only("#3a3a3a")),
                    own: Some(own([("selection", "#404040"), ("toolbar", "#282828")])),
                    foot: None,
                    at: None,
                }
            } else {
                Dyes {
                    window: only("#f3f3f3"),
                    sheet: only("#f9f9f9"),
                    panel: only("#fcfcfc"),
                    text: only("#1a1a1a"),
                    quiet: only("#5f5f5f"),
                    accent: kept,
                    sign,
                    folder: Some(only("#fbbf33")),
                    line: Some(only("#e5e5e5")),
                    own: Some(own([("selection", "#e9e9e9"), ("toolbar", "#f9f9f9")])),
                    foot: None,
                    at: None,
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
            ("desktop", Level(100.0)),
            ("lines", Text("soft")),
            ("depth", Text("soft")),
            ("corners", Text("slight")),
            ("cornerPanels", Text("soft")),
            ("cornerTabs", Text("soft")),
            ("buttons", Text("windows")),
            ("marks", Text("line")),
            ("tabMarks", Text("fill")),
            ("strokes", Text("windows")),
            ("rows", Text("plain")),
            ("address", Text("box")),
            ("font", Text("Segoe UI Variable Text")),
            ("headFont", Text("Segoe UI Variable Display")),
            ("headCover", Text("none")),
            ("tones", Text("kinds")),
            ("icons", Text("glint")),
            ("sheet", Text("joined")),
            ("barFill", Text("panel")),
            ("barShape", Text("strip")),
            ("barAlign", Text("start")),
            ("bar", Text("top")),
            ("tabs", Text("title")),
        ],
        keeps: Some(0.0),
    },
    Recipe {
        id: "paper-screen",
        label: english!("Paper screen"),
        detail: english!("Shades of gray that need no light, as on an e-reader"),
        dyes: |is_dark, _| {
            let step = made(move |lch| Lch {
                l: js::round((if is_dark { 0.62 + lch.l * 0.3 } else { lch.l * 0.62 }) * 10.0) / 10.0,
                c: 0.0,
                ..lch
            });
            if is_dark {
                Dyes {
                    window: to_much(0.25, 0.002, 90.0, 0.97),
                    sheet: to_much(0.27, 0.002, 90.0, 0.97),
                    panel: to_much(0.31, 0.002, 90.0, 0.97),
                    text: to_much(0.9, 0.003, 90.0, 0.98),
                    quiet: to_much(0.76, 0.003, 90.0, 0.98),
                    accent: to_much(0.96, 0.0, 0.0, 1.0),
                    sign: step,
                    line: Some(to_much(0.5, 0.0, 0.0, 1.0)),
                    foot: None,
                    at: None,
                    folder: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_much(0.885, 0.004, 100.0, 0.97),
                    sheet: to_much(0.91, 0.004, 100.0, 0.97),
                    panel: to_much(0.93, 0.004, 100.0, 0.97),
                    text: to_much(0.22, 0.002, 90.0, 0.98),
                    quiet: to_much(0.42, 0.003, 90.0, 0.98),
                    accent: to_much(0.28, 0.0, 0.0, 1.0),
                    sign: step,
                    line: Some(to_much(0.62, 0.0, 0.0, 1.0)),
                    foot: None,
                    at: None,
                    folder: None,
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
            ("lines", Text("clear")),
            ("depth", Text("none")),
            ("headFont", Text("Georgia")),
            ("marks", Text("outline")),
            ("strokes", Text("regular")),
            ("icons", Text("line")),
            ("font", Text("Georgia")),
            ("motion", Text("quick")),
        ],
        keeps: Some(0.3),
    },
    Recipe {
        id: "heat-map",
        label: english!("Heat map"),
        detail: english!("What is dark is cold and violet, and what is light is hot and yellow"),
        dyes: |is_dark, _| {
            let between = |least: f64, most: f64| -> Dye {
                Rc::new(move |color, _| heat(least + lch_of(color).l * (most - least)))
            };
            // Files are told apart by how hot they are, from red round the wheel to pink.
            let sign: Dye = Rc::new(move |color, _| {
                heat((if is_dark { 0.55 } else { 0.35 }) + (((lch_of(color).h + 90.0) % 360.0) / 360.0) * 0.33)
            });
            if is_dark {
                Dyes {
                    window: only(&heat(0.17)),
                    foot: Some(only(&heat(0.32))),
                    sheet: only(&heat(0.22)),
                    panel: only(&heat(0.29)),
                    text: only(&heat(0.95)),
                    quiet: only(&heat(0.8)),
                    accent: between(0.62, 0.78),
                    sign,
                    line: Some(only(&heat(0.45))),
                    own: Some(own([("glow", &format!("{} to {}", heat(0.62), heat(0.42)))])),
                    at: None,
                    folder: None,
                }
            } else {
                Dyes {
                    window: only(&heat(0.94)),
                    foot: Some(only(&heat(0.87))),
                    sheet: only(&heat(0.975)),
                    panel: only(&heat(0.985)),
                    text: only(&heat(0.27)),
                    quiet: only(&heat(0.43)),
                    accent: between(0.45, 0.6),
                    sign,
                    line: Some(only(&heat(0.8))),
                    own: Some(own([("glow", &format!("{} to {}", heat(0.76), heat(0.66)))])),
                    at: None,
                    folder: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("none")),
            ("glowFrom", Text("own")),
            ("glowShape", Text("horizon")),
            ("glowStrength", Level(65.0)),
            ("icons", Text("flat")),
        ],
        keeps: Some(0.4),
    },
    Recipe {
        id: "vapor",
        label: english!("Vapor"),
        detail: english!("Pink, mint and a sun that sets over a grid"),
        dyes: |is_dark, _| {
            let five = if is_dark {
                ["#ff71ce", "#ff9e7a", "#fffb96", "#05ffa1", "#01cdfe", "#b967ff"]
            } else {
                ["#ff3fa8", "#ff7a5c", "#d9a400", "#00b98a", "#00a3d6", "#9a4dff"]
            };
            let sign: Dye = Rc::new(move |color, _| nearest(color, &five).to_owned());
            if is_dark {
                Dyes {
                    window: to_much(0.24, 0.12, 295.0, 0.92),
                    foot: Some(to_much(0.38, 0.16, 345.0, 0.92)),
                    sheet: to_much(0.235, 0.09, 297.0, 0.9),
                    panel: to_much(0.3, 0.11, 300.0, 0.9),
                    text: to_much(0.96, 0.03, 320.0, 0.92),
                    quiet: to_much(0.82, 0.08, 310.0, 0.9),
                    accent: to_much(0.77, 0.2, 345.0, 0.75),
                    sign,
                    folder: Some(only("#01cdfe")),
                    own: Some(own([("glow", "#ff71ce to #01cdfe")])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to_much(0.88, 0.085, 325.0, 0.92),
                    foot: Some(to_much(0.91, 0.075, 205.0, 0.92)),
                    sheet: to_much(0.975, 0.016, 320.0, 0.9),
                    panel: to_much(0.99, 0.008, 320.0, 0.9),
                    text: to_much(0.32, 0.14, 300.0, 0.92),
                    quiet: to_much(0.48, 0.13, 305.0, 0.9),
                    accent: to_much(0.57, 0.24, 345.0, 0.75),
                    sign,
                    folder: Some(only("#ff71ce")),
                    own: Some(own([("glow", "#ff71ce to #01cdfe")])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("scan")),
            ("glowFrom", Text("own")),
            ("glowShape", Text("corners")),
            ("glowStrength", Level(70.0)),
            ("scene", Text("sunset")),
            ("sceneStrength", Level(85.0)),
            ("headFont", Text("Bahnschrift")),
            ("headCase", Text("upper")),
            ("corners", Text("slight")),
            ("icons", Text("glass")),
        ],
        keeps: Some(0.45),
    },
];
