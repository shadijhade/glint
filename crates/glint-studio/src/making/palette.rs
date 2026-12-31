//! Five colors become the colors of one side of a theme. Each of the five has something that it is for, and a few
//! wishes say how colorful the grounds are and how far they stand from each other. Whatever comes out, all of it can
//! be read.

use super::color::{
    Fill, Lch, STRONGEST, color_of, colors_of, distance, is_dark as is_dark_color, lch_of, mixed, readable, strongest,
    text_of, turned, way_round,
};
use super::harmony::{Five, brightest, strength_of, with_strength};
use super::theme::{Palette, SIGNS, Seen};
use crate::english;
use std::f64::consts::PI;

/// What one of the five handles is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Use {
    /// The grounds are made of it.
    Ground,
    /// What stands out.
    Accent,
    /// The folders.
    Folders,
    /// The second color of gradients, glow, patterns and signs.
    Second,
    /// The third one.
    Third,
}

impl Use {
    /// As a script names it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Ground => "ground",
            Self::Accent => "accent",
            Self::Folders => "folders",
            Self::Second => "second",
            Self::Third => "third",
        }
    }

    /// The use that has this name.
    #[must_use]
    pub fn of(name: &str) -> Option<Self> {
        ROLES.iter().map(|role| role.id).find(|id| id.name() == name)
    }
}

/// One of the five handles: what it is for, and what that is called in English.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Role {
    /// What it is for.
    pub id: Use,
    /// What that is called, in English.
    pub label: &'static str,
}

/// What the five handles are for, in their order. The last two go into gradients, glow, patterns and signs.
pub static ROLES: [Role; 5] = [
    Role {
        id: Use::Ground,
        label: english!("Background"),
    },
    Role {
        id: Use::Accent,
        label: english!("Accent"),
    },
    Role {
        id: Use::Folders,
        label: english!("Folders"),
    },
    Role {
        id: Use::Second,
        label: english!("Second color"),
    },
    Role {
        id: Use::Third,
        label: english!("Third color"),
    },
];

/// What a palette should be like. All but the side goes from 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wish {
    /// Whether it is the dark side's.
    pub is_dark: bool,
    /// How much color the grounds have: 0 is gray, and at 100 they are bold and the sidebar has a color of its own.
    pub tint: f64,
    /// How far the parts of the window stand from each other in light.
    pub depth: f64,
    /// How much of a second color the grounds have: 0 is none.
    pub blend: f64,
}

impl Wish {
    /// This wish with what `other` names in place of its own.
    #[must_use]
    pub fn with(self, other: Wished) -> Self {
        Self {
            is_dark: other.is_dark.unwrap_or(self.is_dark),
            tint: other.tint.unwrap_or(self.tint),
            depth: other.depth.unwrap_or(self.depth),
            blend: other.blend.unwrap_or(self.blend),
        }
    }
}

/// What a wish says of a palette, whichever side it is for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Amounts {
    /// How much color the grounds have.
    pub tint: f64,
    /// How far the parts of the window stand from each other in light.
    pub depth: f64,
    /// How much of a second color the grounds have.
    pub blend: f64,
}

impl Amounts {
    /// The wish that says this for one side.
    #[must_use]
    pub const fn on(self, is_dark: bool) -> Wish {
        Wish {
            is_dark,
            tint: self.tint,
            depth: self.depth,
            blend: self.blend,
        }
    }
}

/// The wish to begin with, on both sides.
pub const USUAL: Amounts = Amounts {
    tint: 40.0,
    depth: 50.0,
    blend: 0.0,
};

/// A wish that names only some of what a palette should be like.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wished {
    /// The side, where it is only for one.
    pub is_dark: Option<bool>,
    /// How much color the grounds have.
    pub tint: Option<f64>,
    /// How far the parts of the window stand from each other in light.
    pub depth: Option<f64>,
    /// How much of a second color the grounds have.
    pub blend: Option<f64>,
}

/// A character that a whole palette can have. What its wish doesn't name stays as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kind {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in English.
    pub label: &'static str,
    /// What it wishes for.
    pub wish: Wished,
}

const fn kind(id: &'static str, label: &'static str, is_dark: Option<bool>, amounts: [f64; 3]) -> Kind {
    let [tint, depth, blend] = amounts;
    let wish = Wished {
        is_dark,
        tint: Some(tint),
        depth: Some(depth),
        blend: Some(blend),
    };
    Kind { id, label, wish }
}

/// The characters to choose from, from the calmest to the boldest. Some are only for the dark or only for the light.
pub static KINDS: [Kind; 8] = [
    kind("gray", english!("Soft gray"), None, [8.0, 25.0, 0.0]),
    kind("ink", english!("Ink"), None, [0.0, 100.0, 0.0]),
    kind("paper", english!("Paper"), Some(false), [56.0, 12.0, 0.0]),
    kind("night", english!("Night"), Some(true), [48.0, 80.0, 0.0]),
    kind("pastel", english!("Pastel"), Some(false), [66.0, 55.0, 40.0]),
    kind("dusk", english!("Dusk"), Some(true), [62.0, 45.0, 100.0]),
    kind("deep", english!("Deep color"), None, [70.0, 20.0, 0.0]),
    kind("bold", english!("Bold"), None, [100.0, 60.0, 0.0]),
];

/// How strong the colors of these are at most.
struct Strong {
    window: f64,
    second: f64,
    sidebar: f64,
    selection: f64,
    head: f64,
    glow: f64,
}

/// How light these are, made of a color of a middle light.
struct Light {
    glow: f64,
    pattern: f64,
    weather: f64,
}

/// What is otherwise on the two sides.
struct Side {
    strong: Strong,
    light: Light,
    /// How light a ground is at least and at most, so that there are texts for it.
    grounds: (f64, f64),
    /// How well the accent can be read on the grounds.
    accent: f64,
}

const DARK: Side = Side {
    strong: Strong {
        window: 0.14,
        second: 0.075,
        sidebar: 0.07,
        selection: 0.11,
        head: 0.18,
        glow: 0.17,
    },
    light: Light {
        glow: 0.62,
        pattern: 0.8,
        weather: 0.86,
    },
    grounds: (0.05, 0.37),
    accent: 4.5,
};

const LIGHT: Side = Side {
    strong: Strong {
        window: 0.125,
        second: 0.05,
        sidebar: 0.06,
        selection: 0.08,
        head: 0.15,
        glow: 0.13,
    },
    light: Light {
        glow: 0.86,
        pattern: 0.5,
        weather: 0.7,
    },
    grounds: (0.78, 1.0),
    accent: 3.8,
};

const fn side_for(is_dark: bool) -> &'static Side {
    if is_dark { &DARK } else { &LIGHT }
}

/// A part made of a color of this light is as light as it usually is.
const MIDDLE: f64 = 0.6;

/// How much lighter what is made of white is than what is made of black.
const SWAY: f64 = 0.2;

/// `value` from 0 to 1. What is no number stays none.
fn clamp(value: f64) -> f64 {
    value.clamp(0.0, 1.0)
}

/// The smaller of two, and no number where one of them is none.
fn smaller(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.min(other)
    }
}

/// The larger of two, and no number where one of them is none.
fn larger(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.max(other)
    }
}

/// The number that is so far, from 0 to 1, on the way from one to another.
fn between(from: f64, to: f64, far: f64) -> f64 {
    from + (to - from) * far
}

/// 0 up to `from` and 1 after `to`, with a soft way between them.
fn rise(value: f64, from: f64, to: f64) -> f64 {
    let part = clamp((value - from) / (to - from));
    part * part * (3.0 - 2.0 * part)
}

/// How near two places on the wheel are: 1 where they are the same, and 0 where they are `wide` or more apart.
fn near(h: f64, at: f64, wide: f64) -> f64 {
    rise(wide - way_round(at, h).abs(), 0.0, wide)
}

/// Where a yellow becomes olive as it gets darker, and how far round it that is so.
const OLIVE: f64 = 109.0;
const AROUND: f64 = 45.0;

/// How much a yellow of the light `l` is a dark one: from 0 for a pale one to 1.
fn shade(l: f64) -> f64 {
    clamp((0.97 - l) / 0.2)
}

/// The place on the wheel for a color of the light `l`. A dark yellow is moved away from olive, to bronze or to moss.
fn shaded(h: f64, l: f64) -> f64 {
    let way = way_round(OLIVE, h);
    if way.abs() >= AROUND {
        return h;
    }
    turned(h + 28.0 * (way / 8.0).tanh() * (1.0 - way.abs() / AROUND) * shade(l))
}

/// A color so light and so strong, but weaker than the strongest that a screen has there, and much so for a mustard.
fn paint(l: f64, c: f64, h: f64) -> String {
    let place = shaded(h, l);
    let calm = 1.0 - 0.5 * near(place, 102.0, 28.0) * shade(l);
    color_of(Lch {
        l,
        c: smaller(c, strongest(l, place, STRONGEST) * 0.92) * calm,
        h: place,
    })
}

/// How light a ground of this color is: white has no color at all, and so it gets darker for one.
#[must_use]
pub fn room_for(color: Lch) -> f64 {
    let Lch { l, c, h } = color;
    let mut room = l;
    while room > 0.9 && strongest(room, h, 1.1 * c) < 1.09 * c {
        room -= 0.004;
    }
    room
}

fn ground_in(l: f64, c: f64, h: f64) -> String {
    paint(room_for(Lch { l, c, h }), c, h)
}

/// `color`, only as much lighter or darker as it has to be to be read on all of `on`.
fn legible(color: Lch, on: &[String], least: f64) -> String {
    let found = readable(&color_of(color), on, least);
    let l = lch_of(&found).l;
    let darker = clamp((color.l - l) / 0.08);
    if darker == 0.0 {
        return found;
    }
    let h = color.h + way_round(color.h, shaded(color.h, l)) * darker;
    let c = color.c * between(1.0, 1.15, darker);
    readable(&color_of(Lch { l, c, h }), on, least)
}

/// How much of a color is seen in what is made of it: nothing of a gray, and soon much.
fn vivid(color: Lch) -> f64 {
    strength_of(color).powf(0.4)
}

/// How strong a color has to be to look as strong as others do: more for a pale yellow, and less for green and aqua.
fn even(h: f64, is_dark: bool) -> f64 {
    if is_dark {
        return 1.0 - 0.2 * near(h, 150.0, 60.0);
    }
    1.0 + 0.3 * near(h, 98.0, 40.0) - 0.3 * near(h, 175.0, 65.0) - 0.12 * near(h, 200.0, 35.0)
}

/// How strong a large part is on a ground of another color. One from across the wheel is calmer, but for a yellow.
fn beside(ground: Lch, color: Lch) -> f64 {
    let across = rise(way_round(ground.h, color.h).abs(), 40.0, 170.0);
    1.0 - 0.4 * across * vivid(ground) * (1.0 - near(color.h, 92.0, 45.0))
}

/// What is so far on the way from a ground to a block of another color. It is soon a pale one of the block's color, as
/// the gray that is between two opposite colors looks dirty.
fn towards(ground: &str, block: &str, far: f64) -> String {
    let (from, to) = (lch_of(ground), lch_of(block));
    let alike = larger(0.0, (way_round(from.h, to.h) * PI / 180.0).cos());
    let c = to.c * far + from.c * alike * (1.0 - far);
    let pale = color_of(Lch {
        l: between(from.l, to.l, far),
        c,
        h: to.h,
    });
    mixed(ground, &pale, rise(far, 0.0, 0.5))
}

/// The two ends of a part. Where they are the same, it is of one color.
type Ends = [String; 2];

/// What all the rest stands on.
struct Grounds {
    window: Ends,
    sidebar: Ends,
    sheet: String,
    panel: String,
    card: String,
    line: String,
}

/// How light a part is that is made of a color: about as light as usual, and lighter or darker as the color is.
fn lit(usual: f64, color: Lch) -> f64 {
    usual + (color.l - MIDDLE) * SWAY
}

/// How light the grounds are.
struct Lights {
    window: f64,
    sidebar: f64,
    sheet: f64,
    panel: f64,
}

/// How light the grounds are. Where they are bold, the window has the light that its color is the best in.
fn lights_of(ground: Lch, third: Lch, wish: Wish) -> Lights {
    let (bold, deep) = (rise(wish.tint, 50.0, 100.0), wish.depth / 100.0);
    let (least, most) = side_for(wish.is_dark).grounds;
    let at = |calm: f64, loud: f64, color: Lch| between(lit(calm, ground), lit(loud, color), bold).clamp(least, most);
    if wish.is_dark {
        return Lights {
            window: at(0.23 - 0.12 * deep, 0.315 + 0.02 * deep, ground),
            sidebar: at(0.23 - 0.12 * deep, 0.315 - 0.06 * deep, third),
            sheet: at(0.23 + 0.01 * deep, 0.315 - 0.14 * deep, ground),
            panel: at(0.245 + 0.09 * deep, 0.33 - 0.05 * deep, ground),
        };
    }
    let best = 0.895 + 0.18 * (brightest(ground.h) - 0.7);
    Lights {
        window: at(0.975 - 0.08 * deep, best - 0.08 * deep, ground),
        sidebar: at(0.975 - 0.08 * deep, 0.895 + 0.02 * deep, third),
        sheet: at(0.975 + 0.025 * deep, between(best, 0.985, deep.sqrt()), ground),
        panel: at(0.985 + 0.025 * deep, between(best + 0.01, 1.0, deep.sqrt()), ground),
    }
}

/// How strong the window and the sheets are.
struct Strengths {
    window: f64,
    sheet: f64,
}

/// How strong the window and the sheets are. A sheet is the calmer one, unless nothing stands out from the other.
fn strengths_of(ground: Lch, wish: Wish) -> Strengths {
    let (part, deep) = (wish.tint / 100.0, wish.depth / 100.0);
    let all = vivid(ground) * even(ground.h, wish.is_dark);
    let window = if wish.is_dark {
        DARK.strong.window * part.powf(1.5) * all
    } else {
        LIGHT.strong.window * part.powf(1.6) * between(0.75, 1.25, deep) * all
    };
    let calm = if wish.is_dark {
        window * between(0.45, 0.3, rise(wish.tint, 50.0, 100.0))
    } else {
        smaller(window * 0.25, 0.022 * all)
    };
    Strengths {
        window,
        sheet: between(calm, window, (1.0 - deep).powf(3.0)),
    }
}

/// The grounds that these colors make.
fn grounds_of(five: &Five, wish: Wish) -> Grounds {
    let [ground, _, _, second, third] = *five;
    let is_dark = wish.is_dark;
    let (side, blend) = (side_for(is_dark), wish.blend / 100.0);
    let (lights, strengths) = (lights_of(ground, third, wish), strengths_of(ground, wish));
    let window = ground_in(lights.window, strengths.window, ground.h);
    let least = side.strong.second * vivid(second) * even(second.h, is_dark);
    let other = larger(strengths_of(second, wish).window * 1.2, least);
    let beside_window = lights.window + if is_dark { 0.07 } else { -0.01 };
    let other_light = lit(beside_window, second).clamp(side.grounds.0, side.grounds.1);
    let ends = [
        window.clone(),
        towards(&window, &ground_in(other_light, other, second.h), blend),
    ];
    let own = |color: Lch| {
        let c = side.strong.sidebar * vivid(color) * even(color.h, is_dark) * beside(ground, color);
        paint(lights.sidebar, c, color.h)
    };
    let is_own = rise(wish.tint, 70.0, 86.0);
    let sheet = |l: f64| {
        let (one, other) = (
            ground_in(l, strengths.sheet, ground.h),
            ground_in(l, strengths.sheet, second.h),
        );
        towards(&one, &other, 0.85 * blend)
    };
    let (lighter, stronger) = if is_dark { (0.11, 1.3) } else { (-0.085, 1.6) };
    let line = paint(lights.sheet + lighter, strengths.sheet * stronger, ground.h);
    Grounds {
        sidebar: [
            towards(&ends[0], &own(third), is_own),
            towards(&ends[1], &mixed(&own(third), &own(second), blend), is_own),
        ],
        window: ends,
        sheet: sheet(lights.sheet),
        panel: sheet(lights.panel),
        card: sheet(if is_dark { lights.sheet + 0.03 } else { lights.panel }),
        line: readable(&line, &[sheet(lights.sheet)], 1.25),
    }
}

/// How much the head is a block of its own: it is one only where all is bold.
fn head_in(wish: Wish) -> f64 {
    rise(wish.tint, 85.0, 98.0)
}

/// The one of `others` that goes with `color` on one ground: another color, but not one from across the wheel.
fn partner_of(color: Lch, others: &[Lch]) -> Lch {
    let is_partner = |way: f64| (12.0..=110.0).contains(&way);
    let partner = others
        .iter()
        .find(|other| is_partner(way_round(color.h, other.h).abs()));
    partner.copied().unwrap_or(Lch {
        l: color.l + 0.1,
        ..color
    })
}

/// A part as a theme writes it, with the way that it goes.
fn written(ends: &Ends, at: f64) -> String {
    let [from, to] = ends.clone();
    text_of(&Fill {
        from,
        to: Some(to),
        at: Some(at),
    })
}

/// What there is on the grounds, without the signs.
fn parts_of(five: &Five, wish: Wish, grounds: &Grounds) -> Palette {
    let Grounds {
        window,
        sidebar,
        sheet,
        panel,
        card,
        ..
    } = grounds;
    let [ground, accent, folders, second, third] = *five;
    let is_dark = wish.is_dark;
    let side = side_for(is_dark);
    let Side { strong, light, .. } = side;
    let (tint, depth, blend) = (wish.tint / 100.0, wish.depth / 100.0, wish.blend / 100.0);
    let partner = partner_of(accent, &[second, third, folders, ground]);
    let ends = |of: &dyn Fn(Lch) -> String| -> Ends { [of(accent), mixed(&of(accent), &of(partner), blend)] };
    let selection = ends(&|color| {
        let c = strong.selection * between(0.75, 1.1, tint) * vivid(color) * beside(ground, color);
        let l = if is_dark {
            smaller(lch_of(sheet).l + between(0.1, 0.16, tint), 0.45)
        } else {
            between(0.91, 0.86, tint)
        };
        paint(l, c, color.h)
    });
    let all = [
        window.as_slice(),
        sidebar.as_slice(),
        &[sheet.clone(), panel.clone(), card.clone()],
    ]
    .concat();
    let ink = 0.05 * tint.sqrt() * vivid(ground);
    let words = if is_dark {
        paint(
            between(0.93, 0.97, depth),
            (0.008 + 0.012 * tint) * vivid(accent),
            accent.h,
        )
    } else {
        paint(between(0.29, 0.2, depth), ink, ground.h)
    };
    let text = readable(&words, &all, 7.0);
    let quiet = readable(&paint(if is_dark { 0.76 } else { 0.5 }, ink, ground.h), &all, 4.6);
    let head = ends(&|color| {
        let c = strong.head * vivid(color) * even(color.h, is_dark) * beside(ground, color);
        let l = if is_dark {
            0.62
        } else {
            between(0.78, brightest(color.h), 0.5).clamp(0.74, 0.88)
        };
        let block = Lch {
            l: lit(l, color),
            c,
            h: color.h,
        };
        towards(sheet, &legible(block, std::slice::from_ref(&text), 4.6), head_in(wish))
    });
    let glow = |color: Lch| paint(lit(light.glow, color), strong.glow * vivid(color), color.h);
    let under_accent = [window.as_slice(), &[sheet.clone(), panel.clone()]].concat();
    let mut parts = Palette::new();
    if head_in(wish) > 0.0 {
        parts.set("head", written(&head, 90.0));
    }
    parts.set("text", text);
    parts.set("quiet", readable(&quiet, &selection, 3.1));
    parts.set(
        "accent",
        written(&ends(&|color| legible(color, &under_accent, side.accent)), 90.0),
    );
    parts.set("selection", written(&selection, 90.0));
    parts.set("folder", legible(folders, &[sheet.clone(), card.clone()], 1.55));
    parts.set("glow", written(&[glow(third), glow(second)], 180.0));
    parts.set(
        "patternColor",
        paint(lit(light.pattern, second), 0.12 * vivid(second), second.h),
    );
    parts.set(
        "weatherColor",
        paint(lit(light.weather, third), 0.1 * vivid(third), third.h),
    );
    parts
}

/// A sign's place on the wheel, and how light and how strong it is on a dark side and on a light one.
type Sign = (f64, (f64, f64), (f64, f64));

/// Each sign as it is by itself.
const OWN: [(&str, Sign); 8] = [
    ("red", (25.0, (0.69, 0.165), (0.57, 0.18))),
    ("orange", (55.0, (0.75, 0.145), (0.65, 0.15))),
    ("yellow", (88.0, (0.83, 0.14), (0.69, 0.135))),
    ("green", (150.0, (0.76, 0.14), (0.6, 0.13))),
    ("teal", (188.0, (0.77, 0.1), (0.59, 0.09))),
    ("blue", (254.0, (0.71, 0.125), (0.55, 0.14))),
    ("purple", (300.0, (0.71, 0.14), (0.54, 0.16))),
    ("pink", (354.0, (0.74, 0.14), (0.59, 0.165))),
];

/// The signs as one family with the five: about as light and as strong as those are, and each a little nearer to
/// them.
fn signs_of(five: &Five, on: &[String], is_dark: bool) -> Palette {
    let [_, others @ ..] = five;
    let mean = |of: &dyn Fn(Lch) -> f64| others.iter().fold(0.0, |sum, color| sum + of(*color)) / 4.0;
    let (times, lighter) = (0.5 + 0.65 * mean(&strength_of), 0.3 * (mean(&|color| color.l) - 0.7));
    let signs = SIGNS.iter().filter_map(|name| {
        let (_, (h, dark, light)) = OWN.iter().find(|(own, _)| own == name)?;
        let (l, c) = if is_dark { *dark } else { *light };
        let pull = others.iter().fold(0.0, |sum, color| {
            sum + way_round(*h, color.h) * near(color.h, *h, 45.0) * 0.4
        });
        let sign = color_of(Lch {
            l: l + lighter,
            c: c * times,
            h: h + pull.clamp(-9.0, 9.0),
        });
        Some((*name, readable(&sign, on, 3.1)))
    });
    signs.collect()
}

/// The colors of one side, made of five. A part that isn't there is as what it lies on, such as a sidebar or a head.
#[must_use]
pub fn palette_from(five: &Five, wish: Wish) -> Palette {
    let grounds = grounds_of(five, wish);
    let Grounds {
        window,
        sidebar,
        sheet,
        panel,
        card,
        line,
    } = &grounds;
    let is_own = distance(&sidebar[0], &window[0]) > 0.012;
    let mut palette = Palette::new().with("window", written(window, 200.0));
    if is_own {
        palette.set("sidebar", written(sidebar, 200.0));
    }
    palette.set("sheet", sheet.clone());
    palette.set("panel", panel.clone());
    palette.set("card", card.clone());
    palette.set("line", line.clone());
    palette.merged(&parts_of(five, wish, &grounds)).merged(&signs_of(
        five,
        &[sheet.clone(), panel.clone()],
        wish.is_dark,
    ))
}

/// From this distance on, two grounds of a look are two colors.
const APART: f64 = 0.05;

fn ends_of(fill: &str) -> Ends {
    let mut colors = colors_of(fill);
    let to = colors.pop().unwrap_or_else(|| fill.to_owned());
    let from = colors.into_iter().next().unwrap_or_else(|| to.clone());
    [from, to]
}

/// What a look has for `key`. A look that doesn't say has nothing there.
fn part_in<'seen>(seen: &'seen Seen, key: &str) -> &'seen str {
    seen.get(key).map_or("", String::as_str)
}

/// Whether a window has so much color that the sidebar is as bold as that is.
fn is_bold(window: Lch) -> bool {
    window.c > 0.06
}

/// Whether a look has a head with a color of its own.
fn has_head(seen: &Seen) -> bool {
    distance(&ends_of(part_in(seen, "head"))[0], part_in(seen, "sheet")) > APART
}

/// What the window and the sidebar of a look are made of: such a light that they come out as light as they are.
fn makers_of(seen: &Seen) -> (Lch, Lch) {
    let first_of = |key: &str| lch_of(&ends_of(part_in(seen, key))[0]);
    let (window, sidebar) = (first_of("window"), first_of("sidebar"));
    let sheet = part_in(seen, "sheet");
    let is_dark = is_dark_color(sheet);
    let depth = 100.0 * clamp((lch_of(sheet).l - window.l).abs() / if is_dark { 0.13 } else { 0.105 });
    let usual = |tint: f64| {
        let color = Lch { l: MIDDLE, ..window };
        let wish = Wish {
            is_dark,
            tint,
            depth,
            blend: 0.0,
        };
        lights_of(color, color, wish)
    };
    let maker = |ground: Lch, light: f64| {
        let l = (MIDDLE + (ground.l - light) / SWAY).clamp(0.25, 0.9);
        with_strength(l, ground.h, strength_of(ground))
    };
    let tint = match (is_bold(window), has_head(seen)) {
        (true, true) => 100.0,
        (true, false) => 85.0,
        (false, _) => 0.0,
    };
    (maker(window, usual(tint).window), maker(sidebar, usual(100.0).sidebar))
}

/// The parts of a look that can be blocks of a color that nothing else in it has.
const BLOCKS: [&str; 5] = ["sheet", "head", "title", "toolbar", "selection"];

/// Whether two colors are in the same place on the wheel, or nearly.
fn is_near(one: Lch, other: Lch) -> bool {
    way_round(one.h, other.h).abs() < 30.0
}

/// The five colors that a look has already. Where it has fewer than that, its signs are the others.
#[must_use]
pub fn five_of(seen: &Seen) -> Five {
    let both = |key: &str| ends_of(part_in(seen, key)).map(|color| lch_of(&color));
    let ([window, window_to], [accent, accent_to], [glow, glow_to]) = (both("window"), both("accent"), both("glow"));
    let folders = lch_of(part_in(seen, "folder"));
    let away = |color: &Lch| way_round(accent.h, color.h).abs();
    let mut signs: Vec<Lch> = SIGNS.iter().map(|name| lch_of(part_in(seen, name))).collect();
    signs.sort_by(|one, other| away(one).total_cmp(&away(other)));
    let another = |all: &[Lch], than: &[Lch]| {
        let is_other = |color: &&Lch| color.c > 0.03 && than.iter().all(|one| way_round(one.h, color.h).abs() > 14.0);
        all.iter().find(is_other).copied().unwrap_or(accent)
    };
    let (maker, sidebar) = makers_of(seen);
    // A gray window takes the accent's place on the wheel, so that there is a color as soon as one is wished for.
    let (h, strength) = if window.c < 0.004 {
        (accent.h, 0.0)
    } else {
        (window.h, strength_of(maker))
    };
    let ground = with_strength(maker.l, h, larger(0.35, strength));
    let blocks: Vec<Lch> = BLOCKS
        .iter()
        .map(|name| lch_of(&ends_of(part_in(seen, name))[0]))
        .filter(|color| !is_near(*color, window))
        .collect();
    let [window_from, window_end] = ends_of(part_in(seen, "window"));
    let around: &[Lch] = if distance(&window_from, &window_end) > APART {
        &[window_to]
    } else {
        &[]
    };
    let second = another(
        &[&[accent_to][..], around, &[glow_to], &blocks, &signs].concat(),
        &[accent, folders],
    );
    let has_sidebar = distance(&ends_of(part_in(seen, "sidebar"))[0], &window_from) > APART;
    if has_sidebar {
        return [ground, accent, folders, second, sidebar];
    }
    let third = if is_bold(window) {
        ground
    } else {
        another(&[&[glow][..], &blocks, &signs].concat(), &[accent, folders, second])
    };
    [ground, accent, folders, second, third]
}

/// The wish that comes the nearest to a look, so that what is changed first changes only that.
#[must_use]
pub fn wish_of(seen: &Seen, is_dark: bool) -> Wish {
    let five = five_of(seen);
    let [window, sidebar, accent] = ["window", "sidebar", "accent"].map(|key| ends_of(part_in(seen, key)));
    let off = |wish: Wish| {
        let made = grounds_of(&five, wish);
        let sheets =
            3.0 * distance(&made.sheet, part_in(seen, "sheet")) + distance(&made.panel, part_in(seen, "panel"));
        // A blend is seen in the accent too, and a head only where all is bold.
        let blend = if accent[0] == accent[1] {
            0.0015 * wish.blend
        } else {
            0.0
        };
        let rest = sheets + blend + if has_head(seen) { 0.0 } else { 0.3 * head_in(wish) };
        // No wish has a dark window round light sheets, or a light one round dark sheets.
        if is_dark_color(&window[0]) != is_dark {
            return rest;
        }
        let ends =
            [0, 1].map(|at| 1.5 * distance(&made.window[at], &window[at]) + distance(&made.sidebar[at], &sidebar[at]));
        rest + ends[0] + ends[1]
    };
    let about = |value: f64, step: f64| {
        [
            value,
            (value - step).clamp(0.0, 100.0),
            (value + step).clamp(0.0, 100.0),
        ]
    };
    [40.0, 20.0, 10.0, 5.0]
        .into_iter()
        .fold(USUAL.on(is_dark), |from, step| {
            let blends = if window[0] == window[1] {
                vec![0.0]
            } else {
                about(from.blend, step).to_vec()
            };
            let mut best: Option<(Wish, f64)> = None;
            for tint in about(from.tint, step) {
                for depth in about(from.depth, step) {
                    for blend in blends.iter().copied() {
                        let wish = Wish {
                            is_dark,
                            tint,
                            depth,
                            blend,
                        };
                        let far = off(wish);
                        if best.is_none_or(|(_, least)| far < least) {
                            best = Some((wish, far));
                        }
                    }
                }
            }
            best.map_or(from, |(wish, _)| wish)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{Dice, dice, hash_of};
    use crate::making::color::{contrast, is_color, middle};
    use crate::making::harmony::{HARMONIES, arranged};
    use crate::making::js;
    use crate::making::seen::seen_of;
    use crate::making::theme::{FILLS, PLAIN, plain, with_colors};
    use serde_json::Value as Json;

    const SIDES: [bool; 2] = [true, false];

    fn five() -> Five {
        let first = Lch {
            l: 0.6,
            c: 0.12,
            h: 255.0,
        };
        arranged(first, &HARMONIES[4])
    }

    fn color(throws: &mut Dice) -> Lch {
        let l = throws.next();
        let c = if throws.does(0.1) {
            0.0
        } else {
            throws.between(0.0, 0.35)
        };
        let h = throws.between(0.0, 360.0);
        Lch { l, c, h }
    }

    fn amount(throws: &mut Dice) -> f64 {
        if throws.does(0.3) {
            throws.one(&[0.0, 100.0])
        } else {
            throws.between(0.0, 100.0)
        }
    }

    /// Any five colors, also ones that nobody would choose, and any wish.
    fn anything(seed: u32, is_dark: bool) -> (Five, Wish) {
        let mut throws = dice(f64::from(seed));
        let five = if throws.does(0.5) {
            std::array::from_fn(|_| color(&mut throws))
        } else {
            let first = color(&mut throws);
            arranged(first, &throws.one(&HARMONIES))
        };
        let tint = amount(&mut throws);
        let depth = amount(&mut throws);
        let blend = amount(&mut throws);
        let wish = Wish {
            is_dark,
            tint,
            depth,
            blend,
        };
        (five, wish)
    }

    fn part<'palette>(palette: &'palette Palette, key: &str) -> &'palette str {
        palette.get(key).expect(key)
    }

    /// How well a part is read on another at least, where one or both can be of two colors.
    fn read(palette: &Palette, part: &str, on: &str) -> f64 {
        let lies_on = if on == "sidebar" { "window" } else { "sheet" };
        let under = palette.get(on).or_else(|| palette.get(lies_on)).expect(on);
        let mut least = f64::INFINITY;
        for one in colors_of(palette.get(part).expect(part)) {
            for other in colors_of(under) {
                least = least.min(contrast(&one, &other));
            }
        }
        least
    }

    const GROUNDS: [&str; 5] = ["window", "sidebar", "sheet", "panel", "card"];

    /// What has to be read, on what, and how well.
    const LEAST: [(&[&str], &[&str], f64); 8] = [
        (&["text"], &GROUNDS, 6.9),
        (&["quiet"], &GROUNDS, 4.5),
        (&["text"], &["head", "selection"], 4.5),
        (&["quiet"], &["selection"], 3.0),
        (&["accent"], &["window", "sheet", "panel"], 3.5),
        (&SIGNS, &["sheet", "panel"], 3.0),
        (&["folder"], &["sheet"], 1.5),
        (&["line"], &["sheet"], 1.2),
    ];

    #[test]
    fn whatever_the_colors_and_the_wish_are_all_of_it_can_be_read() {
        for seed in 1..=500 {
            for is_dark in SIDES {
                let (five, wish) = anything(seed, is_dark);
                let palette = palette_from(&five, wish);
                for (key, fill) in palette.iter() {
                    let most = if FILLS.contains(&key) { 2 } else { 1 };
                    assert!(most == 2 || PLAIN.contains(&key), "{key}");
                    let colors = colors_of(fill);
                    assert!(
                        colors.iter().all(|color| is_color(color)) && colors.len() <= most,
                        "{key}: {fill}"
                    );
                }
                for (parts, grounds, least) in LEAST {
                    for part in parts {
                        for on in grounds {
                            let well = read(&palette, part, on);
                            assert!(well >= least, "{part} on {on} has {well}: seed {seed}, {wish:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_same_colors_and_the_same_wish_give_the_same_palette_and_stay_as_they_are() {
        let (five, wish) = anything(3, true);
        let copy = (five, wish);
        assert_eq!(palette_from(&five, wish), palette_from(&five, wish));
        assert_eq!((five, wish), copy);
    }

    #[test]
    fn grounds_are_gray_without_a_tint_and_bold_with_all_of_it() {
        for is_dark in SIDES {
            let usual = USUAL.on(is_dark);
            let gray = palette_from(&five(), Wish { tint: 0.0, ..usual });
            let bold = palette_from(&five(), Wish { tint: 100.0, ..usual });
            for key in ["window", "sheet", "panel", "card", "line"] {
                assert!(lch_of(part(&gray, key)).c < 0.003, "{key}");
            }
            assert_eq!((gray.get("sidebar"), gray.get("head")), (None, None));
            assert!(lch_of(part(&bold, "window")).c > 0.06);
            assert!(distance(part(&bold, "sidebar"), part(&bold, "window")) > 0.08);
            assert!(distance(part(&bold, "head"), part(&bold, "sheet")) > 0.15);
        }
    }

    #[test]
    fn parts_stand_further_from_each_other_with_more_depth_and_grounds_have_two_colors_only_when_wished_for() {
        for is_dark in SIDES {
            let made = |wish: Wished| palette_from(&five(), USUAL.on(is_dark).with(wish));
            let apart = [0.0, 50.0, 100.0].map(|depth| {
                let wish = Wished {
                    depth: Some(depth),
                    ..Wished::default()
                };
                distance(part(&made(wish), "window"), part(&made(wish), "sheet"))
            });
            assert!(
                apart[0] < 0.01 && apart[1] > apart[0] + 0.03 && apart[2] > apart[1] + 0.03,
                "{apart:?}"
            );
            let blend = |blend: f64| Wished {
                blend: Some(blend),
                ..Wished::default()
            };
            let mut plain = made(blend(0.0));
            plain.remove("glow");
            assert!(plain.values().all(|fill| colors_of(fill).len() == 1));
            assert_eq!(colors_of(part(&made(blend(60.0)), "window")).len(), 2);
        }
    }

    #[test]
    fn another_accent_or_other_folders_leave_the_grounds_as_they_are() {
        for is_dark in SIDES {
            let wish = USUAL.on(is_dark);
            let before = palette_from(&five(), wish);
            let other = Lch {
                l: 0.7,
                c: 0.15,
                h: 340.0,
            };
            let [accent, folders] = [1, 2].map(|at| {
                let mut five = five();
                five[at] = other;
                palette_from(&five, wish)
            });
            for key in ["window", "sheet", "panel", "card", "line", "quiet", "glow"] {
                assert_eq!(
                    [accent.get(key), folders.get(key)],
                    [before.get(key), before.get(key)],
                    "{key}"
                );
            }
            assert_eq!(
                [accent.get("folder"), folders.get("accent")],
                [before.get("folder"), before.get("accent")]
            );
            assert!(way_round(340.0, lch_of(part(&accent, "accent")).h).abs() < 4.0);
            assert!(way_round(340.0, lch_of(part(&folders, "folder")).h).abs() < 4.0);
        }
    }

    #[test]
    fn a_sign_is_still_what_it_is_called() {
        let own = [25.0, 55.0, 88.0, 150.0, 188.0, 254.0, 300.0, 354.0];
        for seed in 1..=100 {
            for is_dark in SIDES {
                let (five, wish) = anything(seed, is_dark);
                let palette = palette_from(&five, wish);
                for (sign, place) in SIGNS.iter().zip(own) {
                    let Lch { c, h, .. } = lch_of(part(&palette, sign));
                    let is_itself = way_round(place, h).abs() < 13.0 && c > 0.025;
                    assert!(is_itself, "{sign} is {}, {seed}", part(&palette, sign));
                }
            }
        }
    }

    /// The looks that a wheel begins with: a side, and the colors that a theme names for it.
    const LOOKS: [(bool, &[(&str, &str)]); 6] = [
        (true, &[]),
        (false, &[]),
        (
            true,
            &[
                ("window", "#0c1310"),
                ("sheet", "#121b17"),
                ("text", "#e6efe6"),
                ("accent", "#ffab45"),
                ("folder", "#e8823a"),
            ],
        ),
        (
            true,
            &[
                ("window", "#0c3663"),
                ("sheet", "#0d3b6c"),
                ("text", "#e3efff"),
                ("accent", "#ff8371"),
                ("folder", "#e3efff"),
            ],
        ),
        (
            false,
            &[
                ("window", "#f0e7d5"),
                ("sheet", "#f3ebdb"),
                ("text", "#23272b"),
                ("accent", "#b3321f"),
                ("folder", "#23272b"),
            ],
        ),
        (
            false,
            &[
                ("window", "#d9f2e0 to #fff4c9"),
                ("sheet", "#fafff8"),
                ("accent", "#336a33"),
                ("folder", "#c4683f"),
            ],
        ),
    ];

    fn seen_with(is_dark: bool, colors: &[(&str, &str)]) -> Seen {
        let colors = colors.iter().map(|(key, color)| (*key, Some((*color).to_owned())));
        seen_of(&with_colors(&plain(""), is_dark, colors), is_dark)
    }

    #[test]
    fn the_wheel_begins_where_the_look_is() {
        for (is_dark, colors) in LOOKS {
            let seen = seen_with(is_dark, colors);
            let wish = wish_of(&seen, is_dark);
            for amount in [wish.tint, wish.depth, wish.blend] {
                assert!((0.0..=100.0).contains(&amount));
            }
            let again = palette_from(&five_of(&seen), wish);
            for key in ["window", "sheet", "accent", "folder"] {
                let (was, is) = (part(&seen, key), part(&again, key));
                assert!(distance(&middle(was), &middle(is)) < 0.04, "{key}: {was} is {is}");
            }
        }
    }

    #[test]
    fn each_kind_has_a_character_of_its_own() {
        assert_eq!(ROLES.len(), five().len());
        for is_dark in SIDES {
            let kinds = KINDS
                .iter()
                .filter(|kind| kind.wish.is_dark.unwrap_or(is_dark) == is_dark);
            let looks: Vec<(&str, Palette)> = kinds
                .map(|kind| {
                    let whole = Wish {
                        is_dark,
                        ..USUAL.on(is_dark).with(kind.wish)
                    };
                    for amount in [whole.tint, whole.depth, whole.blend] {
                        assert!((0.0..=100.0).contains(&amount), "{}", kind.id);
                    }
                    (kind.id, palette_from(&five(), whole))
                })
                .collect();
            for (at, (id, one)) in looks.iter().enumerate() {
                for (other_id, other) in looks.iter().skip(at + 1) {
                    let window = distance(&middle(part(one, "window")), &middle(part(other, "window")));
                    let sheet = distance(part(one, "sheet"), part(other, "sheet"));
                    assert!(window + sheet > 0.025, "{id} is as {other_id}");
                }
            }
        }
    }

    fn json_of(palette: &Palette) -> String {
        js::stringify(&Json::Object(palette.to_json()))
    }

    fn written(five: &Five) -> String {
        let all = five.map(|color| {
            let Lch { l, c, h } = color;
            let (l, c, h) = (js::fixed(l, 9), js::fixed(c, 9), js::fixed(h, 6));
            format!("{} {l} {c} {h}", color_of(color))
        });
        all.join(" | ")
    }

    /// What a wheel finds in a look, on its side and on the other.
    fn look(lines: &mut Vec<String>, is_dark: bool, seen: &Seen) {
        lines.push(format!("five {}", written(&five_of(seen))));
        for side in [is_dark, !is_dark] {
            let wish = wish_of(seen, side);
            let (tint, depth, blend) = (js::text(wish.tint), js::text(wish.depth), js::text(wish.blend));
            lines.push(format!("wish {} {tint} {depth} {blend}", wish.is_dark));
        }
    }

    #[test]
    fn palettes_and_wishes_are_as_the_script_makes_them() {
        let mut lines = Vec::new();
        for seed in 1..=80 {
            for is_dark in SIDES {
                let (five, wish) = anything(seed, is_dark);
                let palette = palette_from(&five, wish);
                let text = json_of(&palette);
                let (tint, depth, blend) = (js::text(wish.tint), js::text(wish.depth), js::text(wish.blend));
                let wished = format!("{{\"isDark\":{is_dark},\"tint\":{tint},\"depth\":{depth},\"blend\":{blend}}}");
                lines.push(format!(
                    "palette {seed} {wished} {} {}",
                    js::length(&text),
                    hash_of(&text)
                ));
                if seed <= 3 {
                    lines.push(text);
                }
                let rooms = five.map(|color| js::text(room_for(color)));
                lines.push(format!("room {}", rooms.join(" ")));
                if seed <= 24 {
                    let colors = palette.iter().map(|(key, color)| (key, Some(color.clone())));
                    let seen = seen_of(&with_colors(&plain(""), is_dark, colors), is_dark);
                    look(&mut lines, is_dark, &seen);
                }
            }
        }
        for kind in &KINDS {
            for is_dark in SIDES {
                let whole = Wish {
                    is_dark,
                    ..USUAL.on(is_dark).with(kind.wish)
                };
                let text = json_of(&palette_from(&five(), whole));
                lines.push(format!("kind {} {} {is_dark} {text}", kind.id, kind.label));
            }
        }
        let roles = ROLES.map(|role| format!("{}: {}", role.id.name(), role.label));
        lines.push(roles.join(", "));
        for (is_dark, colors) in LOOKS {
            look(&mut lines, is_dark, &seen_with(is_dark, colors));
        }
        let gold = include_str!("gold/basey_palette.txt").trim().replace("\r\n", "\n");
        for (line, wanted) in lines.iter().zip(gold.lines()) {
            assert_eq!(line, wanted);
        }
        assert_eq!(lines.len(), gold.lines().count());
    }
}
