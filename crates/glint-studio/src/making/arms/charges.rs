//! The charges that a coat of arms can have, what they are called, and how large each has to be drawn.

use super::beasts::BEASTS;
use super::blazon::Arms;
use super::plants::PLANTS;
use super::things::THINGS;
use crate::english;

/// A charge, by its name here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Charge {
    /// An acorn.
    Acorn,
    /// A clover.
    Clover,
    /// Grapes.
    Grapes,
    /// A fleur-de-lis.
    Lily,
    /// An oak leaf.
    OakLeaf,
    /// A rose.
    Rose,
    /// A thistle.
    Thistle,
    /// A tree.
    Tree,
    /// A tulip.
    Tulip,
    /// Wheat.
    Wheat,
    /// A bee.
    Bee,
    /// An eagle.
    Eagle,
    /// A fish.
    Fish,
    /// A lion.
    Lion,
    /// An owl.
    Owl,
    /// A stag.
    Stag,
    /// A swan.
    Swan,
    /// A wolf.
    Wolf,
    /// An anchor.
    Anchor,
    /// A bell.
    Bell,
    /// A crescent.
    Crescent,
    /// A crown.
    Crown,
    /// A snowflake.
    Crystal,
    /// A harp.
    Harp,
    /// A heart.
    Heart,
    /// A hunting horn.
    Horn,
    /// A horseshoe.
    Horseshoe,
    /// A key.
    Key,
    /// A mountain.
    Mountain,
    /// A shell.
    Shell,
    /// A ship.
    Ship,
    /// A star.
    Star,
    /// A sun.
    Sun,
    /// A tower.
    Tower,
    /// A wheel.
    Wheel,
}

impl Charge {
    /// Its name here, which its silhouette has in a drawing too.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Acorn => "acorn",
            Self::Clover => "clover",
            Self::Grapes => "grapes",
            Self::Lily => "lily",
            Self::OakLeaf => "oakLeaf",
            Self::Rose => "rose",
            Self::Thistle => "thistle",
            Self::Tree => "tree",
            Self::Tulip => "tulip",
            Self::Wheat => "wheat",
            Self::Bee => "bee",
            Self::Eagle => "eagle",
            Self::Fish => "fish",
            Self::Lion => "lion",
            Self::Owl => "owl",
            Self::Stag => "stag",
            Self::Swan => "swan",
            Self::Wolf => "wolf",
            Self::Anchor => "anchor",
            Self::Bell => "bell",
            Self::Crescent => "crescent",
            Self::Crown => "crown",
            Self::Crystal => "crystal",
            Self::Harp => "harp",
            Self::Heart => "heart",
            Self::Horn => "horn",
            Self::Horseshoe => "horseshoe",
            Self::Key => "key",
            Self::Mountain => "mountain",
            Self::Shell => "shell",
            Self::Ship => "ship",
            Self::Star => "star",
            Self::Sun => "sun",
            Self::Tower => "tower",
            Self::Wheel => "wheel",
        }
    }
}

/// How many charges there are.
const COUNT: usize = PLANTS.len() + BEASTS.len() + THINGS.len();

/// The silhouettes. Their order counts: with another one, each name would have other arms.
const PATHS: [(Charge, &str); COUNT] = {
    let mut all = [(Charge::Acorn, ""); COUNT];
    let mut at = 0;
    while at < COUNT {
        all[at] = if at < PLANTS.len() {
            PLANTS[at]
        } else if at < PLANTS.len() + BEASTS.len() {
            BEASTS[at - PLANTS.len()]
        } else {
            THINGS[at - PLANTS.len() - BEASTS.len()]
        };
        at += 1;
    }
    all
};

/// All charges.
pub const CHARGES: [Charge; COUNT] = {
    let mut all = [Charge::Acorn; COUNT];
    let mut at = 0;
    while at < COUNT {
        all[at] = PATHS[at].0;
        at += 1;
    }
    all
};

/// The silhouette of a charge, as a path in a square of 100.
#[must_use]
pub fn path_of(charge: Charge) -> &'static str {
    PATHS
        .iter()
        .find(|(one, _)| *one == charge)
        .map_or("", |(_, path)| path)
}

/// What a coat of arms is called among others of the same name: by its charge. It is English, to be said in the
/// person's language.
#[must_use]
pub const fn name_of(arms: &Arms) -> &'static str {
    match arms.charge {
        Charge::Acorn => english!("Acorn"),
        Charge::Clover => english!("Clover"),
        Charge::Grapes => english!("Grapes"),
        Charge::Lily => english!("Fleur-de-lis"),
        Charge::OakLeaf => english!("Oak leaf"),
        Charge::Rose => english!("Rose"),
        Charge::Thistle => english!("Thistle"),
        Charge::Tree => english!("Tree"),
        Charge::Tulip => english!("Tulip"),
        Charge::Wheat => english!("Wheat"),
        Charge::Bee => english!("Bee"),
        Charge::Eagle => english!("Eagle"),
        Charge::Fish => english!("Fish"),
        Charge::Lion => english!("Lion"),
        Charge::Owl => english!("Owl"),
        Charge::Stag => english!("Stag"),
        Charge::Swan => english!("Swan"),
        Charge::Wolf => english!("Wolf"),
        Charge::Anchor => english!("Anchor"),
        Charge::Bell => english!("Bell"),
        Charge::Crescent => english!("Crescent"),
        Charge::Crown => english!("Crown"),
        Charge::Crystal => english!("Snowflake"),
        Charge::Harp => english!("Harp"),
        Charge::Heart => english!("Heart"),
        Charge::Horn => english!("Hunting horn"),
        Charge::Horseshoe => english!("Horseshoe"),
        Charge::Key => english!("Key"),
        Charge::Mountain => english!("Mountain"),
        Charge::Shell => english!("Shell"),
        Charge::Ship => english!("Ship"),
        Charge::Star => english!("Star"),
        Charge::Sun => english!("Sun"),
        Charge::Tower => english!("Tower"),
        Charge::Wheel => english!("Wheel"),
    }
}

/// The charges that are clear when they are small, as on a band.
pub const PLAIN: [Charge; 20] = [
    Charge::Acorn,
    Charge::Anchor,
    Charge::Bee,
    Charge::Bell,
    Charge::Clover,
    Charge::Crescent,
    Charge::Crown,
    Charge::Crystal,
    Charge::Fish,
    Charge::Heart,
    Charge::Horseshoe,
    Charge::Key,
    Charge::Lily,
    Charge::OakLeaf,
    Charge::Rose,
    Charge::Shell,
    Charge::Star,
    Charge::Tulip,
    Charge::Wheat,
    Charge::Wheel,
];

/// The charges that look larger or smaller than the others in the same square, and what makes them alike.
const SIZES: [(Charge, f64); 16] = [
    (Charge::Heart, 0.82),
    (Charge::Rose, 0.9),
    (Charge::Wheel, 0.9),
    (Charge::Crescent, 0.9),
    (Charge::Owl, 0.92),
    (Charge::Horseshoe, 0.92),
    (Charge::Clover, 0.94),
    (Charge::Star, 1.04),
    (Charge::Tulip, 1.04),
    (Charge::Bee, 1.04),
    (Charge::Sun, 1.06),
    (Charge::Thistle, 1.06),
    (Charge::Stag, 1.08),
    (Charge::OakLeaf, 1.08),
    (Charge::Wheat, 1.12),
    (Charge::Key, 1.12),
];

/// How large a charge is drawn, for all of them to look alike: 1 for most.
#[must_use]
pub fn size_of(charge: Charge) -> f64 {
    SIZES
        .iter()
        .find(|(one, _)| *one == charge)
        .map_or(1.0, |(_, size)| *size)
}
