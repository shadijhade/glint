//! Large shapes for the ground of a poster whose theme has no scene of its own: suns, rays, stripes, hills and blocks.

use super::look::{Look, Room, disc, filled, lined, n, name_fill, painted, path};
use crate::making::chance::{Dice, dice, hash_of};
use crate::making::color::{
    Fill, Lch, changed, colors_of, contrast, fill_of, lch_of, middle, mixed, readable, way_round,
};
use crate::making::js;
use crate::making::math;
use glint_model::num::{nearest_f64, saturating_usize};
use std::f64::consts::PI;

/// How large a poster is, where its window begins and its colors do, and where there are words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stage {
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
    /// Where the window begins, from the top.
    pub top: f64,
    /// Where the colors begin.
    pub foot: f64,
    /// How far to the right there are words, from the upper left on.
    pub words_right: f64,
    /// How far down there are words, from the upper left on.
    pub words_foot: f64,
    /// Where the small words are.
    pub said: Room,
}

/// What the shapes are painted with. The name can be read on all of it.
struct Paint {
    /// What the accent and the window are mixed by.
    mixing: Mixing,
    /// All of the accent, and the theme's other color.
    full: String,
    other: String,
    /// The way from one of them to the other, or what is left of it where they are too far apart.
    both: String,
}

/// Which large shapes there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tune {
    Rise,
    Rays,
    Stripes,
    Hills,
    Blocks,
}

impl Tune {
    fn play(self, stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
        match self {
            Self::Rise => rise(stage, paint, throws),
            Self::Rays => rays(stage, paint, throws),
            Self::Stripes => stripes(stage, paint, throws),
            Self::Hills => hills(stage, paint, throws),
            Self::Blocks => blocks(stage, paint, throws),
        }
    }
}

/// A sun that comes up behind the window, in rings of light.
fn rise(stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
    let Stage { wide, top, .. } = *stage;
    let (x, y) = (wide * throws.between(0.7, 0.8), top + 20.0);
    let ring = |much: f64, at: f64| disc(x, y, top * much, &filled(&paint.tint(0.1 + at * 0.13), 1.0));
    [
        ring(1.42, 0.0),
        ring(1.15, 1.0),
        ring(0.9, 2.0),
        disc(x, y, top * 0.66, &paint.both),
    ]
    .concat()
}

/// Rays from behind the window, and a sun in the middle of them. Between two of them is room for the small words.
fn rays(stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
    let Stage { wide, high, top, .. } = *stage;
    let (x, y) = (wide * throws.between(0.7, 0.8), top + 40.0);
    let (far, step) = (wide + high, PI / 14.0);
    let at = |turn: f64| format!("{} {}", n(x + math::cos(turn) * far), n(y + math::sin(turn) * far));
    let all = (0..14_u32).map(|nth| {
        let begins = f64::from(nth * 2);
        format!(
            "M{} {}L{}L{}z",
            n(x),
            n(y),
            at((begins + 0.5) * step),
            at((begins + 1.5) * step)
        )
    });
    let all: String = all.collect();
    [
        path(&all, &filled(&paint.tint(0.16), 1.0)),
        disc(x, y, top * 0.6, &paint.both),
    ]
    .concat()
}

/// Stripes that come from the left, turn behind the window and go up over it.
fn stripes(stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
    let Stage { wide, high, foot, .. } = *stage;
    let across = wide.min(high) * 0.058;
    let (x, y) = (wide - across * throws.between(5.5, 7.5), foot - across * 5.6);
    let [first, second, third] = [0.12, 0.24, 0.38].map(|much| paint.tint(much));
    let colors = [&first, &second, &third, &paint.full, &paint.other];
    let all = (0..5_u32).zip(colors).map(|(at, color)| {
        let off = f64::from(at) * across;
        let turn = 120.0 + off;
        let round = n(turn);
        let way = format!(
            "M-20 {}H{}a{round} {round} 0 0 0 {round} -{round}V-20",
            n(y + off),
            n(x + off - turn)
        );
        path(&way, &lined(color, across + 0.5, 1.0))
    });
    all.collect()
}

/// Hills, one behind the other, and a sun over them.
fn hills(stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
    let Stage { wide, high, top, .. } = *stage;
    let hill = |left: f64, right: f64, much: f64| {
        let (start, dip, end) = (high * left, top * 1.25, top * right);
        let at = |x: f64, y: f64| format!("{} {}", n(wide * x), n(y));
        let way = format!(
            "M0 {}C{} {} {}S{} {}V{}H0z",
            n(start),
            at(0.18, f64::midpoint(start, dip)),
            at(0.3, dip),
            at(0.48, dip),
            at(0.8, end),
            at(1.0, end),
            js::text(high)
        );
        path(&way, &filled(&paint.tint(much), 1.0))
    };
    let round = (top * 0.4).min(wide * 0.15);
    let sun = disc(wide * throws.between(0.68, 0.78), round * 1.35, round, &paint.both);
    [
        sun,
        hill(0.52, 0.5, 0.14),
        hill(0.64, 0.72, 0.27),
        hill(0.76, 0.92, 0.42),
    ]
    .concat()
}

/// Quarters and halves of circles side by side, where there are no words.
fn blocks(stage: &Stage, paint: &Paint, throws: &mut Dice) -> String {
    let Stage {
        wide, top, words_right, ..
    } = *stage;
    let size = (top + 24.0) / 3.0;
    let (h, s) = (n(size / 2.0), n(size));
    let quarter = format!("M-{h} -{h}h{s}a{s} {s} 0 0 1 -{s} {s}z");
    let round = format!("M-{h} 0a{h} {h} 0 0 1 {s} 0a{h} {h} 0 0 1 -{s} 0z");
    let half = format!("M-{h} -{h}h{s}a{h} {h} 0 0 1 -{s} 0z");
    let full = format!("M-{h} -{h}h{s}v{s}h-{s}z");
    let shapes: [&str; 6] = [&quarter, &quarter, &round, &half, &full, ""];
    let [faint, soft, strong] = [0.12, 0.24, 0.4].map(|much| paint.tint(much));
    let colors = [&faint, &soft, &soft, &strong, &strong, &paint.full, &paint.other];
    let count = saturating_usize(((wide - words_right) / size).floor() * 3.0);
    let all = (0..count).map(|at| {
        let x = wide - (nearest_f64(at / 3) + 0.5) * size;
        let y = (nearest_f64(at % 3) + 0.5) * size;
        let (color, shape) = (throws.one(&colors), throws.one(&shapes));
        let turn = throws.whole(0.0, 3.0) * 90.0;
        if shape.is_empty() {
            return String::new();
        }
        let place = format!(
            r#"transform="translate({} {}) rotate({})" {}"#,
            n(x),
            n(y),
            js::text(turn),
            filled(color, 1.0)
        );
        path(shape, &place)
    });
    all.collect()
}

/// The shapes that are nearest to one of Glint's own scenes, which a plugin has no drawings of.
fn tune_of(scene: &str) -> Option<Tune> {
    match scene {
        "planets" | "sunset" => Some(Tune::Rise),
        "rays" => Some(Tune::Rays),
        "circuit" | "ribbons" => Some(Tune::Stripes),
        "city" | "rooftops" | "shapes" => Some(Tune::Blocks),
        "clouds" | "dunes" | "forest" | "meadow" | "peaks" | "reef" | "sea" => Some(Tune::Hills),
        _ => None,
    }
}

/// Large shapes in the theme's colors, by its scene, its corners and its name.
#[must_use]
pub fn shapes_of(look: &Look, stage: &Stage) -> String {
    let name = look.word("name").unwrap_or_default();
    let mut throws = dice(f64::from(hash_of(name)));
    let has_room = stage.wide - stage.words_right > stage.top;
    let mut fit = if ["square", "slight"].contains(&look.chosen("corners")) {
        vec![Tune::Rays, Tune::Stripes]
    } else {
        vec![Tune::Rise, Tune::Hills, Tune::Stripes]
    };
    if has_room {
        fit.push(Tune::Blocks);
    }
    let chosen = throws.one_of(&fit).copied().unwrap_or(Tune::Stripes);
    let tune = tune_of(look.chosen("scene")).unwrap_or(chosen);
    let tune = if tune == Tune::Blocks && !has_room {
        Tune::Stripes
    } else {
        tune
    };
    tune.play(stage, &paint_of(look), &mut throws)
}

/// The accent and the window, and the colors of a name that is read on all that is made of them.
struct Mixing {
    accent: String,
    ground: String,
    names: Vec<String>,
}

impl Mixing {
    /// `color`, as far as the name can be read on it.
    fn on(&self, color: &str) -> String {
        // A name in the accent's own colors is lost on them, unless they are more like the window there.
        let under = if self.names.len() > 1 {
            fainter(color, &self.ground, &self.names)
        } else {
            readable(color, &self.names, 4.5)
        };
        warmer(&under, lch_of(color).l)
    }
}

impl Paint {
    /// So much of the accent on the window, from 0 to 1.
    fn tint(&self, much: f64) -> String {
        let Mixing { accent, ground, .. } = &self.mixing;
        self.mixing.on(&mixed(ground, accent, much))
    }
}

/// The accent and the other color, as far as the name can be read on them.
fn paint_of(look: &Look) -> Paint {
    let Fill { from: accent, to, .. } = fill_of(look.color("accent"));
    let second = to.unwrap_or_else(|| look.color("folder").to_owned());
    let mixing = Mixing {
        accent,
        ground: middle(look.color("window")),
        names: colors_of(&name_fill(look)),
    };
    let (full, other) = (mixing.on(&mixing.accent), mixing.on(&second));
    // Between two colors from the other sides of the wheel there is only mud.
    let is_far = way_round(lch_of(&full).h, lch_of(&other).h).abs() > 100.0;
    let both = if is_far {
        let beside = changed(&other, |Lch { l, c, h }| Lch { l, c, h: h - 25.0 });
        format!("{other} to {}", mixing.on(&beside))
    } else {
        format!("{full} to {other}")
    };
    Paint {
        mixing,
        full,
        other,
        both: painted(look, &both, 1.0),
    }
}

/// A color that is so much nearer to the ground's lightness that the names can be read on it.
fn fainter(color: &str, ground: &str, names: &[String]) -> String {
    let end = lch_of(ground).l;
    let mut all = (0..10_u32).map(|at| {
        changed(color, |Lch { l, c, h }| Lch {
            l: l + ((end - l) * f64::from(at)) / 10.0,
            c,
            h,
        })
    });
    let read = all.find(|one| names.iter().all(|name| contrast(name, one) >= 2.2));
    read.unwrap_or_else(|| ground.to_owned())
}

/// A yellow that has become darker looks green. With more red in it, it looks like its own shade.
fn warmer(color: &str, before: f64) -> String {
    changed(color, |Lch { l, c, h }| Lch {
        l,
        c,
        h: if h > 50.0 && h < 115.0 {
            h - (before - l).max(0.0) * 90.0
        } else {
            h
        },
    })
}
