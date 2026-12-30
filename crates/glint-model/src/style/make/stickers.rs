//! What a family sticks on the window, now and then: a sign or a few words in a corner, as a designer would leave it.

use super::super::{Ink, Motif, Moves, Role, Spot, StickOn, Sticker};
use crate::wallpaper::Percent;

/// A sticker as the tables have it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Stuck {
    /// What it shows, as a theme's file says it: a sign's name, an emoji, or `words:` and some words.
    pub draw: &'static str,
    /// How far to the front it is.
    pub on: StickOn,
    /// The corner it is in.
    pub at: Spot,
    /// How far it is into the window from there, along and down. Less than nothing is over the edge.
    pub from: (i16, i16),
    /// How high it is, in pixels.
    pub size: u16,
    /// How far it is turned, in degrees round the clock.
    pub turn: i16,
    /// What it is drawn in.
    pub ink: Role,
    /// How plain it is, in percent.
    pub strength: u8,
}

/// `draw` under the files in the corner `at`, `from` there and `size` high: faint, in the accent.
pub(super) const fn stuck(draw: &'static str, at: Spot, from: (i16, i16), size: u16) -> Stuck {
    Stuck {
        draw,
        on: StickOn::Files,
        at,
        from,
        size,
        turn: 0,
        ink: Role::Accent,
        strength: 24,
    }
}

impl Stuck {
    /// This, turned by `turn` degrees.
    pub(super) const fn turned(self, turn: i16) -> Self {
        Self { turn, ..self }
    }

    /// This in `ink`, as plain as `strength` says.
    pub(super) const fn inked(self, ink: Role, strength: u8) -> Self {
        Self { ink, strength, ..self }
    }

    /// This as far to the front as `on` says.
    pub(super) const fn on(self, on: StickOn) -> Self {
        Self { on, ..self }
    }

    /// It as a theme has it. None where it draws nothing, which the tests don't let a table say.
    pub(super) fn sticker(self) -> Option<Sticker> {
        Some(self.showing(Motif::parse(self.draw)?))
    }

    /// It with `motif` for what it shows.
    pub(super) fn showing(self, motif: Motif) -> Sticker {
        let (x, y) = self.from;
        let moves = match &motif {
            Motif::Sign(name) => way_of(name),
            _ => Moves::Still,
        };
        // Only what is small and out of the way of words goes all across.
        let can_pass = self.size <= 150 && self.on == StickOn::Files;
        Sticker {
            moves: if moves == Moves::Passes && !can_pass {
                Moves::Drifts
            } else {
                moves
            },
            on: self.on,
            at: self.at,
            x,
            y,
            size: self.size,
            turn: self.turn,
            ink: Ink::Of(self.ink),
            strength: Percent::new(self.strength),
            ..Sticker::new(motif)
        }
    }
}

/// How what the sign `name` shows moves in a window, where it is something that does.
fn way_of(name: &str) -> Moves {
    match name {
        "bird" | "cloud" | "plane" | "sailboat" | "satellite" | "ship" => Moves::Passes,
        "feather" | "fish" | "leaf" | "snowflake" | "turtle" | "wind" => Moves::Drifts,
        "balloon" | "ghost" | "heart" | "rocket" => Moves::Floats,
        "flame" | "flame-kindling" | "lightbulb" | "moon" | "moon-star" | "sparkles" | "star" | "sun" => Moves::Glows,
        "anchor" | "cherry" | "headphones" | "umbrella" => Moves::Swings,
        "cat" | "flower" | "flower-2" | "sprout" | "squirrel" => Moves::Breathes,
        "bug" | "orbit" => Moves::Orbits,
        "shell" | "waves-horizontal" => Moves::Bobs,
        _ => Moves::Still,
    }
}
