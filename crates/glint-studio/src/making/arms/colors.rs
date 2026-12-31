//! The colors of a window from those of a coat of arms. Its colour is the ground, very light by day and very dark by
//! night, and the metal is what shines on it.

use super::blazon::Arms;
use super::tinctures::{Colour, Metal, is_metal};
use crate::making::color::{Fill, Lch, changed, color_of, lch_of, mixed, readable, text_of};
use crate::making::theme::{Palette, SIGNS};

/// Where each sign's color is on the wheel.
const HUES: [(&str, f64); 8] = [
    ("red", 25.0),
    ("orange", 52.0),
    ("yellow", 88.0),
    ("green", 150.0),
    ("teal", 190.0),
    ("blue", 258.0),
    ("purple", 300.0),
    ("pink", 350.0),
];

/// How well words have to be read, and signs.
const WORDS: f64 = 4.6;
const SHAPES: f64 = 3.1;

/// What a house has its things in, which heralds call its livery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Livery {
    /// The colour of the house.
    pub colour: String,
    /// Its metal.
    pub metal: String,
    /// The colour of its folders where they aren't of gold: the second one of the house, or else the first.
    pub folder: String,
    /// Whether its metal is gold.
    pub is_gold: bool,
    /// Whether its colour is black.
    pub is_black: bool,
    /// Whether the field of its shield is of gold.
    pub is_on_gold: bool,
}

/// The livery of a house.
#[must_use]
pub fn livery_of(arms: &Arms) -> Livery {
    let (main, other) = arms.colours;
    let other = other.unwrap_or(main);
    let is_gold = arms.metal == Metal::Or;
    Livery {
        colour: arms.shades.of(main).to_owned(),
        metal: arms.shades.of(arms.metal).to_owned(),
        // Black folders would only be gray.
        folder: arms
            .shades
            .of(if other == Colour::Sable { main } else { other })
            .to_owned(),
        is_gold,
        is_black: main == Colour::Sable,
        is_on_gold: is_gold && is_metal(arms.field.tincture),
    }
}

/// `color` no lighter than `most`, and with so `much` of its strength.
#[must_use]
pub fn deep(color: &str, most: f64, much: f64) -> String {
    changed(color, |Lch { l, c, h }| Lch {
        l: l.min(most),
        c: c * much,
        h,
    })
}

/// A ground that gets a little darker from its top to its foot.
fn falling(color: &str, by: f64) -> String {
    let darker = changed(color, |Lch { l, c, h }| Lch {
        l: l * by,
        c: c * 0.95,
        h,
    });
    text_of(&Fill {
        from: color.to_owned(),
        to: Some(darker),
        at: Some(180.0),
    })
}

/// The signs beside words, each a little in the color of the house.
fn signs_of(house: &str, grounds: &[String], is_dark: bool) -> Palette {
    let signs = SIGNS.iter().map(|name| {
        let l = (if is_dark { 0.78 } else { 0.56 }) + (if *name == "yellow" { 0.05 } else { 0.0 });
        let hue = HUES.iter().find(|(sign, _)| sign == name);
        let h = hue.map_or(f64::NAN, |(_, place)| *place);
        let sign = mixed(&color_of(Lch { l, c: 0.135, h }), house, 0.1);
        (*name, readable(&sign, grounds, SHAPES))
    });
    signs.collect()
}

/// The colors by day. The window is pale, or `is_deep`: in the full color of the house, round files on light paper.
#[must_use]
pub fn day_of(livery: &Livery, is_deep: bool) -> Palette {
    let Livery {
        colour,
        metal,
        folder,
        is_gold,
        is_black,
        is_on_gold,
    } = livery;
    let Lch { h, c, .. } = lch_of(colour);
    let (paper_h, paper_c) = if *is_on_gold {
        (lch_of(metal).h, 0.045)
    } else {
        (h, if *is_black { 0.006 } else { 0.024 })
    };
    let pale = color_of(Lch {
        l: 0.935,
        c: paper_c,
        h: paper_h,
    });
    let sheet = color_of(Lch {
        l: 0.985,
        c: paper_c * 0.35,
        h: paper_h,
    });
    let panel = color_of(Lch {
        l: 0.992,
        c: paper_c * 0.2,
        h: paper_h,
    });
    let grounds = if is_deep {
        vec![sheet.clone(), panel.clone()]
    } else {
        vec![sheet.clone(), panel.clone(), pale.clone()]
    };
    let text = color_of(Lch {
        l: 0.25,
        c: c.min(0.05),
        h,
    });
    let silver = changed(folder, |Lch { l, c, h }| Lch {
        l: if *is_black { 0.55 } else { l.max(0.58) },
        c: c * 0.9,
        h,
    });
    let window = if is_deep {
        falling(&deep(colour, 0.36, 0.9), 0.84)
    } else {
        text_of(&Fill {
            from: pale,
            to: Some(sheet.clone()),
            at: Some(180.0),
        })
    };
    let quiet = readable(&mixed(&text, &sheet, 0.36), &grounds, WORDS);
    let golden = changed(metal, |Lch { c, .. }| Lch { l: 0.775, c, h: 78.0 });
    let colors: Palette = [
        ("window", window),
        ("sheet", sheet),
        ("panel", panel),
        ("text", text),
        ("quiet", quiet),
        ("accent", readable(colour, &grounds, WORDS)),
        ("folder", if *is_gold { golden } else { silver }),
        ("glow", if *is_gold { metal.clone() } else { colour.clone() }),
    ]
    .into_iter()
    .collect();
    colors.merged(&signs_of(colour, &grounds, false))
}

/// The colors by night.
#[must_use]
pub fn night_of(livery: &Livery, is_deep: bool) -> Palette {
    let Livery {
        colour,
        metal,
        folder,
        is_gold,
        is_black,
        ..
    } = livery;
    let Lch { h, c, .. } = lch_of(colour);
    let strong = if *is_black { 0.012 } else { c.min(0.15) * 0.36 };
    let night = if is_deep {
        deep(colour, 0.3, 0.75)
    } else {
        color_of(Lch {
            l: 0.215,
            c: strong * 1.15,
            h,
        })
    };
    let sheet = color_of(Lch {
        l: if is_deep { 0.185 } else { 0.2 },
        c: strong * 0.8,
        h,
    });
    let panel = color_of(Lch {
        l: 0.255,
        c: strong * 0.95,
        h,
    });
    let grounds = [sheet.clone(), panel.clone(), night.clone()];
    let text = color_of(Lch {
        l: 0.95,
        c: 0.014,
        h: if *is_gold { 90.0 } else { h },
    });
    let bright = if *is_gold || *is_black {
        metal.clone()
    } else {
        changed(colour, |Lch { c, h, .. }| Lch {
            l: 0.64,
            c: c.max(0.16),
            h,
        })
    };
    let silver = changed(folder, |Lch { c, h, .. }| Lch {
        l: 0.6,
        c: c.min(0.15),
        h,
    });
    let quiet = readable(&mixed(&text, &sheet, 0.36), &grounds, WORDS);
    let golden = changed(metal, |Lch { c, .. }| Lch { l: 0.76, c, h: 80.0 });
    let lit = changed(colour, |Lch { l, c, h }| Lch { l: l.max(0.5), c, h });
    let colors: Palette = [
        ("window", falling(&night, 0.81)),
        ("sheet", sheet),
        ("panel", panel),
        ("text", text),
        ("quiet", quiet),
        ("accent", readable(&bright, &grounds, WORDS)),
        ("folder", if *is_gold { golden } else { silver }),
        ("glow", if *is_black { metal.clone() } else { lit }),
    ]
    .into_iter()
    .collect();
    colors.merged(&signs_of(&bright, &grounds, true))
}
