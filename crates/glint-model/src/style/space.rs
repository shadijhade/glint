//! The colors between two colors: what a fill has on its way from one to the next.

use super::make::oklch::Oklch;
use super::{Color, choice};
use crate::english;
use crate::num::saturating_u8;
use serde::{Deserialize, Serialize};

choice! {
    /// What the colors between two colors of a fill are.
    ColorSpace {
        /// Red, green and blue each on its own, as screens mix them and as every fill of two colors always did.
        // For translators: a way to blend two colors: the plain one that screens use.
        Srgb "srgb" english!("As screens mix"),
        /// As the eye mixes them: no step on the way is darker or grayer than the ones beside it.
        // For translators: a way to blend two colors: evenly to the eye, with no dull middle.
        Oklab "oklab" english!("As the eye mixes"),
        /// Round the wheel of colors, through the hues that lie between the two.
        // For translators: a way to blend two colors: through the colors of the rainbow that lie between them.
        Oklch "oklch" english!("Through the hues"),
    } default Srgb
}

/// The chroma below which a color has no hue to speak of: a gray goes to a color in that color's hue, and not through
/// whatever hue its own rounding left it.
const GRAY: f64 = 0.004;

impl ColorSpace {
    /// The one called `name` in a file.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|space| space.slot() == name)
    }

    /// `color` as the three numbers that are mixed in it.
    pub(super) fn parts(self, color: Color) -> [f64; 3] {
        match self {
            Self::Srgb => color.0.map(|part| f64::from(part) / 255.),
            Self::Oklab => Oklch::of(color).lab(),
            Self::Oklch => {
                let own = Oklch::of(color);
                [own.light, own.chroma, own.hue]
            }
        }
    }

    /// The color that has these three numbers in it, or the nearest that a screen has.
    pub(super) fn color(self, parts: [f64; 3]) -> Color {
        match self {
            Self::Srgb => Color(parts.map(|part| saturating_u8((part.clamp(0., 1.) * 255.).round()))),
            Self::Oklab => Oklch::of_lab(parts).color(),
            Self::Oklch => {
                let [light, chroma, hue] = parts;
                Oklch::new(light, chroma.max(0.), hue.rem_euclid(360.)).color()
            }
        }
    }

    /// The three numbers `share` (0 to 1) of the way from `from` to `to`.
    pub(super) fn between(self, from: [f64; 3], to: [f64; 3], share: f64) -> [f64; 3] {
        let ([first, second, third], [first_to, second_to, third_to]) = (from, to);
        let part = |from: f64, to: f64| from + (to - from) * share;
        match self {
            Self::Srgb | Self::Oklab => [part(first, first_to), part(second, second_to), part(third, third_to)],
            Self::Oklch => {
                // A gray has the hue of the color it goes to; two colors go the short way round.
                let hue = match (second < GRAY, second_to < GRAY) {
                    (true, _) => third_to,
                    (false, true) => third,
                    (false, false) => third + ((third_to - third + 180.).rem_euclid(360.) - 180.) * share,
                };
                [part(first, first_to), part(second, second_to), hue.rem_euclid(360.)]
            }
        }
    }

    /// The color `share` (0 to 1) of the way from `from` to `to`.
    #[must_use]
    pub fn mix(self, from: Color, to: Color, share: f64) -> Color {
        let share = if share.is_nan() { 0. } else { share.clamp(0., 1.) };
        match self {
            // What a fill of two colors always was, to the last digit.
            Self::Srgb => from.toward(to, share),
            Self::Oklab | Self::Oklch => {
                if share <= 0. {
                    return from;
                }
                if share >= 1. {
                    return to;
                }
                self.color(self.between(self.parts(from), self.parts(to), share))
            }
        }
    }

    /// The space that several colors are mixed in at once, each with a weight: round the wheel there is no middle of
    /// three hues, so those are mixed as the eye does.
    pub(super) const fn for_many(self) -> Self {
        match self {
            Self::Srgb => Self::Srgb,
            Self::Oklab | Self::Oklch => Self::Oklab,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(text: &str) -> Color {
        Color::parse(text).unwrap()
    }

    #[test]
    fn the_ends_of_a_way_are_the_colors_themselves() {
        let (from, to) = (color("#1b1030"), color("#ff4d8d"));
        for space in ColorSpace::ALL {
            assert_eq!(space.mix(from, to, 0.), from, "{space:?}");
            assert_eq!(space.mix(from, to, 1.), to, "{space:?}");
            assert_eq!(space.mix(from, to, -3.), from, "{space:?}");
            assert_eq!(space.mix(from, to, f64::NAN), from, "{space:?}");
            assert_eq!(space.mix(from, from, 0.4), from, "{space:?}");
            assert_eq!(space.color(space.parts(to)), to, "{space:?}");
        }
    }

    #[test]
    fn screens_mix_as_a_fill_of_two_colors_always_did() {
        let (from, to) = (color("#204060"), color("#e0c010"));
        for step in 0..=20_u8 {
            let share = f64::from(step) / 20.;
            assert_eq!(ColorSpace::Srgb.mix(from, to, share), from.toward(to, share));
        }
    }

    #[test]
    fn the_eye_mixes_blue_and_yellow_without_a_gray_between() {
        let (blue, yellow) = (color("#0000ff"), color("#ffff00"));
        let plain = Oklch::of(ColorSpace::Srgb.mix(blue, yellow, 0.5));
        let even = Oklch::of(ColorSpace::Oklab.mix(blue, yellow, 0.5));
        let round = Oklch::of(ColorSpace::Oklch.mix(blue, yellow, 0.5));
        assert!(plain.chroma < 0.02, "screens meet in gray: {plain:?}");
        assert!(even.light > plain.light, "{even:?}");
        assert!(round.chroma > 0.1, "the wheel keeps its color: {round:?}");
    }

    #[test]
    fn the_wheel_is_gone_round_the_short_way_and_a_gray_has_no_hue_of_its_own() {
        let (red, pink) = (Oklch::new(0.6, 0.15, 20.).color(), Oklch::new(0.6, 0.15, 340.).color());
        let between = Oklch::of(ColorSpace::Oklch.mix(red, pink, 0.5));
        assert!(between.way_to(0.).abs() < 6., "{between:?}");
        let (gray, blue) = (color("#808080"), color("#2050ff"));
        let toward = Oklch::of(ColorSpace::Oklch.mix(gray, blue, 0.5));
        assert!(toward.way_to(Oklch::of(blue).hue).abs() < 6., "{toward:?}");
    }

    #[test]
    fn a_space_is_found_by_its_name() {
        assert_eq!(ColorSpace::named("oklch"), Some(ColorSpace::Oklch));
        assert_eq!(ColorSpace::named("lab"), None);
        assert_eq!(ColorSpace::Oklch.for_many(), ColorSpace::Oklab);
    }
}
