//! How things arrive: once for what arrived, and readable from the first frame ([`arrives`]).

use crate::theme::motion;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, ElementId, IntoElement, Styled, px};
use std::time::Duration;

/// How something arrives: see [`arrives`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arrival {
    over: Duration,
    /// How much of it is there in the first frame.
    dim: f32,
    /// The point of its box (in units of the box) it grows about, when it grows.
    pop: Option<(f32, f32)>,
    /// Where it comes from, in pixels from its place.
    from: (f32, f32),
}

impl Arrival {
    /// It clears where it is: a button that comes into a bar, a line of facts under a name.
    #[must_use]
    pub const fn fade() -> Self {
        Self {
            over: motion::FAST,
            dim: motion::DIM,
            pop: None,
            from: (0., 0.),
        }
    }

    /// It clears and grows its last few percent about its middle: a menu, a panel, a card.
    #[must_use]
    pub const fn pop() -> Self {
        Self {
            pop: Some((0.5, 0.5)),
            ..Self::fade()
        }
    }

    /// It clears as it comes the last pixels to its place, from this far off (ten pixels at most reads as
    /// arriving; more reads as travelling).
    #[must_use]
    pub const fn from(x: f32, y: f32) -> Self {
        Self {
            from: (x, y),
            ..Self::fade()
        }
    }

    /// Growing about this point of its box: (0, 0) is its top left corner, (0.5, 0.5) its middle.
    #[must_use]
    pub const fn about(mut self, x: f32, y: f32) -> Self {
        self.pop = Some((x, y));
        self
    }

    /// Taking this long instead of [`motion::FAST`].
    #[must_use]
    pub const fn over(mut self, over: Duration) -> Self {
        self.over = over;
        self
    }

    /// Wholly there throughout: it only moves or grows. For what has an opacity of its own to keep.
    #[must_use]
    pub const fn solid(mut self) -> Self {
        self.dim = 1.;
        self
    }

    /// How it is drawn at `delta` (0 to 1, eased) of its way: its opacity, its scale and how far off it is.
    fn at(self, delta: f32) -> (f32, f32, (f32, f32)) {
        let left = 1. - delta;
        (
            self.dim + (1. - self.dim) * delta,
            motion::POP + (1. - motion::POP) * delta,
            (self.from.0 * left, self.from.1 * left),
        )
    }
}

/// `element` arriving as `how` says, once for each `id`: key it by what arrived, and it plays for that and not
/// again on a redraw. It is laid out, and takes the pointer, where it rests from its first frame, and with
/// motion reduced it is simply there.
#[must_use]
pub fn arrives<E>(id: impl Into<ElementId>, element: E, how: Arrival) -> AnyElement
where
    E: IntoElement + Styled + 'static,
{
    element
        .with_animation(
            id,
            Animation::new(how.over).with_easing(motion::enter),
            move |element, delta| {
                if delta >= 1. {
                    return element;
                }
                let (opacity, scale, (x, y)) = how.at(delta);
                let element = if how.dim < 1. {
                    element.opacity(opacity)
                } else {
                    element
                };
                let element = match how.pop {
                    Some((about_x, about_y)) => element.paint_origin(about_x, about_y).paint_scale(scale),
                    None => element,
                };
                if how.from == (0., 0.) {
                    element
                } else {
                    element.paint_offset(px(x), px(y))
                }
            },
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrival_starts_readable_near_its_place_and_ends_as_it_is() {
        for how in [Arrival::fade(), Arrival::pop(), Arrival::from(-10., 4.)] {
            let (opacity, _, off) = how.at(0.);
            // Readable in its first frame, and no further off than it was told.
            assert!((opacity - motion::DIM).abs() < 1e-6, "{how:?}");
            assert_eq!(off, how.from);
            let (opacity, scale, off) = how.at(1.);
            assert!((opacity - 1.).abs() < 1e-6 && (scale - 1.).abs() < 1e-6 && off == (0., 0.));
        }
        // What only moves is wholly there throughout.
        assert!((Arrival::pop().solid().at(0.).0 - 1.).abs() < 1e-6);
        assert!((Arrival::pop().at(0.).1 - motion::POP).abs() < 1e-6);
        assert_eq!(Arrival::fade().over(motion::SLOW).over, motion::SLOW);
    }
}
