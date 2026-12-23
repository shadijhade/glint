//! The families of themes: each a point of view on how a window should look, with the cuts and the stories of colors
//! that go with it.
//!
//! A family says what goes together and, by what it leaves out, what never does: blueprints have no shadows, candy has
//! no square corners, and a newspaper has no rain. In every table the first entries are what the family is and the last
//! ones what it is only now and then, so what is loud or rare comes last ([`super::dice::Dice::early`]).

mod nature;
mod night;
mod print;
mod things;

use super::cuts::{Files, Header, Scenery, Shapes, Toolbar};
use super::stickers::Stuck;
use super::story::Story;
use crate::store::TextWeight;

/// Which family it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kin {
    /// Ink on good paper.
    Paper,
    /// The front page of a newspaper.
    Newsroom,
    /// White lines on blue.
    Blueprint,
    /// Flat loud colors, black lines and hard shadows.
    Brutal,
    /// Raw concrete and one safety color.
    Concrete,
    /// One color, or none.
    Mono,
    /// A city by night through a wet window.
    Glass,
    /// The sky after the sun is gone.
    Dusk,
    /// Lights over the snow.
    Aurora,
    /// Planets and instruments.
    Space,
    /// An arcade with its lights on.
    Arcade,
    /// Letters that glow on an old screen.
    Terminal,
    /// Pines in the fog.
    Fog,
    /// Sand, clay and one turquoise stone.
    Desert,
    /// Under water.
    Deep,
    /// Pressed leaves.
    Botanical,
    /// Leaves that fall, and a fire inside.
    Autumn,
    /// Cherry trees in flower.
    Sakura,
    /// A sweet shop.
    Candy,
    /// Blue painted on white.
    Porcelain,
    /// A record player and a brown sofa.
    Vinyl,
    /// White walls by the sea at noon.
    Riviera,
    /// Paper clips, folder tabs and pastel paper.
    Desk,
    /// A beige machine with large pixels.
    Old,
}

/// The text of a theme: its font, that of code, and how heavy it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Body {
    /// The font of everything. Empty for Glint's own.
    pub font: &'static str,
    /// The font of code. Empty for Glint's own.
    pub code: &'static str,
    /// How heavy text is.
    pub weight: TextWeight,
}

impl Body {
    /// Glint's own.
    pub(super) const USUAL: Self = body("", "");
}

/// Text in `font`, with code in `code`.
pub(super) const fn body(font: &'static str, code: &'static str) -> Body {
    Body {
        font,
        code,
        weight: TextWeight::Regular,
    }
}

impl Body {
    /// This, as heavy as `weight` says.
    pub(super) const fn heavy(self, weight: TextWeight) -> Self {
        Self { weight, ..self }
    }
}

/// A family of themes. Its tables begin with what is most like it.
#[derive(Debug)]
pub(super) struct Family {
    /// Which it is.
    pub kin: Kin,
    /// How often it comes up beside the others, where 10 is as often as most do.
    pub often: u8,
    /// How many of a hundred are dark.
    pub dark: u8,
    /// How many of a hundred have stickers.
    pub stuck: u8,
    /// How many of a hundred have an emblem of their own.
    pub marked: u8,
    /// The words it is found by.
    pub tags: &'static [&'static str],
    /// Its texts.
    pub bodies: &'static [Body],
    /// Its colors.
    pub stories: &'static [Story],
    /// How its window is cut.
    pub shapes: &'static [Shapes],
    /// How it shows files.
    pub files: &'static [Files],
    /// The top of its window.
    pub headers: &'static [Header],
    /// Its toolbar.
    pub toolbars: &'static [Toolbar],
    /// What is behind it.
    pub sceneries: &'static [Scenery],
    /// The signs it can have in the place of Glint's own mark.
    pub emblems: &'static [&'static str],
    /// What it sticks on the window, a few at a time.
    pub stickers: &'static [&'static [Stuck]],
}

/// Every family.
pub(super) const FAMILIES: &[&Family] = &[
    &print::PAPER,
    &print::NEWSROOM,
    &print::BLUEPRINT,
    &print::BRUTAL,
    &print::CONCRETE,
    &print::MONO,
    &night::GLASS,
    &night::DUSK,
    &night::AURORA,
    &night::SPACE,
    &night::ARCADE,
    &night::TERMINAL,
    &nature::FOG,
    &nature::DESERT,
    &nature::DEEP,
    &nature::BOTANICAL,
    &nature::AUTUMN,
    &nature::SAKURA,
    &things::CANDY,
    &things::PORCELAIN,
    &things::VINYL,
    &things::RIVIERA,
    &things::DESK,
    &things::OLD,
];
