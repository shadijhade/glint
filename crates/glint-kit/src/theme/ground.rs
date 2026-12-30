//! What a part of the window is filled with as it is drawn: one color, or one that goes to another.

use super::palette::{as_color, of_color};
use glint_model::style::Fill;
use gpui_kit::{Background, Hsla, linear_color_stop, linear_gradient};

/// A fill as it is drawn, on its way to another one too. [`Fill`] is one as it is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// The color, or the one it begins with.
    pub from: Hsla,
    /// The color it ends with: the same, where it is one color.
    pub to: Hsla,
    /// The way it goes there, in degrees round the clock: 0 is up and 90 to the right.
    pub angle: f32,
}

impl Ground {
    /// One color.
    #[must_use]
    pub const fn plain(color: Hsla) -> Self {
        Self {
            from: color,
            to: color,
            angle: 180.,
        }
    }

    /// Whether it is one color.
    #[must_use]
    pub fn is_plain(self) -> bool {
        self.from == self.to
    }

    /// The color half way: what it is where it has to be one.
    #[must_use]
    pub fn middle(self) -> Hsla {
        if self.is_plain() {
            return self.from;
        }
        of_color(as_color(self.from).toward(as_color(self.to), 0.5)).opacity(f32::midpoint(self.from.a, self.to.a))
    }

    /// The color in the middle of its upper edge, which what is joined to it there has.
    #[must_use]
    pub fn top(self) -> Hsla {
        if self.is_plain() {
            return self.from;
        }
        let along = f32::midpoint(1., self.angle.to_radians().cos());
        of_color(as_color(self.from).toward(as_color(self.to), f64::from(along)))
            .opacity(self.from.a + (self.to.a - self.from.a) * along)
    }

    /// This, so much of it (0 to 1) as `share` says.
    #[must_use]
    pub fn opacity(self, share: f32) -> Self {
        Self {
            from: self.from.opacity(share),
            to: self.to.opacity(share),
            ..self
        }
    }

    /// Both its colors as `change` makes them.
    #[must_use]
    pub fn map(self, change: impl Fn(Hsla) -> Hsla) -> Self {
        Self {
            from: change(self.from),
            to: change(self.to),
            ..self
        }
    }

    /// It to draw with. In a language read from the right it goes the other way across, as everything does there.
    #[must_use]
    pub fn paint(self) -> Background {
        if self.is_plain() {
            return self.from.into();
        }
        let angle = if crate::i18n::is_rtl() {
            (360. - self.angle).rem_euclid(360.)
        } else {
            self.angle
        };
        linear_gradient(angle, linear_color_stop(self.from, 0.), linear_color_stop(self.to, 1.))
    }
}

impl From<Fill> for Ground {
    fn from(fill: Fill) -> Self {
        let (from, to) = fill.ends();
        Self {
            from: of_color(from),
            to: of_color(to),
            angle: f32::from(fill.angle()),
        }
    }
}

impl From<Ground> for Background {
    fn from(ground: Ground) -> Self {
        ground.paint()
    }
}

impl From<Ground> for gpui_kit::Fill {
    fn from(ground: Ground) -> Self {
        ground.paint().into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::style::Color;

    #[test]
    fn a_fill_is_drawn_as_it_was_chosen() {
        let ground = |text: &str| Ground::from(Fill::parse(text).expect("a fill"));
        let plain = ground("#204060");
        assert!(plain.is_plain());
        assert_eq!(plain.paint().as_solid(), Some(of_color(Color([0x20, 0x40, 0x60]))));
        assert_eq!(as_color(plain.middle()), Color([0x20, 0x40, 0x60]));
        let two = ground("#000000 to #ffffff at 90");
        assert!(!two.is_plain() && two.paint().as_solid().is_none());
        assert_eq!(as_color(two.middle()), Color([128, 128, 128]));
        assert!((two.top().l - two.middle().l).abs() < 0.01, "it goes across");
        assert_eq!(as_color(ground("#000000 to #ffffff at 180").top()), Color([0, 0, 0]));
        assert_eq!(
            as_color(ground("#000000 to #ffffff at 0").top()),
            Color([255, 255, 255])
        );
        assert!((two.angle - 90.).abs() < 1e-6 && (two.opacity(0.5).to.a - 0.5).abs() < 1e-6);
    }
}
