//! How much two looks are alike, by their colors and by all that can be chosen besides.

use super::bud::{Look, look_of};
use super::options::{BESIDE, number_of, value_of};
use crate::making::color::{distance, middle};
use crate::making::js;
use crate::making::modes::{of, sides_of};
use crate::making::options::{option, options};
use crate::making::theme::{Seen, Theme};
use glint_model::num::nearest_f64;

/// How much each color and each option counts when two looks are compared. All other options count as `OTHERS`.
const COLORS: [(&str, f64); 9] = [
    ("window", 5.0),
    ("sheet", 5.0),
    ("accent", 5.0),
    ("text", 2.0),
    ("folder", 2.0),
    ("sidebar", 1.5),
    ("head", 1.0),
    ("toolbar", 1.0),
    ("selection", 1.0),
];
const WEIGHTS: [(&str, f64); 10] = [
    ("scene", 3.0),
    ("icons", 3.0),
    ("pattern", 2.0),
    ("sheet", 2.0),
    ("corners", 2.0),
    ("head", 2.0),
    ("tabs", 2.0),
    ("sidebar", 2.0),
    ("font", 1.5),
    ("headFont", 1.5),
];
const OTHERS: f64 = 0.7;

/// How much two looks are alike, from 0 to 1.
#[must_use]
pub fn likeness(one: &Theme, other: &Theme, seen: &dyn Fn(&Theme, bool) -> Seen) -> f64 {
    alike(&look_of(one, seen), &look_of(other, seen))
}

/// The same for two looks whose colors are known already.
#[must_use]
pub fn alike(one: &Look, other: &Look) -> f64 {
    let (sides, others) = (sides_of(&one.theme), sides_of(&other.theme));
    let mut pairs: Vec<(bool, bool)> = sides
        .iter()
        .filter(|side| others.contains(side))
        .map(|side| (*side, *side))
        .collect();
    if pairs.is_empty() {
        pairs.extend(sides.first().copied().zip(others.first().copied()));
    }
    let colors = pairs
        .iter()
        .map(|(side, other_side)| colors_alike(one.on(*side), other.on(*other_side)));
    let all = colors.fold(0.0, |sum, each| sum + each) / nearest_f64(pairs.len());
    0.55 * all + 0.45 * options_alike(&one.theme, &other.theme)
}

fn colors_alike(one: &Seen, other: &Seen) -> f64 {
    let (mut far, mut all) = (0.0, 0.0);
    for (key, weight) in COLORS {
        let by = distance(&middle(of(one, key)), &middle(of(other, key)));
        far += weight * (by / 0.25).min(1.0);
        all += weight;
    }
    1.0 - far / all
}

fn options_alike(one: &Theme, other: &Theme) -> f64 {
    let mut far = 0.0;
    let keys = options().iter().map(|(key, _)| *key).chain(BESIDE.map(|(key, _)| key));
    for key in keys {
        let (first, second) = (value_of(one, key), value_of(other, key));
        if js::same(&first, &second) {
            continue;
        }
        far += if option(key).is_some_and(|option| option.is_level) {
            (number_of(&first) - number_of(&second)).abs() / 100.0
        } else {
            let weight = WEIGHTS.iter().find(|(name, _)| *name == key);
            weight.map_or(OTHERS, |(_, weight)| *weight)
        };
    }
    (1.0 - far / 16.0).max(0.0)
}
