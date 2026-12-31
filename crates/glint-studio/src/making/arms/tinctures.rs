//! The tinctures of heraldry and the rule for them: a metal lies on a colour and a colour on a metal, so that one sees
//! from afar what is on a shield.

use crate::making::chance::Dice;
use crate::making::color::{Lch, color_of};

/// One of the two metals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Metal {
    /// Gold.
    Or,
    /// Silver.
    Argent,
}

/// One of the five colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Colour {
    /// Blue.
    Azure,
    /// Red.
    Gules,
    /// Black.
    Sable,
    /// Green.
    Vert,
    /// Purple.
    Purpure,
}

/// A metal or a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tincture {
    /// One of the metals.
    Metal(Metal),
    /// One of the colours.
    Colour(Colour),
}

/// Gold and silver.
pub const METALS: [Metal; 2] = [Metal::Or, Metal::Argent];
/// Blue, red, black, green and purple.
pub const COLOURS: [Colour; 5] = [
    Colour::Azure,
    Colour::Gules,
    Colour::Sable,
    Colour::Vert,
    Colour::Purpure,
];

impl Metal {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Or => "or",
            Self::Argent => "argent",
        }
    }
}

impl Colour {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Azure => "azure",
            Self::Gules => "gules",
            Self::Sable => "sable",
            Self::Vert => "vert",
            Self::Purpure => "purpure",
        }
    }
}

impl Tincture {
    /// As heralds call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Metal(metal) => metal.name(),
            Self::Colour(colour) => colour.name(),
        }
    }
}

impl From<Metal> for Tincture {
    fn from(metal: Metal) -> Self {
        Self::Metal(metal)
    }
}

impl From<Colour> for Tincture {
    fn from(colour: Colour) -> Self {
        Self::Colour(colour)
    }
}

/// Whether a tincture is one of the two metals.
#[must_use]
pub const fn is_metal(tincture: Tincture) -> bool {
    matches!(tincture, Tincture::Metal(_))
}

/// Heralds only say "azure", and each house has its own: how light, how strong and where on the wheel it can be.
const RANGES: [(Tincture, [[f64; 2]; 3]); 7] = [
    (Tincture::Metal(Metal::Or), [[0.8, 0.85], [0.135, 0.165], [80.0, 92.0]]),
    (
        Tincture::Metal(Metal::Argent),
        [[0.955, 0.975], [0.006, 0.022], [70.0, 100.0]],
    ),
    (
        Tincture::Colour(Colour::Azure),
        [[0.38, 0.52], [0.12, 0.16], [250.0, 264.0]],
    ),
    (
        Tincture::Colour(Colour::Gules),
        [[0.48, 0.56], [0.18, 0.2], [20.0, 29.0]],
    ),
    (
        Tincture::Colour(Colour::Sable),
        [[0.22, 0.27], [0.012, 0.03], [250.0, 300.0]],
    ),
    (
        Tincture::Colour(Colour::Vert),
        [[0.4, 0.5], [0.09, 0.12], [148.0, 166.0]],
    ),
    (
        Tincture::Colour(Colour::Purpure),
        [[0.38, 0.46], [0.13, 0.16], [304.0, 324.0]],
    ),
];

/// The colors that a house has for the tinctures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shades {
    /// Each tincture with its color, in the order of the ranges.
    colors: Vec<(Tincture, String)>,
}

impl Shades {
    /// The color that a tincture has in this house.
    #[must_use]
    pub fn of(&self, tincture: impl Into<Tincture>) -> &str {
        let tincture = tincture.into();
        self.colors
            .iter()
            .find(|(one, _)| *one == tincture)
            .map_or("", |(_, color)| color)
    }

    /// Each tincture with its color: the metals first, then the colours.
    pub fn iter(&self) -> impl Iterator<Item = (Tincture, &str)> {
        self.colors.iter().map(|(tincture, color)| (*tincture, color.as_str()))
    }
}

/// The colors of one house.
pub fn shades_of(throws: &mut Dice) -> Shades {
    let colors = RANGES.map(|(tincture, ranges)| {
        let [l, c, h] = ranges.map(|[from, to]| throws.between(from, to));
        (tincture, color_of(Lch { l, c, h }))
    });
    Shades { colors: colors.into() }
}
