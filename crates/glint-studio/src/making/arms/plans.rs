//! The ways to lay out a shield, as heralds do it: what its field is like, and where the charges lie. In each of them a
//! metal lies on a colour, or a colour on a metal.

use super::blazon::{Band, Field, Laid};
use super::charges::{Charge, PLAIN, size_of};
use super::fields::{Beside, Edge, Ordinary, Parted, Varied, away_from, top_of};
use super::room::{fitted, reach_at};
use super::shields::{Place, Shield, pair};
use super::tinctures::{Colour, Metal, Tincture};
use crate::making::chance::Dice;
use crate::making::drawn::svg::Point;
use std::f64::consts::SQRT_2;

/// What there is to lay out.
#[derive(Debug, Clone)]
pub struct House {
    /// The dice of the house.
    pub throws: Dice,
    /// The shape of its shield.
    pub shield: &'static Shield,
    /// What the lines of its field look like.
    pub edge: Edge,
    /// The charge that it is known by.
    pub charge: Charge,
    /// Its metal.
    pub metal: Metal,
    /// Its colour.
    pub colour: Colour,
    /// Another colour, for the plans with two.
    pub other: Colour,
    /// The tincture of the field and that of what lies on it: a colour and a metal, or the other way round.
    pub ground: Tincture,
    /// The tincture of what lies on the field.
    pub figure: Tincture,
}

/// What a plan makes of a house: its field, what lies on that, and its charges.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// The field of the shield.
    pub field: Field,
    /// What lies on the field, if anything does.
    pub ordinary: Option<Band>,
    /// All charges on the shield, kind by kind.
    pub charges: Vec<Laid>,
}

/// A field of one tincture.
const fn plain(tincture: Tincture) -> Field {
    Field {
        tincture,
        second: None,
        parted: None,
        varied: None,
    }
}

/// A field that is parted in two tinctures.
const fn parted(tincture: Tincture, second: Tincture, parted: Parted) -> Field {
    Field {
        tincture,
        second: Some(second),
        parted: Some(parted),
        varied: None,
    }
}

/// Charges of one kind that keep their tincture all over.
fn laid(charge: Charge, places: Vec<Place>, tincture: Tincture, on: &[Tincture]) -> Laid {
    Laid {
        charge,
        places,
        tincture,
        on: on.to_vec(),
        is_countered: None,
    }
}

/// A plain charge that isn't `charge`.
fn another(throws: &mut Dice, charge: Charge) -> Charge {
    let others: Vec<Charge> = PLAIN.iter().copied().filter(|one| *one != charge).collect();
    throws.one_of(&others).copied().unwrap_or(charge)
}

/// Three places beside each other on a chief.
fn on_chief(shield: &Shield, size: f64) -> [Place; 3] {
    [-56.0, 0.0, 56.0].map(|out| Place {
        at: [100.0 + out, top_of(shield.room()) / 2.0],
        size,
        turn: None,
    })
}

/// Three places on a band, `step` away from each other.
fn in_row(step: f64, place_at: impl Fn(f64) -> (Point, Option<f64>)) -> [Place; 3] {
    [-step, 0.0, step].map(|way| {
        let (at, turn) = place_at(way);
        Place {
            at,
            size: 25.0_f64.min(step / 2.0 - 3.0),
            turn,
        }
    })
}

/// The bands that charges lie on, and where.
fn bands_of(shield: &Shield) -> [(Ordinary, [Place; 3]); 3] {
    let Shield { middle, quarters, .. } = *shield;
    // The last one on a bend lies where there is most room in the lower quarter.
    let along = (quarters[3].at[0] - 100.0) * SQRT_2;
    [
        (
            Ordinary::Fess,
            in_row(60.0_f64.min(reach_at(shield, middle) - 26.0), |way| {
                ([100.0 + way, middle], None)
            }),
        ),
        (
            Ordinary::Pale,
            in_row(62.0_f64.min(middle - 40.0), |way| ([100.0, middle + way], None)),
        ),
        (
            Ordinary::Bend,
            in_row(along, |way| ([100.0 + way / SQRT_2, middle + way / SQRT_2], Some(45.0))),
        ),
    ]
}

/// The bands and crosses that charges lie beside, and where.
fn between_of(shield: &Shield) -> [(Beside, Vec<Place>); 5] {
    let Shield {
        middle, high, quarters, ..
    } = *shield;
    let [_, upper, _, lower] = quarters.map(|place| [place.at[0] - 100.0, place.at[1] - middle]);
    let two = |[out, down]: Point, size: f64| pair(out, middle + down, size);
    let below = |most: f64, size: f64| Place {
        at: [100.0, middle + most.min(high - middle - size - 14.0)],
        size,
        turn: None,
    };
    let [left, right] = two([upper[0] + 3.0, upper[1] - 9.0], 29.0);
    let chevron = vec![left, right, below(68.0, 31.0)];
    let [left, right] = two([42.0_f64.min(upper[0]), -middle / 2.0 - 7.0], 29.0);
    let fess = vec![left, right, below(68.0, 31.0)];
    let bend = [upper, [-lower[0] - 2.0, lower[1] + 2.0]].map(|[x, y]| Place {
        at: [100.0 + x, middle + y],
        size: 29.0,
        turn: None,
    });
    let cross = [
        two([upper[0] + 9.0, upper[1] - 13.0], 25.0),
        two([lower[0] + 10.0, lower[1] + 4.0], 21.0),
    ];
    let [left, right] = two([reach_at(shield, middle) - 21.0, 0.0], 22.0);
    let top = Place {
        at: [100.0, 36.0],
        size: 22.0,
        turn: None,
    };
    let saltire = vec![left, right, top, below(74.0, 22.0)];
    [
        (Beside::Chevron, chevron),
        (Beside::Fess, fess),
        (Beside::Bend, bend.to_vec()),
        (Beside::Cross, cross.concat()),
        (Beside::Saltire, saltire),
    ]
}

/// Half of the size that a charge beside a band has at least.
const SMALL: f64 = 19.0;

/// Places all over a field, beyond its edges too. Each row stands between the places of the last.
fn all_over(shield: &Shield) -> Vec<Place> {
    let (wide, down) = (50.0, 44.0);
    let rows = (shield.high / down).ceil() + 1.0;
    let mut places = Vec::new();
    let mut row = 0_u32;
    while f64::from(row) < rows {
        for nth in 0..5_u32 {
            let aside = if row % 2 == 1 { wide / 2.0 } else { 0.0 };
            places.push(Place {
                at: [f64::from(nth) * wide + aside, 22.0 + f64::from(row) * down],
                size: 15.0,
                turn: None,
            });
        }
        row += 1;
    }
    places
}

/// The name of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlanName {
    /// One charge on a plain field.
    One,
    /// Three charges, two above and one below.
    Three,
    /// A field that is parted in a metal and a colour, and a charge that changes with it.
    Countered,
    /// A field with a point, and three charges that change with it.
    Pointed,
    /// Two colours side by side, and one charge of metal over both.
    Sided,
    /// A charge in each quarter, of two kinds.
    Quartered,
    /// A band with three charges on it.
    Banded,
    /// A band or a cross between charges, of those that leave enough room for them.
    Between,
    /// A chief, one large charge below it and perhaps three small ones on it.
    Chief,
    /// A border round one charge.
    Bordered,
    /// A field of many bars or squares, and a chief of another colour over it.
    Varied,
    /// A field that is strewn with a charge.
    Strewn,
}

/// The plans.
pub const PLANS: [PlanName; 12] = [
    PlanName::One,
    PlanName::Three,
    PlanName::Countered,
    PlanName::Pointed,
    PlanName::Sided,
    PlanName::Quartered,
    PlanName::Banded,
    PlanName::Between,
    PlanName::Chief,
    PlanName::Bordered,
    PlanName::Varied,
    PlanName::Strewn,
];

impl PlanName {
    /// As it is called here.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::One => "one",
            Self::Three => "three",
            Self::Countered => "countered",
            Self::Pointed => "pointed",
            Self::Sided => "sided",
            Self::Quartered => "quartered",
            Self::Banded => "banded",
            Self::Between => "between",
            Self::Chief => "chief",
            Self::Bordered => "bordered",
            Self::Varied => "varied",
            Self::Strewn => "strewn",
        }
    }

    /// Lays out the shield of a house.
    pub fn lay(self, house: &mut House) -> Layout {
        match self {
            Self::One => one(house),
            Self::Three => three(house),
            Self::Countered => countered(house),
            Self::Pointed => pointed(house),
            Self::Sided => sided(house),
            Self::Quartered => quartered(house),
            Self::Banded => banded(house),
            Self::Between => between(house),
            Self::Chief => chief(house),
            Self::Bordered => bordered(house),
            Self::Varied => varied(house),
            Self::Strewn => strewn(house),
        }
    }
}

fn one(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let places = fitted(charge, shield, &[shield.one], None);
    Layout {
        field: plain(ground),
        ordinary: None,
        charges: vec![laid(charge, places, figure, &[ground])],
    }
}

fn three(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let places = fitted(charge, shield, &shield.three, None);
    Layout {
        field: plain(ground),
        ordinary: None,
        charges: vec![laid(charge, places, figure, &[ground])],
    }
}

fn countered(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    // What has a face is lost in quarters.
    let last = if PLAIN.contains(&charge) {
        Parted::Quarterly
    } else {
        Parted::Pale
    };
    let lines = house
        .throws
        .one(&[Parted::Pale, Parted::Pale, Parted::Bend, Parted::Fess, last]);
    let changing = Laid {
        is_countered: Some(true),
        ..laid(
            charge,
            fitted(charge, shield, &[shield.one], None),
            figure,
            &[ground, figure],
        )
    };
    Layout {
        field: parted(ground, figure, lines),
        ordinary: None,
        charges: vec![changing],
    }
}

fn pointed(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let (upper, lower) = (shield.middle - 52.0, shield.middle + 52.0);
    let out = 55.0_f64.min(reach_at(shield, upper) - 29.0);
    let [left, right] = pair(out, upper, 28.0);
    let point = Place {
        at: [100.0, lower],
        size: 32.0,
        turn: None,
    };
    let places = fitted(charge, shield, &[left, right, point], None);
    let changing = Laid {
        is_countered: Some(true),
        ..laid(charge, places, figure, &[ground, figure])
    };
    Layout {
        field: parted(ground, figure, Parted::Chevron),
        ordinary: None,
        charges: vec![changing],
    }
}

fn sided(house: &mut House) -> Layout {
    let (charge, shield, metal) = (house.charge, house.shield, Tincture::from(house.metal));
    let (colour, other) = (Tincture::from(house.colour), Tincture::from(house.other));
    let lines = house.throws.one(&[
        Parted::Pale,
        Parted::Bend,
        Parted::Quarterly,
        Parted::Gyronny,
        Parted::Saltire,
    ]);
    let places = fitted(charge, shield, &[shield.one], None);
    Layout {
        field: parted(colour, other, lines),
        ordinary: None,
        charges: vec![laid(charge, places, metal, &[colour, other])],
    }
}

fn quartered(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let [first, second, third, fourth] = shield.quarters;
    let next = another(&mut house.throws, charge);
    Layout {
        field: parted(ground, figure, Parted::Quarterly),
        ordinary: None,
        charges: vec![
            laid(
                charge,
                fitted(charge, shield, &[first, fourth], None),
                figure,
                &[ground],
            ),
            laid(next, fitted(next, shield, &[second, third], None), ground, &[figure]),
        ],
    }
}

fn banded(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let (kind, places) = house.throws.one(&bands_of(shield));
    Layout {
        field: plain(ground),
        ordinary: Some(Band {
            kind,
            tincture: figure,
            is_wide: true,
        }),
        charges: vec![laid(charge, fitted(charge, shield, &places, None), ground, &[figure])],
    }
}

fn between(house: &mut House) -> Layout {
    let (charge, shield, edge) = (house.charge, house.shield, house.edge);
    let (ground, figure) = (house.ground, house.figure);
    let all = between_of(shield).map(|(kind, places)| {
        let away = |point: Point| away_from(kind, shield.room(), edge, point);
        (kind, fitted(charge, shield, &places, Some(&away)))
    });
    let is_clear = |places: &[Place]| places.iter().all(|place| place.size >= SMALL * size_of(charge));
    let clear: Vec<&(Beside, Vec<Place>)> = all.iter().filter(|(_, places)| is_clear(places)).collect();
    let choice = if clear.is_empty() { all.iter().collect() } else { clear };
    let (kind, places) = house.throws.one_of(&choice).map_or(&all[0], |one| *one).clone();
    Layout {
        field: plain(ground),
        ordinary: Some(Band {
            kind: kind.into(),
            tincture: figure,
            is_wide: false,
        }),
        charges: vec![laid(charge, places, figure, &[ground])],
    }
}

fn chief(house: &mut House) -> Layout {
    let (charge, shield, edge) = (house.charge, house.shield, house.edge);
    let (ground, figure) = (house.ground, house.figure);
    let next = another(&mut house.throws, charge);
    let small = laid(
        next,
        fitted(next, shield, &on_chief(shield, 21.0), None),
        ground,
        &[figure],
    );
    let away = |point: Point| away_from(Beside::Chief, shield.room(), edge, point);
    let places = fitted(charge, shield, &[shield.below], Some(&away));
    let mut charges = vec![laid(charge, places, figure, &[ground])];
    if house.throws.does(0.6) {
        charges.push(small);
    }
    Layout {
        field: plain(ground),
        ordinary: Some(Band {
            kind: Ordinary::Chief,
            tincture: figure,
            is_wide: true,
        }),
        charges,
    }
}

fn bordered(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    let places = fitted(charge, shield, &[shield.one], None)
        .into_iter()
        .map(|place| Place {
            size: place.size * 0.8,
            ..place
        })
        .collect();
    Layout {
        field: plain(ground),
        ordinary: Some(Band {
            kind: Ordinary::Bordure,
            tincture: figure,
            is_wide: false,
        }),
        charges: vec![laid(charge, places, figure, &[ground])],
    }
}

fn varied(house: &mut House) -> Layout {
    let (charge, shield, metal) = (house.charge, house.shield, Tincture::from(house.metal));
    let (colour, other) = (Tincture::from(house.colour), Tincture::from(house.other));
    let rows = house.throws.one(&[
        Varied::Barry,
        Varied::Paly,
        Varied::Bendy,
        Varied::Checky,
        Varied::Lozengy,
    ]);
    let places = fitted(charge, shield, &on_chief(shield, 22.0), None);
    Layout {
        field: Field {
            tincture: metal,
            second: Some(colour),
            parted: None,
            varied: Some(rows),
        },
        ordinary: Some(Band {
            kind: Ordinary::Chief,
            tincture: other,
            is_wide: true,
        }),
        charges: vec![laid(charge, places, metal, &[other])],
    }
}

fn strewn(house: &mut House) -> Layout {
    let (charge, shield, ground, figure) = (house.charge, house.shield, house.ground, house.figure);
    Layout {
        field: plain(ground),
        ordinary: None,
        charges: vec![laid(charge, all_over(shield), figure, &[ground])],
    }
}

/// How often each plan comes among so many.
pub const DECK: [PlanName; 15] = [
    PlanName::One,
    PlanName::One,
    PlanName::Three,
    PlanName::Countered,
    PlanName::Countered,
    PlanName::Pointed,
    PlanName::Sided,
    PlanName::Quartered,
    PlanName::Banded,
    PlanName::Between,
    PlanName::Between,
    PlanName::Chief,
    PlanName::Bordered,
    PlanName::Varied,
    PlanName::Strewn,
];

/// The plans whose charges are small.
pub const WITH_SMALL: [PlanName; 6] = [
    PlanName::Three,
    PlanName::Pointed,
    PlanName::Banded,
    PlanName::Between,
    PlanName::Varied,
    PlanName::Strewn,
];

/// The plans with a chief, for which a shield has to be straight at its top.
pub const WITH_CHIEF: [PlanName; 2] = [PlanName::Chief, PlanName::Varied];

/// The plans with two colours.
pub const WITH_OTHER: [PlanName; 2] = [PlanName::Sided, PlanName::Varied];

/// The plans whose large charge lies across the lines of the field. It is clear only where these are straight.
pub const ACROSS: [PlanName; 2] = [PlanName::Sided, PlanName::Countered];
