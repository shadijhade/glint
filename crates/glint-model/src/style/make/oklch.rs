//! Colors as the eye has them: how light, how much color, and which (OKLCH). Equal steps in it look equal, so one
//! recipe makes a palette of any hue. Red, green and blue do not: their yellow is far lighter than their blue is.

use super::super::Color;
use crate::num::saturating_u8;

/// How many times a search halves what is left to look through: finer than a screen's 256 steps.
const HALVINGS: usize = 11;

/// A color by its lightness, its chroma and its hue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::style) struct Oklch {
    /// How light it is, from 0 (black) to 1 (white).
    pub light: f64,
    /// How much color it has: 0 for a gray, about 0.1 for a soft color, and 0.25 for the strongest of a screen.
    pub chroma: f64,
    /// Which color, in degrees round the wheel: about 25 is red, 55 orange, 95 yellow, 145 green, 195 teal, 260 blue,
    /// 300 purple and 350 pink.
    pub hue: f64,
}

impl Oklch {
    /// The color with this lightness, chroma and hue.
    pub(in crate::style) const fn new(light: f64, chroma: f64, hue: f64) -> Self {
        Self { light, chroma, hue }
    }

    /// `color` as the eye has it.
    pub(in crate::style) fn of(color: Color) -> Self {
        let [red, green, blue] = color.0.map(|part| {
            let part = f64::from(part) / 255.;
            if part <= 0.040_45 {
                part / 12.92
            } else {
                ((part + 0.055) / 1.055).powf(2.4)
            }
        });
        // What the three kinds of cones in an eye make of it.
        let long = (0.412_221_470_8 * red + 0.536_332_536_3 * green + 0.051_445_992_9 * blue).cbrt();
        let middle = (0.211_903_498_2 * red + 0.680_699_545_1 * green + 0.107_396_956_6 * blue).cbrt();
        let short = (0.088_302_461_9 * red + 0.281_718_837_6 * green + 0.629_978_700_5 * blue).cbrt();
        let light = 0.210_454_255_3 * long + 0.793_617_785_0 * middle - 0.004_072_046_8 * short;
        let to_red = 1.977_998_495_1 * long - 2.428_592_205_0 * middle + 0.450_593_709_9 * short;
        let to_yellow = 0.025_904_037_1 * long + 0.782_771_766_2 * middle - 0.808_675_766_0 * short;
        Self {
            light,
            chroma: to_red.hypot(to_yellow),
            hue: to_yellow.atan2(to_red).to_degrees().rem_euclid(360.),
        }
    }

    /// How far it goes from gray toward red, and toward yellow.
    fn ways(self) -> (f64, f64) {
        let hue = self.hue.to_radians();
        (self.chroma * hue.cos(), self.chroma * hue.sin())
    }

    /// How light it is, and how far it goes toward red and toward yellow (`OKLab`): three numbers that can be mixed each on
    /// its own.
    pub(in crate::style) fn lab(self) -> [f64; 3] {
        let (to_red, to_yellow) = self.ways();
        [self.light, to_red, to_yellow]
    }

    /// The color that [`Self::lab`] gives these three numbers for.
    pub(in crate::style) fn of_lab([light, to_red, to_yellow]: [f64; 3]) -> Self {
        Self {
            light,
            chroma: to_red.hypot(to_yellow),
            hue: to_yellow.atan2(to_red).to_degrees().rem_euclid(360.),
        }
    }

    /// The light of a screen's red, green and blue it takes. Outside of 0 to 1 where no screen has it.
    fn lamps(self) -> [f64; 3] {
        let (to_red, to_yellow) = self.ways();
        let long = (self.light + 0.396_337_777_4 * to_red + 0.215_803_757_3 * to_yellow).powi(3);
        let middle = (self.light - 0.105_561_345_8 * to_red - 0.063_854_172_8 * to_yellow).powi(3);
        let short = (self.light - 0.089_484_177_5 * to_red - 1.291_485_548_0 * to_yellow).powi(3);
        [
            4.076_741_662_1 * long - 3.307_711_591_3 * middle + 0.230_969_929_2 * short,
            2.609_757_401_1 * middle - 1.268_438_004_6 * long - 0.341_319_396_5 * short,
            1.707_614_701_0 * short - 0.004_196_086_3 * long - 0.703_418_614_7 * middle,
        ]
    }

    /// Whether a screen has it.
    fn is_shown(self) -> bool {
        const NEARLY: f64 = 0.000_5;
        self.lamps().iter().all(|lamp| (-NEARLY..=1. + NEARLY).contains(lamp))
    }

    /// This, with no more chroma than a screen has at this lightness: the hue and the lightness are kept, which is what
    /// a palette is made of.
    pub(super) fn shown(self) -> Self {
        let own = Self {
            light: self.light.clamp(0., 1.),
            ..self
        };
        if own.is_shown() {
            return own;
        }
        let (mut least, mut most) = (0., own.chroma);
        for _ in 0..HALVINGS {
            let chroma = f64::midpoint(least, most);
            if (Self { chroma, ..own }).is_shown() {
                least = chroma;
            } else {
                most = chroma;
            }
        }
        Self { chroma: least, ..own }
    }

    /// The color of a screen that is the nearest to it.
    pub(in crate::style) fn color(self) -> Color {
        Color(self.shown().lamps().map(|lamp| {
            let lamp = lamp.clamp(0., 1.);
            let part = if lamp <= 0.003_130_8 {
                lamp * 12.92
            } else {
                1.055 * lamp.powf(1. / 2.4) - 0.055
            };
            saturating_u8((part * 255.).round())
        }))
    }

    /// This, as light as `light` says.
    pub(super) const fn at(self, light: f64) -> Self {
        Self { light, ..self }
    }

    /// This, with `times` as much chroma.
    pub(super) const fn colored(self, times: f64) -> Self {
        Self {
            chroma: self.chroma * times,
            ..self
        }
    }

    /// How much chroma the strongest color of a screen has that is so light and of this hue.
    pub(in crate::style) fn strongest(light: f64, hue: f64) -> f64 {
        /// More than any screen has.
        const MORE: f64 = 0.4;
        Self::new(light, MORE, hue).shown().chroma
    }

    /// How strong it is: 0 for a gray, and 1 for the strongest that a screen has of its hue where it is so light.
    pub(in crate::style) fn strength(self) -> f64 {
        /// With less chroma than this it is a gray, which has no hue to measure it by.
        const GRAY: f64 = 0.000_5;
        if self.chroma < GRAY {
            return 0.;
        }
        (self.chroma / Self::strongest(self.light, self.hue).max(GRAY)).clamp(0., 1.)
    }

    /// The color that is so light, of this hue, and so strong, from 0 to 1.
    pub(in crate::style) fn of_strength(light: f64, hue: f64, strength: f64) -> Self {
        let hue = hue.rem_euclid(360.);
        Self::new(light, Self::strongest(light, hue) * strength.clamp(0., 1.), hue)
    }

    /// How far its hue is from `hue`, in degrees: 180 at the most, and less than nothing the way back.
    pub(in crate::style) fn way_to(self, hue: f64) -> f64 {
        (hue - self.hue + 180.).rem_euclid(360.) - 180.
    }

    /// This with its hue `share` of the way to `hue`, the short way round, and `most` degrees at the most.
    pub(super) fn leaning(self, hue: f64, share: f64, most: f64) -> Self {
        let way = (self.way_to(hue) * share).clamp(-most, most);
        Self {
            hue: (self.hue + way).rem_euclid(360.),
            ..self
        }
    }

    /// How different the two look, where 0.02 is just enough to see.
    pub(super) fn apart(self, other: Self) -> f64 {
        let ((red, yellow), (red2, yellow2)) = (self.ways(), other.ways());
        (self.light - other.light).hypot(red - red2).hypot(yellow - yellow2)
    }

    /// The color with this hue and as much of its chroma as there is that reads on every one of `grounds` at least as
    /// well as `least` asks (WCAG's contrast), and is no further from this lightness than that takes: lighter where the
    /// grounds are `dark`, darker where they are light.
    pub(super) fn reading_on(self, grounds: &[Color], dark: bool, least: f64) -> Color {
        // A little more than is asked, so that what a screen rounds off is not missed.
        let reads = |color: Color| grounds.iter().all(|ground| color.contrast(*ground) >= least + 0.03);
        let own = self.color();
        if reads(own) {
            return own;
        }
        let end = if dark { 1. } else { 0. };
        let (mut near, mut far) = (self.light, end);
        for _ in 0..HALVINGS {
            let light = f64::midpoint(near, far);
            if reads(self.at(light).color()) {
                far = light;
            } else {
                near = light;
            }
        }
        self.at(far).color()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the two are the same but for what is rounded off.
    fn is_about(one: f64, other: f64, by: f64) -> bool {
        (one - other).abs() <= by
    }

    #[test]
    fn colors_are_where_the_eye_has_them() {
        let white = Oklch::of(Color::WHITE);
        assert!(is_about(white.light, 1., 1e-6) && white.chroma < 1e-6);
        assert!(Oklch::of(Color::BLACK).light.abs() < 1e-9);
        for (color, light, chroma, hue) in [
            ([255, 0, 0], 0.628, 0.2577, 29.23),
            ([0, 255, 0], 0.8664, 0.2948, 142.5),
            ([0, 0, 255], 0.452, 0.3132, 264.05),
        ] {
            let own = Oklch::of(Color(color));
            assert!(is_about(own.light, light, 0.0005), "{own:?}");
            assert!(is_about(own.chroma, chroma, 0.0005), "{own:?}");
            assert!(is_about(own.hue, hue, 0.05), "{own:?}");
        }
    }

    #[test]
    fn a_color_comes_back_as_it_was() {
        for red in (0..=255).step_by(15) {
            for green in (0..=255).step_by(15) {
                for blue in (0..=255).step_by(15) {
                    let color = Color([red, green, blue]);
                    assert_eq!(Oklch::of(color).color(), color);
                }
            }
        }
    }

    #[test]
    fn a_color_that_no_screen_has_keeps_its_hue_and_its_lightness() {
        for hue in 0..36 {
            let hue = f64::from(hue) * 10.;
            for light in [0.2, 0.5, 0.8, 0.95] {
                let own = Oklch::new(light, 0.4, hue);
                let shown = Oklch::of(own.color());
                assert!(
                    shown.chroma < 0.4 && is_about(shown.light, light, 0.01),
                    "{own:?}: {shown:?}"
                );
                // What is nearly white or black has too few steps for a hue to be exact.
                assert!(
                    shown.chroma < 0.05 || shown.way_to(hue).abs() < 4.,
                    "{own:?}: {shown:?}"
                );
            }
        }
    }

    #[test]
    fn the_way_to_a_hue_is_the_short_one() {
        let red = Oklch::new(0.5, 0.1, 350.);
        assert!(is_about(red.way_to(20.), 30., 1e-9) && is_about(red.way_to(300.), -50., 1e-9));
        assert!(is_about(red.leaning(20., 0.5, 90.).hue, 5., 1e-9));
        assert!(is_about(red.leaning(20., 1., 10.).hue, 0., 1e-9));
        assert!(is_about(red.apart(red.at(0.7)), 0.2, 1e-9));
    }

    #[test]
    fn a_color_goes_no_further_than_reading_takes() {
        let (paper, ink) = (Color([250, 246, 238]), Color([24, 26, 34]));
        for hue in 0..36 {
            let own = Oklch::new(0.62, 0.16, f64::from(hue) * 10.);
            for (ground, dark) in [(paper, false), (ink, true)] {
                let color = own.reading_on(&[ground], dark, 4.5);
                let reads = color.contrast(ground);
                assert!(reads >= 4.5, "{own:?} on {}: {reads}", ground.hex());
                // It is the color itself, or just enough of a step from it.
                assert!(
                    color == own.color() || reads < 4.75,
                    "{own:?} on {}: {reads}",
                    ground.hex()
                );
            }
        }
    }
}
