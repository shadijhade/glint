//! Chance that can be had again: the same seed gives the same numbers, and so the same theme.

use super::js::to_uint32;
use super::math;
use glint_model::num::{nearest_f64, saturating_usize};
use std::hash::{BuildHasher, Hasher};

/// 2 to the power of 32.
const ALL: f64 = 4_294_967_296.0;

/// Throws dice, one after another.
#[derive(Debug, Clone)]
pub struct Dice {
    state: u32,
}

/// The dice that the number `seed` begins.
#[must_use]
pub fn dice(seed: f64) -> Dice {
    Dice {
        state: to_uint32(seed) ^ 0x9e37_79b9,
    }
}

/// The dice that a text begins.
#[must_use]
pub fn dice_of(seed: &str) -> Dice {
    Dice { state: hash_of(seed) }
}

impl Dice {
    /// A number from 0 up to 1.
    #[expect(
        clippy::should_implement_trait,
        reason = "the next throw, and no item of an iterator"
    )]
    pub fn next(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let state = self.state;
        let mut mixed = (state ^ (state >> 15)).wrapping_mul(state | 1);
        mixed ^= mixed.wrapping_add((mixed ^ (mixed >> 7)).wrapping_mul(mixed | 0x3d));
        f64::from(mixed ^ (mixed >> 14)) / ALL
    }

    /// A number between these two.
    pub fn between(&mut self, least: f64, most: f64) -> f64 {
        least + self.next() * (most - least)
    }

    /// A whole number from `least` to `most`, with both of them.
    pub fn whole(&mut self, least: f64, most: f64) -> f64 {
        least + (self.next() * (most - least + 1.0)).floor()
    }

    /// The place of one of `count` things: from 0 up to `count`. One throw, also for a single thing.
    pub fn place(&mut self, count: usize) -> usize {
        saturating_usize(self.whole(0.0, nearest_f64(count) - 1.0))
    }

    /// One of `all`, which has at least one.
    ///
    /// # Panics
    ///
    /// Never: a list without anything in it doesn't compile.
    pub fn one<Of: Copy, const COUNT: usize>(&mut self, all: &[Of; COUNT]) -> Of {
        const { assert!(COUNT > 0, "one of nothing") };
        all[self.place(COUNT).min(COUNT - 1)]
    }

    /// One of `all`, unless there is none. It is a throw even then.
    pub fn one_of<'all, Of>(&mut self, all: &'all [Of]) -> Option<&'all Of> {
        all.get(self.place(all.len()))
    }

    /// Whether something happens that does so often: 0.25 is once in four times.
    pub fn does(&mut self, often: f64) -> bool {
        self.next() < often
    }

    /// `all` in another order.
    pub fn mixed<Of: Clone>(&mut self, all: &[Of]) -> Vec<Of> {
        let mut left = all.to_vec();
        for at in (1..left.len()).rev() {
            let other = self.place(at + 1);
            left.swap(at, other);
        }
        left
    }

    /// Around 0 and seldom far from it: two of three times nearer than 1.
    pub fn bell(&mut self) -> f64 {
        let far = (-2.0 * math::ln(1.0 - self.next())).sqrt();
        far * math::cos(2.0 * std::f64::consts::PI * self.next())
    }
}

/// A number that stands for `text`.
#[must_use]
pub fn hash_of(text: &str) -> u32 {
    text.chars().fold(0x811c_9dc5, |hash: u32, letter| {
        (hash ^ u32::from(letter)).wrapping_mul(0x0100_0193)
    })
}

/// A seed that nobody has had yet.
#[must_use]
pub fn new_seed() -> f64 {
    #[cfg(test)]
    if let Some(seed) = tests::next_seed() {
        return seed;
    }
    // Each of these begins with keys that the system made up for it.
    let chance = std::collections::hash_map::RandomState::new().build_hasher().finish();
    f64::from(u32::try_from(chance >> 32).unwrap_or(0))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::Cell;

    thread_local! {
        /// The seed that comes next, where a test has them count up.
        static SEEDS: Cell<Option<f64>> = const { Cell::new(None) };
    }

    /// From now on the seeds of this thread are `first`, the number after it, and so on.
    pub(crate) fn seeds_from(first: f64) {
        SEEDS.set(Some(first));
    }

    pub(super) fn next_seed() -> Option<f64> {
        let seed = SEEDS.get();
        SEEDS.set(seed.map(|seed| seed + 1.0));
        seed
    }

    #[test]
    fn the_same_seed_gives_what_it_gave_in_the_script() {
        let mut throws = dice(7.0);
        let first: Vec<f64> = (0..4).map(|_| throws.next()).collect();
        assert_eq!(
            first,
            [
                0.982_394_376_769_661_9,
                0.334_125_763_969_495_9,
                0.689_253_254_560_753_7,
                0.126_511_417_096_480_73
            ]
        );
        let mut named = dice_of("Zoë Müller");
        assert_eq!(
            (hash_of("Zoë Müller"), named.whole(1.0, 6.0), named.next()),
            (370_004_003, 2.0, 0.402_282_564_435_154_2)
        );
        let mut throws = dice(4_294_967_303.5);
        assert_eq!(throws.next(), 0.982_394_376_769_661_9);
        let mut throws = dice(-3.0);
        assert_eq!(
            (
                throws.between(2.0, 4.0),
                throws.does(0.5),
                throws.mixed(&[1, 2, 3, 4, 5]),
                throws.bell()
            ),
            (
                2.028_756_342_362_612_5,
                true,
                vec![2, 1, 3, 5, 4],
                -1.823_571_145_347_786_5
            )
        );
        assert_eq!(
            (throws.one(&["a", "b", "c"]), throws.one_of::<u8>(&[]), throws.place(1)),
            ("a", None, 0)
        );
    }
}
