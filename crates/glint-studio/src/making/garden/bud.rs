//! A child of the garden before it is made: the look that it comes from, and what the genes have said about it so far.

use super::genes::Gene;
use super::together::Character;
use crate::making::chance::Dice;
use crate::making::modes::{sides_of, whole_of};
use crate::making::theme::{Part, Seen, Theme, palette_of};
use serde_json::{Map, Value as Json};

/// A theme and all colors of both its sides.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The theme.
    pub theme: Theme,
    /// Its colors in the light, and those in the dark.
    pub seen: [Seen; 2],
}

impl Look {
    /// Its colors on one side.
    #[must_use]
    pub fn on(&self, is_dark_side: bool) -> &Seen {
        &self.seen[usize::from(is_dark_side)]
    }
}

/// Options of a theme, and keys that stand beside its style, by their names.
pub type Options = Map<String, Json>;

/// How all colors change at once. Each of these is 0 where nothing changes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shift {
    /// By how many degrees all go round the wheel.
    pub turn: f64,
    /// By how many more the accent goes.
    pub apart: f64,
    /// Cooler below 0, and warmer above.
    pub warmth: f64,
    /// Darker grounds below 0, and lighter ones above.
    pub light: f64,
    /// How much stronger the grounds are: 1 is twice as strong, and -1 half.
    pub tint: f64,
    /// How much stronger the accent is.
    pub strength: f64,
    /// How much further from each other all is in light.
    pub contrast: f64,
}

impl Shift {
    /// This with what `other` names in place of its own.
    #[must_use]
    pub fn with(self, other: Shifted) -> Self {
        Self {
            turn: other.turn.unwrap_or(self.turn),
            apart: other.apart.unwrap_or(self.apart),
            warmth: other.warmth.unwrap_or(self.warmth),
            light: other.light.unwrap_or(self.light),
            tint: other.tint.unwrap_or(self.tint),
            strength: other.strength.unwrap_or(self.strength),
            contrast: other.contrast.unwrap_or(self.contrast),
        }
    }
}

/// Some of a [`Shift`]: what isn't named stays as it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shifted {
    /// By how many degrees all go round the wheel.
    pub turn: Option<f64>,
    /// By how many more the accent goes.
    pub apart: Option<f64>,
    /// Cooler, or warmer.
    pub warmth: Option<f64>,
    /// Darker grounds, or lighter ones.
    pub light: Option<f64>,
    /// How much stronger the grounds are.
    pub tint: Option<f64>,
    /// How much stronger the accent is.
    pub strength: Option<f64>,
    /// How much further from each other all is in light.
    pub contrast: Option<f64>,
}

impl Shifted {
    /// Nothing of it.
    pub const NOTHING: Self = Self {
        turn: None,
        apart: None,
        warmth: None,
        light: None,
        tint: None,
        strength: None,
        contrast: None,
    };
}

/// The second color of a window: how far it is from the first one on the wheel and in light, and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blend {
    /// How far it is on the wheel.
    pub by: f64,
    /// How far it is in light.
    pub light: f64,
    /// Which way the window goes over into it.
    pub at: f64,
}

/// What becomes of the second color of a window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Second {
    /// There is none any more.
    Gone,
    /// It is this one.
    There(Blend),
}

/// What there is behind a window beside its scene.
#[derive(Debug, Clone, PartialEq)]
pub struct World {
    /// The weather on the light side.
    pub day: String,
    /// The weather on the dark side.
    pub night: String,
    /// How far the light behind the window is from the accent on the wheel.
    pub glow: f64,
    /// A drawing that comes with Glint and stands in the head.
    pub guest: Option<String>,
}

/// What the genes do to a child.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Change {
    /// How all its colors change.
    pub colors: Shift,
    /// What becomes of the second color of its window, if anything does.
    pub blend: Option<Second>,
    /// Whether a theme for the light becomes one for the dark, or the other way round.
    pub is_turned: bool,
    /// Whether it becomes so different that nothing fits any more that was drawn for its parent.
    pub is_other: bool,
    /// The options that it gets.
    pub options: Options,
    /// Where it moves to.
    pub world: Option<World>,
}

/// One child before it is made.
#[derive(Debug, Clone)]
pub struct Bud<'all> {
    /// The look of its parent, or what there is of both parents.
    pub look: &'all Look,
    /// Its parents.
    pub parents: &'all [&'all Theme],
    /// Which of the children it is.
    pub nth: usize,
    /// How wild it is, from 0 to 1.
    pub wild: f64,
    /// The parts that may change.
    pub free: &'all [Part],
    /// The dice that all by chance in it comes from.
    pub throws: Dice,
    /// The orders that all children go through.
    pub orders: &'all Orders,
}

/// The orders in which the children go through all that there is, so that each of them gets something else.
#[derive(Debug, Clone)]
pub struct Orders {
    /// The genes.
    pub genes: Vec<&'static Gene>,
    /// The characters.
    pub characters: Vec<&'static Character>,
    /// The names of the sceneries.
    pub sceneries: Vec<&'static str>,
    /// The layouts.
    pub layouts: Vec<&'static str>,
    /// The ways to have something of each of two parents: whether each group of parts is from the second one.
    pub ways: Vec<[bool; 4]>,
    /// Where on the wheel the first child begins.
    pub turn: f64,
}

/// `value`, or the end of the way from `least` to `most` that is nearer to it. What is no number stays none.
#[must_use]
pub fn clamp(value: f64, least: f64, most: f64) -> f64 {
    if value.is_nan() {
        value
    } else {
        value.max(least).min(most)
    }
}

/// The colors on the first side that a look is seen on.
#[must_use]
pub fn shown(look: &Look) -> &Seen {
    look.on(sides_of(&look.theme).first().copied().unwrap_or(false))
}

/// A theme with its colors, as Glint has `seen` them. It is asked about this `theme` and no copy of it.
#[must_use]
pub fn look_of(theme: &Theme, seen: &dyn Fn(&Theme, bool) -> Seen) -> Look {
    let seen = [seen(theme, false), seen(theme, true)];
    Look {
        theme: theme.clone(),
        seen,
    }
}

/// A theme that is only made now, with its colors as they are worked out here.
#[must_use]
pub fn worked_out(theme: Theme) -> Look {
    let seen = [false, true].map(|is_dark_side| whole_of(&palette_of(&theme, is_dark_side), is_dark_side));
    Look { theme, seen }
}
