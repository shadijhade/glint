//! Coats of arms for names, by the rules of heraldry: the same name always has the same ones. From each of them comes a
//! theme for the whole window.

pub mod banner;
pub mod beasts;
pub mod behind;
pub mod blazon;
pub mod charges;
pub mod colors;
pub mod draw;
pub mod fields;
pub mod manners;
pub mod plans;
pub mod plants;
pub mod room;
pub mod shields;
#[cfg(test)]
mod tests;
pub mod things;
pub mod tinctures;
pub mod window;

use crate::making::chance::dice_of;
use crate::making::letters::{apart_by_meaning, is_mark, spaced};
use charges::{CHARGES, Charge, PLAIN};
use fields::Edge;
use plans::{ACROSS, DECK, House, Layout, PlanName, WITH_CHIEF, WITH_OTHER, WITH_SMALL};
use shields::{SHAPES, STRAIGHT};
use tinctures::{COLOURS, Colour, METALS, Tincture, shades_of};

pub use banner::banner_of;
pub use behind::strewn_of;
pub use blazon::Arms;
pub use charges::name_of;
pub use draw::{charge_of, shield_of};
pub use window::theme_of;

/// How often the field has the colour, and what lies on it the metal.
const COLOURED: f64 = 0.66;

/// How often the lines of a house go with its charge. Else they are straight.
const LINED: f64 = 0.4;

/// The lines that go with a charge.
const EDGES: [(Charge, Edge); 19] = [
    (Charge::Anchor, Edge::Wavy),
    (Charge::Bee, Edge::Wavy),
    (Charge::Fish, Edge::Wavy),
    (Charge::Harp, Edge::Wavy),
    (Charge::Shell, Edge::Wavy),
    (Charge::Ship, Edge::Wavy),
    (Charge::Swan, Edge::Wavy),
    (Charge::Bell, Edge::Embattled),
    (Charge::Crown, Edge::Embattled),
    (Charge::Horseshoe, Edge::Embattled),
    (Charge::Key, Edge::Embattled),
    (Charge::Lion, Edge::Embattled),
    (Charge::Tower, Edge::Embattled),
    (Charge::Crystal, Edge::Indented),
    (Charge::Eagle, Edge::Indented),
    (Charge::Mountain, Edge::Indented),
    (Charge::Sun, Edge::Indented),
    (Charge::Wheat, Edge::Indented),
    (Charge::Wolf, Edge::Indented),
];

/// A name without capitals, marks on its letters and blanks around it.
#[must_use]
pub fn fold_of(name: &str) -> String {
    let unmarked: String = apart_by_meaning(name)
        .chars()
        .filter(|letter| !is_mark(*letter))
        .collect();
    spaced(&unmarked.to_lowercase())
}

/// The charge for the last of `plans`. Each of them takes the first in the `row` that is clear in its size, and puts it
/// at the end. So it is long before one comes again.
fn charge_for(plans: &[PlanName], mut row: Vec<Charge>) -> Charge {
    let mut charge = row.first().copied().unwrap_or(CHARGES[0]);
    for plan in plans {
        let at = if WITH_SMALL.contains(plan) {
            let clear = row.iter().position(|one| PLAIN.contains(one));
            clear.unwrap_or_else(|| row.len().saturating_sub(1))
        } else {
            0
        };
        if at < row.len() {
            charge = row.remove(at);
        }
        row.push(charge);
    }
    charge
}

/// The arms of a name, however it is written. `nth` gives further ones for the same name. A script's `armsOf(name)`
/// has 0 for that: the first.
#[must_use]
pub fn arms_of(name: &str, nth: usize) -> Arms {
    let folded = fold_of(name);
    // One after another, the arms of a name have other colours, plans, shapes and charges.
    let mut first = dice_of(&folded);
    let colour = first.mixed(&COLOURS)[nth % COLOURS.len()];
    let turned = first.mixed(&SHAPES)[nth % SHAPES.len()];
    let deck = first.mixed(&DECK);
    let plans: Vec<PlanName> = (0..=nth).map(|at| deck[at % deck.len()]).collect();
    let plan = deck[nth % deck.len()];
    let charge = charge_for(&plans, first.mixed(&CHARGES));
    // The rest is chosen anew each time.
    let mut throws = dice_of(&format!("{folded} {nth}"));
    let shades = shades_of(&mut throws);
    let metal = throws.one(&METALS);
    let others: Vec<Colour> = COLOURS.iter().copied().filter(|one| *one != colour).collect();
    let other = throws.one_of(&others).copied().unwrap_or(colour);
    let (ground, figure): (Tincture, Tincture) = if throws.does(COLOURED) {
        (colour.into(), metal.into())
    } else {
        (metal.into(), colour.into())
    };
    let shape = if WITH_CHIEF.contains(&plan) && !STRAIGHT.contains(&turned) {
        throws.one(&STRAIGHT)
    } else {
        turned
    };
    let lined = !ACROSS.contains(&plan) && throws.does(LINED);
    let own = EDGES.iter().find(|(one, _)| lined && *one == charge);
    let edge = own.map_or(Edge::Straight, |(_, edge)| *edge);
    let mut house = House {
        throws,
        shield: shape.shield(),
        edge,
        charge,
        metal,
        colour,
        other,
        ground,
        figure,
    };
    let Layout {
        field,
        ordinary,
        charges,
    } = plan.lay(&mut house);
    Arms {
        name: folded,
        nth,
        shape,
        edge,
        field,
        ordinary,
        charge,
        charges,
        metal,
        colours: (colour, WITH_OTHER.contains(&plan).then_some(other)),
        shades,
    }
}
