//! What a coat of arms is: a shield of some shape, how its field is divided, and what lies on it.

use super::charges::Charge;
use super::fields::{Edge, Ordinary, Parted, Varied};
use super::shields::{Place, Shape};
use super::tinctures::{Colour, Metal, Shades, Tincture};

/// The field of a shield: one tincture, or two and how they lie beside each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The tincture of the field, or the first of two.
    pub tincture: Tincture,
    /// The second one.
    pub second: Option<Tincture>,
    /// How the two divide the field.
    pub parted: Option<Parted>,
    /// How the field goes from the one to the other again and again.
    pub varied: Option<Varied>,
}

/// A band, a cross or a border on the field.
#[derive(Debug, Clone, PartialEq)]
pub struct Band {
    /// Which of them it is.
    pub kind: Ordinary,
    /// Its tincture.
    pub tincture: Tincture,
    /// Whether it is wide enough for charges on it.
    pub is_wide: bool,
}

/// Charges of one kind on a shield.
#[derive(Debug, Clone, PartialEq)]
pub struct Laid {
    /// What they are.
    pub charge: Charge,
    /// Where they lie.
    pub places: Vec<Place>,
    /// Their tincture.
    pub tincture: Tincture,
    /// What is under them.
    pub on: Vec<Tincture>,
    /// Whether they change with the field: on each part of it they have the tincture of the other one.
    pub is_countered: Option<bool>,
}

/// A coat of arms.
#[derive(Debug, Clone, PartialEq)]
pub struct Arms {
    /// The name that they belong to, without capitals and marks on its letters.
    pub name: String,
    /// Which of the arms for this name they are: 0 for the first.
    pub nth: usize,
    /// The shape of the shield.
    pub shape: Shape,
    /// What the lines of the field look like.
    pub edge: Edge,
    /// The field of the shield.
    pub field: Field,
    /// What lies on the field, if anything does.
    pub ordinary: Option<Band>,
    /// The charge that the house is known by.
    pub charge: Charge,
    /// All charges on the shield, kind by kind.
    pub charges: Vec<Laid>,
    /// The metal of the house.
    pub metal: Metal,
    /// The colours beside the metal: one for most houses, or two.
    pub colours: (Colour, Option<Colour>),
    /// The colors that the tinctures have in this house.
    pub shades: Shades,
}
