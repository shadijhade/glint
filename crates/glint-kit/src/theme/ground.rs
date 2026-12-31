//! What a part of the window is filled with as it is drawn: one color, one that goes to another, or more than two that
//! go into each other in a way of their own.

use super::palette::{as_color, of_color};
use glint_model::style::Fill;
use gpui_kit::prelude::*;
use gpui_kit::{Background, Corners, Div, Hsla, Pixels, div, linear_color_stop, linear_gradient};

/// A fill as it is drawn, on its way to another one too. [`Fill`] is one as it is chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    /// The color, or the one it begins with.
    pub from: Hsla,
    /// The color it ends with: the same, where it is one color.
    pub to: Hsla,
    /// The way it goes there, in degrees round the clock: 0 is up and 90 to the right.
    pub angle: f32,
    /// What it is, where two colors along a line don't say it. It is drawn as a picture over the two ([`Self::picture`]),
    /// which are the nearest to it that every part of the window can be filled with.
    pub(super) rich: Option<Rich>,
}

/// A fill that is drawn as a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rich {
    /// The fill, with the colors it is drawn in.
    pub(super) fill: Fill,
    /// How much of its picture is there, 0 to 1: all of it, but on the way from one fill to another, and where what it
    /// fills lets something through.
    pub(super) seen: f32,
}

impl Rich {
    /// The picture at `t` (0 to 1) of the way from `a` to `b`. One fill stays what it is; of two, the first goes in the
    /// first half of the way and the other comes in the second, over the two colors that are on their way all along.
    pub(super) fn between(a: Option<Self>, b: Option<Self>, t: f32) -> Option<Self> {
        match (a, b) {
            (Some(a), Some(b)) if a.fill == b.fill => Some(Self {
                seen: a.seen + (b.seen - a.seen) * t,
                ..a
            }),
            _ if t < 0.5 => a.map(|a| Self {
                seen: a.seen * (1. - 2. * t),
                ..a
            }),
            _ => b.map(|b| Self {
                seen: b.seen * (2. * t - 1.),
                ..b
            }),
        }
    }
}

/// How wide a window is for its height, about: what a fill is asked at where what it fills isn't known.
const WINDOW: f64 = 1.6;

impl Ground {
    /// One color.
    #[must_use]
    pub const fn plain(color: Hsla) -> Self {
        Self {
            from: color,
            to: color,
            angle: 180.,
            rich: None,
        }
    }

    /// Whether it is one color.
    #[must_use]
    pub fn is_plain(self) -> bool {
        self.rich.is_none() && self.from == self.to
    }

    /// Whether it is more than two colors along a line, and so has a picture ([`Self::picture`]).
    #[must_use]
    pub const fn is_rich(self) -> bool {
        self.rich.is_some()
    }

    /// The fill it is the picture of, with all of it there.
    fn whole(self) -> Option<Fill> {
        self.rich.filter(|rich| rich.seen >= 1.).map(|rich| rich.fill)
    }

    /// What it is the picture of, whatever is seen of it: two fills are told apart by it.
    pub(super) fn pictured(self) -> Option<Fill> {
        self.rich.map(|rich| rich.fill)
    }

    /// The color half way: what it is where it has to be one.
    #[must_use]
    pub fn middle(self) -> Hsla {
        if self.is_plain() {
            return self.from;
        }
        let alpha = f32::midpoint(self.from.a, self.to.a);
        if let Some(fill) = self.whole() {
            return of_color(fill.middle()).opacity(alpha);
        }
        of_color(as_color(self.from).toward(as_color(self.to), 0.5)).opacity(alpha)
    }

    /// The color in the middle of its upper edge, which what is joined to it there has.
    #[must_use]
    pub fn top(self) -> Hsla {
        if self.is_plain() {
            return self.from;
        }
        let along = f32::midpoint(1., self.angle.to_radians().cos());
        let alpha = self.from.a + (self.to.a - self.from.a) * along;
        if let Some(fill) = self.whole() {
            return of_color(fill.at(0.5, 0., WINDOW)).opacity(alpha);
        }
        of_color(as_color(self.from).toward(as_color(self.to), f64::from(along))).opacity(alpha)
    }

    /// This, so much of it (0 to 1) as `share` says.
    #[must_use]
    pub fn opacity(self, share: f32) -> Self {
        Self {
            from: self.from.opacity(share),
            to: self.to.opacity(share),
            rich: self.rich.map(|rich| Rich {
                seen: rich.seen * share.clamp(0., 1.),
                ..rich
            }),
            ..self
        }
    }

    /// Both its colors as `change` makes them. A picture is of the colors it was made in: what is another color is
    /// the two along their line.
    #[must_use]
    pub fn map(self, change: impl Fn(Hsla) -> Hsla) -> Self {
        Self {
            from: change(self.from),
            to: change(self.to),
            rich: None,
            ..self
        }
    }

    /// Whether what is under it is seen through its picture, where it has one.
    fn is_seen_through(self) -> bool {
        self.rich.is_some_and(|rich| rich.seen < 1.)
    }

    /// What is to be under its picture, for what puts that there itself ([`Self::picture`]): this, or nothing where the
    /// picture is seen through, so that it is there once.
    #[must_use]
    pub fn under_picture(self) -> Self {
        if self.is_seen_through() {
            Self::plain(self.from.opacity(0.))
        } else {
            self
        }
    }

    /// Its picture, over all of what it fills, whose corners are `round`: there for a fill of more than two colors, or
    /// of colors that go another way than along a line, and for no other. It is the first thing in what it fills, over
    /// [`Self::paint`] and under all else ([`Grounded::ground`] puts both there).
    #[must_use]
    pub fn picture(self, round: impl Into<Corners<Pixels>>) -> Option<Div> {
        let rich = self.rich.filter(|rich| rich.seen > 0.)?;
        let picture = crate::art::fill_over_all(rich.fill, round.into());
        Some(div().absolute().inset_0().opacity(rich.seen).child(picture))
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
            rich: fill.is_rich().then_some(Rich { fill, seen: 1. }),
        }
    }
}

/// Something that a [`Ground`] can fill.
pub trait Grounded: Sized {
    /// This filled with `ground`, its corners `round`: its colors, and its picture where it has one. Before anything is
    /// put in it, which is over what it is filled with.
    #[must_use]
    fn ground(self, ground: Ground, round: impl Into<Corners<Pixels>>) -> Self;
}

/// `it` filled with `ground`, its corners `round`.
fn grounded<E: Styled + ParentElement>(it: E, ground: Ground, round: Corners<Pixels>) -> E {
    match ground.picture(round) {
        // What is seen through is there once: its picture alone, with no color under it that would be seen through it.
        Some(picture) if ground.is_seen_through() => it.child(picture),
        picture => it.bg(ground.paint()).children(picture),
    }
}

impl<E: Styled + ParentElement> Grounded for E {
    fn ground(self, ground: Ground, round: impl Into<Corners<Pixels>>) -> Self {
        grounded(self, ground, round.into())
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
        assert!(plain.picture(Corners::default()).is_none() && two.picture(Corners::default()).is_none());
        assert!(!plain.is_rich() && !two.is_rich());
    }

    #[test]
    fn a_fill_of_many_colors_has_a_picture_over_the_two_that_are_nearest_to_it() {
        let ground = |text: &str| Ground::from(Fill::parse(text).expect("a fill"));
        let many = ground("linear(#000000, #ff0000 50%, #ffffff) at 90");
        assert!(many.is_rich() && !many.is_plain());
        assert!(many.picture(Corners::default()).is_some());
        // Under the picture it is what an older Glint draws: from the first to the last.
        assert_eq!(
            (as_color(many.from), as_color(many.to)),
            (Color([0, 0, 0]), Color([255, 255, 255]))
        );
        assert!(many.paint().as_solid().is_none());
        // Its middle is the fill's, which is red, and not what is half way from black to white.
        assert!(as_color(many.middle()).0[0] > 200 && as_color(many.middle()).0[1] < 60);
        // One that ends as it begins is no plain color.
        let round = ground("conic(#ff4d8d, #40c9ff, #ff4d8d)");
        let round = Ground {
            to: round.from,
            ..round
        };
        assert!(!round.is_plain());
        // Less of it is less of its picture, and in other colors it has none.
        assert_eq!(many.opacity(0.5).rich.map(|rich| rich.seen), Some(0.5));
        assert!(many.opacity(0.).picture(Corners::default()).is_none());
        assert!(!many.map(|color| color.opacity(0.5)).is_rich());
    }

    #[test]
    fn a_picture_goes_as_another_comes() {
        let rich = |text: &str| Ground::from(Fill::parse(text).expect("a fill")).rich;
        let (a, b) = (
            rich("conic(#ff4d8d, #40c9ff, #ff4d8d)"),
            rich("radial(#ff4d8d, #1b1030)"),
        );
        let seen = |a, b, t| Rich::between(a, b, t).map(|rich| (rich.fill, rich.seen));
        assert_eq!(seen(a, a, 0.3), a.map(|a| (a.fill, 1.)));
        assert_eq!(seen(a, b, 0.25), a.map(|a| (a.fill, 0.5)));
        assert_eq!(seen(a, b, 0.75), b.map(|b| (b.fill, 0.5)));
        assert_eq!(seen(a, None, 0.25), a.map(|a| (a.fill, 0.5)));
        assert_eq!(seen(a, None, 0.75), None);
        assert_eq!(seen(None, b, 0.25), None);
        assert_eq!(seen(None, b, 1.), b.map(|b| (b.fill, 1.)));
    }
}
