//! A look as others see it: those who see fewer colors, and everybody whose screen stands in the sun.

use super::super::{Color, choice};
use crate::english;
use crate::num::saturating_u8;
use serde::{Deserialize, Serialize};

choice! {
    /// The eye that a look is seen with.
    Sight {
        /// As most people see it.
        // For translators: a way to look at colors: with eyes that see all of them.
        Usual "usual" english!("As most see it"),
        /// Without the cones that see red: it is dark, and hard to tell from green.
        // For translators: a way to look at colors: as somebody sees them whose eyes don't see red (protanopia).
        NoRed "no-red" english!("Without red"),
        /// Without the cones that see green: green and red look much the same.
        // For translators: a way to look at colors: as somebody sees them whose eyes don't see green (deuteranopia).
        NoGreen "no-green" english!("Without green"),
        /// Without the cones that see blue: it looks like green, and yellow like pink.
        // For translators: a way to look at colors: as somebody sees them whose eyes don't see blue (tritanopia).
        NoBlue "no-blue" english!("Without blue"),
        /// With light and dark alone, as in a black and white photo.
        // For translators: a way to look at colors: as somebody sees them who sees light and dark only.
        NoColor "no-color" english!("Without color"),
        /// With the sun on the screen: all colors are pale, and the dark ones look much the same.
        // For translators: a way to look at colors: on a screen that the sun shines on.
        Sun "sun" english!("In bright sun"),
    } default Usual
}

/// How much of the red, the green and the blue light each part gets for an eye that lacks one kind of cones, by Machado,
/// Oliveira and Fernandes, "A Physiologically-based Model for Simulation of Color Vision Deficiency", 2009.
const NO_RED: [[f64; 3]; 3] = [
    [0.152_286, 1.052_583, -0.204_868],
    [0.114_503, 0.786_281, 0.099_216],
    [-0.003_882, -0.048_116, 1.051_998],
];
const NO_GREEN: [[f64; 3]; 3] = [
    [0.367_322, 0.860_646, -0.227_968],
    [0.280_085, 0.672_501, 0.047_413],
    [-0.011_82, 0.042_94, 0.968_881],
];
const NO_BLUE: [[f64; 3]; 3] = [
    [1.255_528, -0.076_749, -0.178_779],
    [-0.078_411, 0.930_809, 0.147_602],
    [0.004_733, 0.691_367, 0.303_9],
];

/// How much light of the sun comes back from a screen, where 1 is what its white gives.
const SUN: f64 = 0.07;

impl Sight {
    /// The color that it sees where most people see `color`.
    #[must_use]
    pub fn sees(self, color: Color) -> Color {
        let lamps = color.0.map(|part| {
            let part = f64::from(part) / 255.;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        let through =
            |cones: &[[f64; 3]; 3]| cones.map(|[red, green, blue]| red * lamps[0] + green * lamps[1] + blue * lamps[2]);
        let seen = match self {
            Self::Usual => return color,
            Self::NoRed => through(&NO_RED),
            Self::NoGreen => through(&NO_GREEN),
            Self::NoBlue => through(&NO_BLUE),
            Self::NoColor => [0.2126 * lamps[0] + 0.7152 * lamps[1] + 0.0722 * lamps[2]; 3],
            Self::Sun => lamps.map(|lamp| (lamp + SUN) / (1. + SUN)),
        };
        Color(seen.map(|lamp| {
            let lamp = lamp.clamp(0., 1.);
            let part = if lamp <= 0.003_130_8 {
                lamp * 12.92
            } else {
                1.055 * lamp.powf(1. / 2.4) - 0.055
            };
            saturating_u8((part * 255.).round())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_and_black_are_what_they_are_to_every_eye_but_in_the_sun() {
        for sight in Sight::ALL.iter().copied().filter(|sight| *sight != Sight::Sun) {
            assert_eq!(sight.sees(Color::WHITE), Color::WHITE, "{sight:?}");
            assert_eq!(sight.sees(Color::BLACK), Color::BLACK, "{sight:?}");
        }
        assert_eq!(Sight::Sun.sees(Color::WHITE), Color::WHITE);
        assert!(
            Sight::Sun.sees(Color::BLACK).luminance() > 0.05,
            "the sun lights what is black"
        );
    }

    #[test]
    fn an_eye_without_red_or_green_hardly_tells_the_two_apart() {
        let (red, green) = (Color([200, 60, 50]), Color([110, 140, 40]));
        let apart = |sight: Sight| {
            let (one, other) = (sight.sees(red), sight.sees(green));
            let far = |part: usize| (f64::from(one.0[part]) - f64::from(other.0[part])).abs();
            far(0) + far(1) + far(2)
        };
        let usual = apart(Sight::Usual);
        assert!(apart(Sight::NoRed) < usual * 0.7, "{} of {usual}", apart(Sight::NoRed));
        assert!(
            apart(Sight::NoGreen) < usual * 0.7,
            "{} of {usual}",
            apart(Sight::NoGreen)
        );
        assert!(
            apart(Sight::NoBlue) > usual * 0.7,
            "blue has little to do with it: {}",
            apart(Sight::NoBlue)
        );
    }

    #[test]
    fn without_color_all_is_gray_and_as_light_as_it_was() {
        for color in [Color([200, 60, 50]), Color([30, 90, 220]), Color([250, 240, 90])] {
            let Color([red, green, blue]) = Sight::NoColor.sees(color);
            assert!(red == green && green == blue, "{color:?}");
            let gray = Color([red, green, blue]);
            assert!((gray.luminance() - color.luminance()).abs() < 0.01, "{color:?}");
        }
    }

    #[test]
    fn an_eye_is_read_from_the_name_that_the_studio_gave_it() {
        let read = |name: &str| serde_json::from_value::<Sight>(serde_json::json!(name)).ok();
        assert_eq!(read("no-green"), Some(Sight::NoGreen));
        assert_eq!(read("sun"), Some(Sight::Sun));
        assert_eq!(read("x-ray"), None);
        assert_eq!(Sight::default(), Sight::Usual);
    }
}
