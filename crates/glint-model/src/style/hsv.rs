//! A color by its hue, how full it is and how bright: what a hand moves when it mixes one.

use super::Color;
use crate::num::saturating_u8;

/// A color as a mixer has it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Hsv {
    /// Where it is on the wheel, in degrees from 0 to 360.
    pub hue: f64,
    /// From gray (0) to full (1).
    pub saturation: f64,
    /// From black (0) to as bright as it gets (1).
    pub value: f64,
}

impl Hsv {
    /// `color` by its hue, with `before`'s hue where it has none of its own (a gray) and its saturation where that is lost
    /// too (black): a mixer's handles stay where they were on the way through them.
    #[must_use]
    pub fn of(color: Color, before: Self) -> Self {
        let [r, g, b] = color.0.map(|channel| f64::from(channel) / 255.);
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let spread = most - least;
        if most <= 0. {
            return Self { value: 0., ..before };
        }
        if spread <= 0. {
            return Self {
                hue: before.hue,
                saturation: 0.,
                value: most,
            };
        }
        let sixth = if r >= most {
            ((g - b) / spread).rem_euclid(6.)
        } else if g >= most {
            (b - r) / spread + 2.
        } else {
            (r - g) / spread + 4.
        };
        Self {
            hue: sixth * 60.,
            saturation: spread / most,
            value: most,
        }
    }

    /// The color.
    #[must_use]
    pub fn color(self) -> Color {
        let full = self.value * self.saturation;
        let sixth = (self.hue / 60.).rem_euclid(6.);
        let next = full * (1. - (sixth.rem_euclid(2.) - 1.).abs());
        let parts = match sixth {
            s if s < 1. => [full, next, 0.],
            s if s < 2. => [next, full, 0.],
            s if s < 3. => [0., full, next],
            s if s < 4. => [0., next, full],
            s if s < 5. => [next, 0., full],
            _ => [full, 0., next],
        };
        let rest = self.value - full;
        Color(parts.map(|part| saturating_u8(((part + rest) * 255.).round())))
    }
}
