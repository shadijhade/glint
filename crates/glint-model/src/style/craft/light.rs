//! The light of a look as something that is taken hold of in the window: a place that it comes from, which says its
//! shape, and an arrow from there whose length is its strength.

use super::super::GlowShape;
use crate::num::saturating_u8;
use crate::wallpaper::Percent;

/// How long the arrow of the weakest light is, in pixels, and how much longer that of the strongest.
const LONG: (f32, f32) = (34., 150.);

/// The place that a light of `shape` is taken hold of at, from 0 at the start and the top of the window to 1 at its end
/// and its foot.
#[must_use]
pub const fn place(shape: GlowShape) -> (f32, f32) {
    match shape {
        GlowShape::Corner => (0., 0.),
        GlowShape::Lamp => (0.5, 0.),
        GlowShape::Horizon => (0.5, 1.),
        // The first of the two is where one alone is.
        GlowShape::Corners => (1., 1.),
        GlowShape::Whole => (0.5, 0.5),
    }
}

/// The shape of a light that comes from the place nearest to this one, in a window that is so many times as wide as it
/// is high.
#[must_use]
pub fn nearest((across, down): (f32, f32), ratio: f32) -> GlowShape {
    let far = |shape: &GlowShape| {
        let (x, y) = place(*shape);
        ((across - x) * ratio).hypot(down - y)
    };
    let all = GlowShape::ALL.iter().copied();
    all.min_by(|one, other| far(one).total_cmp(&far(other)))
        .unwrap_or_default()
}

/// The way that the arrow of a light of `shape` goes, across and down: into the window, and one long.
#[must_use]
pub fn toward(shape: GlowShape) -> (f32, f32) {
    const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;
    match shape {
        GlowShape::Corner => (HALF, HALF),
        GlowShape::Lamp => (0., 1.),
        GlowShape::Horizon => (0., -1.),
        GlowShape::Corners => (-HALF, -HALF),
        GlowShape::Whole => (1., 0.),
    }
}

/// How long the arrow of a light is that is so `strong`, in pixels.
#[must_use]
pub fn long(strong: Percent) -> f32 {
    LONG.0 + LONG.1 * strong.share()
}

/// How strong a light of `shape` is whose arrow is dragged to `end`, so many pixels across and down from where it
/// begins.
#[must_use]
pub fn strong(shape: GlowShape, end: (f32, f32)) -> Percent {
    let way = toward(shape);
    let far = end.0 * way.0 + end.1 * way.1;
    Percent::new(saturating_u8(((far - LONG.0) / LONG.1 * 100.).round().clamp(0., 100.)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_light_has_the_shape_of_the_place_it_is_dragged_to() {
        for shape in GlowShape::ALL {
            assert_eq!(nearest(place(*shape), 1.6), *shape);
        }
        assert_eq!(nearest((0.45, 0.1), 1.6), GlowShape::Lamp);
        assert_eq!(nearest((0.1, 0.9), 1.6), GlowShape::Horizon);
        assert_eq!(nearest((0.95, 0.7), 1.6), GlowShape::Corners);
    }

    #[test]
    fn its_arrow_is_as_long_as_it_is_strong() {
        for shape in GlowShape::ALL {
            let way = toward(*shape);
            assert!((way.0.hypot(way.1) - 1.).abs() < 1e-6, "{shape:?}");
            for strength in [0, 1, 50, 100] {
                let strength = Percent::new(strength);
                let far = long(strength);
                assert_eq!(strong(*shape, (way.0 * far, way.1 * far)), strength, "{shape:?}");
            }
            assert_eq!(strong(*shape, (-way.0 * 90., -way.1 * 90.)), Percent::NONE);
        }
    }
}
