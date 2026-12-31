//! Ornaments by chance: flowers, stars and tiles, in rings of a few inks round their middle. They are the same from
//! all four sides, and in a mirror.

use super::creature::Dyes;
use super::pad::{Ink, Pad, pad_of};
use crate::making::chance::Dice;
use crate::making::js::larger;
use crate::making::math;
use glint_model::num::saturating_usize;
use std::f64::consts::PI;

const SIDE: f64 = 16.0;

/// How far it is from the middle to the edge of the last cell that isn't kept for the outline.
const REACH: f64 = SIDE / 2.0 - 1.0;

/// The inks of each ring from the middle on: what its petals are painted in, and what is between them.
fn rings_of(chance: &mut Dice, dyes: &Dyes, petals: f64) -> Vec<(Ink, Ink)> {
    let Dyes { skin, mark, spark, .. } = dyes;
    let mut all: Vec<&Ink> = Vec::new();
    for ink in [skin, mark, spark] {
        if !all.contains(&ink) {
            all.push(ink);
        }
    }
    let mut rings: Vec<(Ink, Ink)> = vec![(spark.clone(), spark.clone())];
    let mut last = spark.clone();
    for ring in 1..4 {
        let others: Vec<&Ink> = all.iter().copied().filter(|ink| **ink != last).collect();
        let mixed = chance.mixed(&others);
        let petal = mixed.first().map_or_else(|| last.clone(), |ink| (*ink).clone());
        let between = mixed.get(1).map_or_else(|| petal.clone(), |ink| (*ink).clone());
        // Only the last ring is long enough for twelve petals.
        let has_petals = chance.does(0.6) && (petals < 12.0 || ring == 3);
        rings.push((petal.clone(), if has_petals { between } else { petal.clone() }));
        last = petal;
    }
    rings
}

/// An ornament without its outline.
pub fn ornament(chance: &mut Dice, dyes: &Dyes) -> Pad {
    let petals = chance.one(&[4.0, 4.0, 8.0, 8.0, 12.0]);
    let rings = rings_of(chance, dyes, petals);
    let bounds = [
        chance.between(0.17, 0.28),
        chance.between(0.36, 0.52),
        chance.between(0.6, 0.78),
    ];
    let is_straight = chance.does(0.5);
    let deep = chance.between(0.05, 0.22);
    // How far the ornament goes at a turn, and whether a petal is there: 1 in the middle of one, and -1 between two.
    let petal_at = |turn: f64| math::cos(petals * turn) * if is_straight { 1.0 } else { -1.0 };
    let rim_at = |turn: f64| 1.0 - deep + deep * petal_at(turn);
    let turns = (0..46).map(|degrees| (f64::from(degrees) * PI) / 180.0);
    let widest = turns
        .map(|turn| rim_at(turn) * math::cos(turn))
        .fold(f64::NEG_INFINITY, larger);
    pad_of(saturating_usize(SIDE), |x, y| {
        let aside = [x, y].map(|at| (at + 0.5 - SIDE / 2.0).abs());
        let (near, far) = (aside[0].min(aside[1]), aside[0].max(aside[1]));
        let turn = math::atan2(near, far);
        let out = math::hypot2(near, far) / REACH;
        if out * widest > rim_at(turn) {
            return None;
        }
        let (petal, between) = rings.get(bounds.iter().filter(|bound| out > **bound).count())?;
        Some(if petal_at(turn) > 0.0 { petal } else { between }.clone())
    })
}
