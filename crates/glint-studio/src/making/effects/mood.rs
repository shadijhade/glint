//! The effects that change the mood of a theme and leave it the colors that it has, more or less of them, or turned.

use super::dyes::{made, tinted, to, to_light, to_much};
use super::filter::Brought::{Level, Text};
use super::filter::{Dye, Dyes, Recipe, color_in};
use crate::english;
use crate::making::color::{Lch, STRONGEST, changed, lch_of, middle, strongest};
use std::rc::Rc;

/// From this strength on a color is no gray.
const COLORED: f64 = 0.03;

fn turned_round() -> Dye {
    made(|lch| Lch {
        h: lch.h + 180.0,
        ..lch
    })
}

fn gray() -> Dye {
    made(|lch| Lch { c: lch.c * 0.03, ..lch })
}

/// Each of them, in the order in which they are shown.
pub static MOOD: [Recipe; 8] = [
    Recipe {
        id: "warmer",
        label: english!("Warmer"),
        detail: english!("More yellow and red in all colors"),
        dyes: |is_dark, _| Dyes {
            window: tinted(60.0, 0.075, 0.5),
            sheet: tinted(68.0, 0.038, 0.5),
            panel: tinted(68.0, if is_dark { 0.048 } else { 0.03 }, 0.5),
            text: tinted(75.0, 0.04, 0.5),
            quiet: tinted(68.0, 0.065, 0.5),
            accent: tinted(45.0, 0.18, 0.4),
            sign: tinted(60.0, 0.16, 0.3),
            folder: Some(tinted(65.0, 0.16, 0.35)),
            foot: None,
            at: None,
            line: None,
            own: None,
        },
        way: None,
        brings: &[],
        keeps: Some(0.75),
    },
    Recipe {
        id: "cooler",
        label: english!("Cooler"),
        detail: english!("More blue in all colors"),
        dyes: |is_dark, _| Dyes {
            window: tinted(248.0, 0.075, 0.5),
            sheet: tinted(248.0, if is_dark { 0.045 } else { 0.024 }, 0.5),
            panel: tinted(248.0, if is_dark { 0.055 } else { 0.016 }, 0.5),
            text: tinted(250.0, 0.03, 0.5),
            quiet: tinted(248.0, 0.065, 0.5),
            accent: tinted(248.0, 0.16, 0.45),
            sign: tinted(245.0, 0.14, 0.32),
            folder: Some(tinted(240.0, 0.13, 0.45)),
            foot: None,
            at: None,
            line: None,
            own: None,
        },
        way: None,
        brings: &[],
        keeps: Some(0.75),
    },
    Recipe {
        id: "calmer",
        label: english!("Calmer"),
        detail: english!("Softer colors, and nothing that moves or shines"),
        dyes: |is_dark, _| {
            let near = made(move |lch| Lch {
                l: lch.l * 0.75 + if is_dark { 0.06 } else { 0.24 },
                c: lch.c * 0.5,
                ..lch
            });
            Dyes {
                window: Rc::clone(&near),
                sheet: Rc::clone(&near),
                panel: near,
                text: made(move |lch| Lch {
                    l: if is_dark { lch.l.min(0.9) } else { lch.l.max(0.33) },
                    c: lch.c * 0.6,
                    ..lch
                }),
                quiet: made(|lch| Lch { c: lch.c * 0.6, ..lch }),
                accent: made(move |lch| Lch {
                    l: lch.l * 0.7 + if is_dark { 0.23 } else { 0.16 },
                    c: lch.c * 0.5,
                    ..lch
                }),
                sign: made(move |lch| Lch {
                    l: lch.l * 0.6 + if is_dark { 0.3 } else { 0.24 },
                    c: lch.c * 0.45,
                    ..lch
                }),
                foot: None,
                at: None,
                folder: None,
                line: None,
                own: None,
            }
        },
        way: None,
        brings: &[
            ("weather", Text("none")),
            ("film", Text("none")),
            ("glowStrength", Level(15.0)),
            ("depth", Text("soft")),
            ("lines", Text("soft")),
            ("marks", Text("fill")),
            ("motion", Text("slow")),
        ],
        keeps: Some(0.5),
    },
    Recipe {
        id: "bolder",
        label: english!("Bolder"),
        detail: english!("Full colors, thick lines and heavy letters"),
        dyes: |is_dark, _| {
            let full = |light: f64| {
                made(move |lch| {
                    let now = if is_dark { lch.l.max(light) } else { lch.l.min(light) };
                    let c = if lch.c < COLORED {
                        lch.c
                    } else {
                        lch.c.max(strongest(now, lch.h, STRONGEST) * 0.95)
                    };
                    Lch { l: now, c, ..lch }
                })
            };
            Dyes {
                window: made(move |lch| Lch {
                    l: if is_dark { lch.l * 0.82 } else { lch.l },
                    c: (lch.c * 1.6).min(0.11),
                    ..lch
                }),
                sheet: made(move |lch| Lch {
                    l: if is_dark { lch.l * 0.85 } else { lch.l + 0.012 },
                    c: lch.c * 1.4,
                    ..lch
                }),
                panel: made(|lch| Lch { c: lch.c * 1.5, ..lch }),
                text: made(move |lch| Lch {
                    l: if is_dark { lch.l * 0.5 + 0.5 } else { lch.l * 0.5 },
                    ..lch
                }),
                quiet: made(move |lch| Lch {
                    l: if is_dark { lch.l + 0.06 } else { lch.l - 0.06 },
                    ..lch
                }),
                accent: full(if is_dark { 0.7 } else { 0.56 }),
                sign: full(if is_dark { 0.72 } else { 0.6 }),
                foot: None,
                at: None,
                folder: None,
                line: None,
                own: None,
            }
        },
        way: None,
        brings: &[
            ("glowStrength", Level(90.0)),
            ("lines", Text("bold")),
            ("headWeight", Text("heavy")),
            ("marks", Text("solid")),
            ("strokes", Text("thick")),
            ("textWeight", Text("semibold")),
            ("depth", Text("hard")),
        ],
        keeps: None,
    },
    Recipe {
        id: "pastel",
        label: english!("Pastel"),
        detail: english!("Light and milky, as sugared almonds are"),
        dyes: |is_dark, seen| {
            let colored = ["window", "accent"]
                .into_iter()
                .map(|key| lch_of(&middle(color_in(seen, key))))
                .find(|lch| lch.c > 0.02);
            let h = colored.map_or(330.0, |lch| lch.h);
            // Yellow goes on to rose, and not to olive.
            let next = if h > 20.0 && h < 140.0 { h - 50.0 } else { h + 50.0 };
            if is_dark {
                Dyes {
                    window: to_light(0.31, 0.045, h, 0.75, 0.9),
                    foot: Some(to_light(0.36, 0.05, next, 0.75, 0.9)),
                    at: Some(150.0),
                    sheet: to_light(0.3, 0.03, h, 0.75, 0.9),
                    panel: to_light(0.345, 0.035, h, 0.75, 0.9),
                    text: to_much(0.95, 0.018, h, 0.8),
                    quiet: to_much(0.8, 0.035, h, 0.8),
                    accent: made(|lch| Lch {
                        l: lch.l * 0.3 + 0.6,
                        c: lch.c.min(0.095),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l * 0.25 + 0.63,
                        c: lch.c.min(0.09),
                        ..lch
                    }),
                    folder: None,
                    line: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_light(0.925, 0.045, h, 0.75, 0.9),
                    foot: Some(to_light(0.945, 0.045, next, 0.75, 0.9)),
                    at: Some(150.0),
                    sheet: to_light(0.982, 0.01, h, 0.75, 0.9),
                    panel: to_light(0.99, 0.006, h, 0.75, 0.9),
                    text: to_much(0.36, 0.045, h, 0.8),
                    quiet: to_much(0.52, 0.045, h, 0.8),
                    accent: made(|lch| Lch {
                        l: 0.57,
                        c: lch.c.min(0.13),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: 0.68,
                        c: lch.c.min(0.115),
                        ..lch
                    }),
                    folder: Some(made(|lch| Lch {
                        l: 0.8,
                        c: lch.c.min(0.1),
                        ..lch
                    })),
                    line: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("depth", Text("soft")),
            ("lines", Text("none")),
            ("marks", Text("fill")),
            ("corners", Text("round")),
            ("icons", Text("glass")),
        ],
        keeps: Some(0.6),
    },
    Recipe {
        id: "colors-turned",
        label: english!("Shifted hues"),
        detail: english!("Each color goes round the wheel, up to the one opposite"),
        way: Some(|color, _, far| {
            changed(color, |lch| Lch {
                h: lch.h + 180.0 * far,
                ..lch
            })
        }),
        dyes: |_, _| Dyes {
            window: turned_round(),
            sheet: turned_round(),
            panel: turned_round(),
            text: turned_round(),
            quiet: turned_round(),
            line: Some(turned_round()),
            accent: turned_round(),
            sign: turned_round(),
            foot: None,
            at: None,
            folder: None,
            own: None,
        },
        brings: &[],
        keeps: Some(0.6),
    },
    Recipe {
        id: "only-the-accent",
        label: english!("Only the accent"),
        detail: english!("All is gray but what is selected or on"),
        dyes: |_, _| Dyes {
            window: gray(),
            sheet: gray(),
            panel: gray(),
            text: gray(),
            quiet: gray(),
            line: Some(gray()),
            accent: made(|lch| Lch {
                c: if lch.c < COLORED {
                    lch.c
                } else {
                    strongest(lch.l, lch.h, STRONGEST).min(lch.c * 1.2)
                },
                ..lch
            }),
            sign: gray(),
            foot: None,
            at: None,
            folder: None,
            own: None,
        },
        way: None,
        brings: &[("glowFrom", Text("accent"))],
        keeps: Some(0.4),
    },
    Recipe {
        id: "easier-to-read",
        label: english!("Easier to read"),
        detail: english!("Strong letters on calm grounds, with more room between the lines"),
        dyes: |is_dark, _| {
            if is_dark {
                Dyes {
                    window: to_light(0.15, 0.008, 260.0, 0.75, 1.0),
                    sheet: to_light(0.185, 0.006, 260.0, 0.8, 1.0),
                    panel: to_light(0.235, 0.008, 260.0, 0.8, 1.0),
                    text: to(1.0, 0.0, 0.0),
                    quiet: to_light(0.88, 0.01, 260.0, 0.8, 1.0),
                    accent: made(|lch| Lch {
                        l: lch.l.max(0.8),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l.max(0.76),
                        ..lch
                    }),
                    line: Some(to(0.55, 0.005, 260.0)),
                    foot: None,
                    at: None,
                    folder: None,
                    own: None,
                }
            } else {
                Dyes {
                    window: to_light(0.955, 0.006, 260.0, 0.75, 1.0),
                    sheet: to_light(1.0, 0.0, 0.0, 0.9, 1.0),
                    panel: to_light(1.0, 0.0, 0.0, 0.9, 1.0),
                    text: to_light(0.13, 0.01, 260.0, 0.9, 1.0),
                    quiet: to_light(0.36, 0.012, 260.0, 0.8, 1.0),
                    accent: made(|lch| Lch {
                        l: lch.l.min(0.46),
                        ..lch
                    }),
                    sign: made(|lch| Lch {
                        l: lch.l.min(0.55),
                        ..lch
                    }),
                    line: Some(to(0.6, 0.005, 260.0)),
                    foot: None,
                    at: None,
                    folder: None,
                    own: None,
                }
            }
        },
        way: None,
        brings: &[
            ("weather", Text("none")),
            ("film", Text("none")),
            ("glowStrength", Level(0.0)),
            ("seeThrough", Level(0.0)),
            ("textWeight", Text("semibold")),
            ("lines", Text("clear")),
            ("density", Text("roomy")),
        ],
        keeps: Some(0.2),
    },
];
