//! The effects that put a theme in another light: another hour, another air, another lamp.

use super::dyes::{made, tinted, to, to_much};
use super::filter::Brought::{Level, Text};
use super::filter::{Dyes, Recipe, own};
use crate::english;
use crate::making::color::Lch;

/// Each of them, in the order in which they are shown.
pub static LIGHT: [Recipe; 6] = [
    Recipe {
        id: "at-dusk",
        label: english!("At dusk"),
        detail: english!("The sun is down, and the sky goes from violet to rose"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.23, 0.075, 288.0),
                    foot: Some(to(0.36, 0.105, 18.0)),
                    sheet: to_much(0.235, 0.045, 300.0, 0.82),
                    panel: to_much(0.285, 0.05, 308.0, 0.82),
                    text: to(0.95, 0.025, 50.0),
                    quiet: to(0.78, 0.045, 340.0),
                    accent: to_much(0.79, 0.14, 45.0, 0.5),
                    sign: tinted(345.0, 0.11, 0.24),
                    folder: Some(tinted(45.0, 0.14, 0.35)),
                    own: Some(own([("glow", "#ff8152 to #b8429c")])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.855, 0.065, 298.0),
                    foot: Some(to(0.9, 0.08, 50.0)),
                    sheet: to(0.968, 0.014, 340.0),
                    panel: to(0.985, 0.01, 340.0),
                    text: to(0.29, 0.075, 312.0),
                    quiet: to(0.46, 0.07, 325.0),
                    accent: to_much(0.55, 0.19, 22.0, 0.5),
                    sign: tinted(350.0, 0.13, 0.22),
                    folder: Some(tinted(35.0, 0.15, 0.3)),
                    own: Some(own([("glow", "#ff9460 to #c65ad0")])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("glowFrom", Text("own")),
            ("glowShape", Text("horizon")),
            ("glowStrength", Level(75.0)),
        ],
        keeps: Some(0.55),
    },
    Recipe {
        id: "golden-hour",
        label: english!("Golden hour"),
        detail: english!("Low, warm sun and long shadows"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.4, 0.095, 72.0),
                    foot: Some(to(0.22, 0.045, 48.0)),
                    at: Some(155.0),
                    sheet: to_much(0.25, 0.038, 66.0, 0.82),
                    panel: to_much(0.3, 0.046, 68.0, 0.82),
                    text: to(0.955, 0.035, 88.0),
                    quiet: to(0.79, 0.055, 80.0),
                    accent: to_much(0.83, 0.15, 78.0, 0.55),
                    sign: tinted(72.0, 0.13, 0.3),
                    folder: Some(tinted(75.0, 0.15, 0.4)),
                    own: Some(own([("glow", "#ffc44d to #ff8a3d")])),
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.935, 0.095, 90.0),
                    foot: Some(to(0.89, 0.085, 62.0)),
                    at: Some(155.0),
                    sheet: to(0.982, 0.024, 90.0),
                    panel: to(0.99, 0.016, 90.0),
                    text: to(0.29, 0.05, 55.0),
                    quiet: to(0.48, 0.06, 62.0),
                    accent: to_much(0.58, 0.15, 58.0, 0.5),
                    sign: tinted(68.0, 0.15, 0.28),
                    folder: Some(tinted(75.0, 0.16, 0.35)),
                    own: Some(own([("glow", "#ffb52e to #ff7a3a")])),
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("glowFrom", Text("own")),
            ("glowShape", Text("corner")),
            ("glowStrength", Level(90.0)),
            ("depth", Text("deep")),
        ],
        keeps: Some(0.6),
    },
    Recipe {
        id: "midnight",
        label: english!("Midnight"),
        detail: english!("Deep blue with stars, and only the moon is up"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.125, 0.05, 268.0),
                    foot: Some(to(0.225, 0.085, 278.0)),
                    sheet: to(0.165, 0.048, 270.0),
                    panel: to(0.215, 0.058, 272.0),
                    text: to(0.93, 0.022, 255.0),
                    quiet: to(0.73, 0.045, 262.0),
                    accent: to_much(0.8, 0.1, 255.0, 0.4),
                    sign: tinted(262.0, 0.11, 0.38),
                    folder: Some(tinted(262.0, 0.1, 0.18)),
                    own: Some(own([
                        ("glow", "#9fb8ff to #4a4fc0"),
                        ("patternColor", "#dfe8ff"),
                        ("weatherColor", "#dfe8ff"),
                    ])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.79, 0.075, 270.0),
                    foot: Some(to(0.88, 0.05, 290.0)),
                    sheet: to(0.935, 0.022, 272.0),
                    panel: to(0.96, 0.015, 272.0),
                    text: to(0.23, 0.09, 272.0),
                    quiet: to(0.4, 0.08, 272.0),
                    accent: to_much(0.42, 0.17, 272.0, 0.5),
                    sign: tinted(268.0, 0.14, 0.35),
                    folder: Some(tinted(268.0, 0.13, 0.35)),
                    own: Some(own([
                        ("glow", "#ffffff to #8f9cf0"),
                        ("patternColor", "#3d4a9c"),
                        ("weatherColor", "#ffffff"),
                    ])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("glowFrom", Text("own")),
            ("glowShape", Text("corner")),
            ("glowStrength", Level(45.0)),
            ("pattern", Text("stars")),
            ("patternStrength", Level(55.0)),
            ("weather", Text("stars")),
            ("weatherStrength", Level(30.0)),
        ],
        keeps: Some(0.5),
    },
    Recipe {
        id: "by-candlelight",
        label: english!("By candlelight"),
        detail: english!("One flame in a dark room"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.13, 0.025, 42.0),
                    foot: Some(to(0.25, 0.065, 52.0)),
                    sheet: to(0.175, 0.03, 50.0),
                    panel: to(0.225, 0.04, 52.0),
                    text: to(0.9, 0.065, 82.0),
                    quiet: to(0.72, 0.075, 70.0),
                    accent: to_much(0.79, 0.15, 65.0, 0.6),
                    sign: tinted(60.0, 0.13, 0.5),
                    folder: Some(tinted(62.0, 0.14, 0.5)),
                    own: Some(own([("glow", "#ff9a3c to #c4481c"), ("weatherColor", "#ffb35c")])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.8, 0.09, 66.0),
                    foot: Some(to(0.87, 0.1, 74.0)),
                    sheet: to(0.925, 0.055, 82.0),
                    panel: to(0.95, 0.045, 84.0),
                    text: to(0.26, 0.055, 45.0),
                    quiet: to(0.41, 0.07, 52.0),
                    accent: to_much(0.45, 0.13, 42.0, 0.55),
                    sign: tinted(52.0, 0.13, 0.42),
                    folder: Some(tinted(60.0, 0.14, 0.45)),
                    own: Some(own([("glow", "#ffa23d to #d9581c"), ("weatherColor", "#d9681c")])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("film", Text("vignette")),
            ("glowFrom", Text("own")),
            ("glowShape", Text("horizon")),
            ("glowStrength", Level(80.0)),
            ("weather", Text("embers")),
            ("weatherStrength", Level(15.0)),
            ("headFont", Text("Palatino Linotype")),
        ],
        keeps: Some(0.45),
    },
    Recipe {
        id: "in-fog",
        label: english!("In fog"),
        detail: english!("Everything is paler the further away it is"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.37, 0.012, 232.0),
                    foot: Some(to(0.295, 0.012, 240.0)),
                    sheet: to(0.31, 0.011, 236.0),
                    panel: to(0.35, 0.012, 236.0),
                    text: to(0.88, 0.008, 230.0),
                    quiet: to(0.74, 0.012, 232.0),
                    accent: made(|lch| Lch {
                        l: lch.l * 0.4 + 0.48,
                        c: lch.c * 0.45,
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.4 + 0.43,
                        c: (lch.c * 0.28).min(0.024),
                        ..lch
                    }),
                    own: Some(own([("glow", "#dfe6ea to #aab6bd")])),
                    at: None,
                    folder: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.875, 0.009, 228.0),
                    foot: Some(to(0.95, 0.005, 228.0)),
                    sheet: to(0.935, 0.006, 228.0),
                    panel: to(0.955, 0.005, 228.0),
                    text: to(0.4, 0.015, 240.0),
                    quiet: to(0.51, 0.013, 240.0),
                    accent: made(|lch| Lch {
                        l: lch.l * 0.4 + 0.32,
                        c: lch.c * 0.45,
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.4 + 0.4,
                        c: (lch.c * 0.28).min(0.024),
                        ..lch
                    }),
                    own: Some(own([("glow", "#ffffff")])),
                    at: None,
                    folder: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("scene", Text("forest")),
            ("sceneStrength", Level(70.0)),
            ("glowFrom", Text("own")),
            ("glowShape", Text("whole")),
            ("glowStrength", Level(25.0)),
            ("lines", Text("none")),
            ("depth", Text("soft")),
        ],
        keeps: Some(0.4),
    },
    Recipe {
        id: "under-water",
        label: english!("Under water"),
        detail: english!("Light from above and bubbles, and red is the first color to go"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to(0.35, 0.078, 210.0),
                    foot: Some(to(0.145, 0.052, 248.0)),
                    sheet: to(0.215, 0.05, 225.0),
                    panel: to(0.27, 0.056, 222.0),
                    text: to(0.955, 0.025, 195.0),
                    quiet: to(0.78, 0.05, 205.0),
                    accent: to_much(0.83, 0.12, 190.0, 0.45),
                    sign: tinted(200.0, 0.11, 0.42),
                    folder: Some(tinted(195.0, 0.11, 0.4)),
                    own: Some(own([("glow", "#8ff5e8 to #1c7fb8"), ("weatherColor", "#a8f0ee")])),
                    at: None,
                    line: None,
                }
            } else {
                Dyes {
                    window: to(0.92, 0.055, 192.0),
                    foot: Some(to(0.8, 0.09, 222.0)),
                    sheet: to(0.972, 0.018, 200.0),
                    panel: to(0.985, 0.012, 200.0),
                    text: to(0.28, 0.062, 232.0),
                    quiet: to(0.44, 0.065, 225.0),
                    accent: to_much(0.48, 0.11, 218.0, 0.5),
                    sign: tinted(208.0, 0.12, 0.4),
                    folder: Some(tinted(205.0, 0.12, 0.4)),
                    own: Some(own([("glow", "#eafffb to #2fa3d6"), ("weatherColor", "#2f9cc4")])),
                    at: None,
                    line: None,
                }
            }
        },
        way: None,
        brings: &[
            ("glowFrom", Text("own")),
            ("glowShape", Text("lamp")),
            ("glowStrength", Level(75.0)),
            ("weather", Text("bubbles")),
            ("weatherStrength", Level(45.0)),
            ("scene", Text("reef")),
            ("sceneStrength", Level(75.0)),
            ("corners", Text("round")),
            ("motion", Text("slow")),
        ],
        keeps: Some(0.5),
    },
];
