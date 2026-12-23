//! The dice a theme is thrown with: the same throws from the same seed, on every machine and in every Glint to come.

use crate::num::nearest_f64;

/// How far the state of the dice moves with each throw (splitmix64's own number, the golden ratio's bits).
const STEP: u64 = 0x9e37_79b9_7f4a_7c15;

/// Dice that throw what their seed says: splitmix64, which is small and never repeats itself in any run that matters.
#[derive(Debug, Clone)]
pub(super) struct Dice(u64);

impl Dice {
    /// Dice that begin at `seed`.
    pub(super) const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Other dice, for what `about` names. What they throw has nothing to do with how often these are thrown, so a line
    /// more in one table leaves what is thrown for the others as it was.
    pub(super) fn about(&self, about: &str) -> Self {
        Self(mixed(self.0 ^ seed_of(about)))
    }

    /// The next number.
    fn number(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(STEP);
        mixed(self.0)
    }

    /// A share from 0 up to 1, and never all of it.
    pub(super) fn share(&mut self) -> f64 {
        const FINEST: u32 = 1 << 31;
        nearest_f64(self.number() >> 33) / f64::from(FINEST)
    }

    /// A number between `least` and `most`.
    pub(super) fn between(&mut self, least: f64, most: f64) -> f64 {
        least + (most - least) * self.share()
    }

    /// Whether something comes up that does so in `percent` of all throws.
    pub(super) fn chance(&mut self, percent: u8) -> bool {
        self.share() * 100. < f64::from(percent)
    }

    /// One of `all`, each as likely as the others. None where there are none.
    pub(super) fn pick<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        self.weighed(all, |_, _| 1.)
    }

    /// One of `all`, the first the likeliest and the last the least: a table begins with what is most like itself.
    pub(super) fn early<'a, T>(&mut self, all: &'a [T]) -> Option<&'a T> {
        self.best(all, |_| 0)
    }

    /// One of those of `all` that have the most `merit`, the first of them the likeliest.
    pub(super) fn best<'a, T>(&mut self, all: &'a [T], merit: impl Fn(&T) -> usize) -> Option<&'a T> {
        let most = all.iter().map(&merit).max()?;
        self.weighed(all, |at, one| {
            if merit(one) == most {
                1. / (1. + 0.4 * nearest_f64(at))
            } else {
                0.
            }
        })
    }

    /// One of `all`, each as likely as `weight` says of its place and of itself. None where none weighs anything.
    pub(super) fn weighed<'a, T>(&mut self, all: &'a [T], weight: impl Fn(usize, &T) -> f64) -> Option<&'a T> {
        let weights: Vec<f64> = all
            .iter()
            .enumerate()
            .map(|(at, one)| weight(at, one).max(0.))
            .collect();
        let mut left = self.share() * weights.iter().sum::<f64>();
        let at = weights.iter().position(|weight| {
            left -= weight;
            left < 0.
        });
        at.and_then(|at| all.get(at))
    }
}

/// `bits` with each of them moved by all the others.
const fn mixed(bits: u64) -> u64 {
    let bits = (bits ^ (bits >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let bits = (bits ^ (bits >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    bits ^ (bits >> 31)
}

/// The seed a text is, so that a word nobody knows has a look of its own (FNV-1a).
pub(super) fn seed_of(text: &str) -> u64 {
    let start = 0xcbf2_9ce4_8422_2325_u64;
    text.bytes().fold(start, |seed, byte| {
        (seed ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dice_throw_what_splitmix64_says() {
        let mut dice = Dice::new(1_234_567);
        let thrown = [0; 5].map(|_| dice.number());
        // The numbers that its author published for this seed.
        let published = [
            6_457_827_717_110_365_317,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
            4_593_380_528_125_082_431,
            16_408_922_859_458_223_821,
        ];
        assert_eq!(thrown, published);
    }

    #[test]
    fn a_text_is_the_seed_that_fnv_says() {
        assert_eq!(seed_of(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(seed_of("a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(seed_of("foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn what_is_thrown_first_comes_up_the_most() {
        let mut dice = Dice::new(3);
        let mut times = [0; 4];
        for _ in 0..4000 {
            times[*dice.early(&[0, 1, 2, 3]).unwrap()] += 1;
        }
        assert!(
            times.is_sorted_by(|one, next| one > next) && times[3] > 400,
            "{times:?}"
        );
        // Only the ones that have the most of what is wished.
        let even = |number: &usize| usize::from(number.is_multiple_of(2));
        assert!((0..200).all(|_| dice.best(&[1, 2, 3, 4], even).unwrap().is_multiple_of(2)));
    }

    #[test]
    fn a_chance_is_as_large_as_it_says() {
        let mut dice = Dice::new(8);
        assert!((0..500).all(|_| dice.chance(100) && !dice.chance(0)));
        let times = (0..10_000).filter(|_| dice.chance(30)).count();
        assert!((2800..3200).contains(&times), "{times}");
        assert!((0..500).all(|_| (3. ..5.).contains(&dice.between(3., 5.))));
    }

    #[test]
    fn nothing_comes_of_nothing() {
        let mut dice = Dice::new(1);
        assert_eq!(dice.pick::<u8>(&[]), None);
        assert_eq!(dice.best(&[] as &[u8], |_| 1), None);
        assert_eq!(dice.weighed(&[1, 2], |_, _| 0.), None);
        assert_eq!(dice.weighed(&[1, 2], |_, _| -1.), None);
    }

    #[test]
    fn dice_about_one_thing_know_nothing_of_the_others() {
        let mut dice = Dice::new(5);
        let before = dice.about("shapes").number();
        assert_ne!(before, dice.about("files").number());
        dice.number();
        // Others, once they have been thrown.
        assert_ne!(before, dice.about("shapes").number());
        assert_eq!(before, Dice::new(5).about("shapes").number());
    }
}
