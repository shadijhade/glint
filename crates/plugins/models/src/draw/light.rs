//! The light that a model is seen in. It comes from over the viewer's left shoulder and goes with them, with a softer one
//! from the sky.

use crate::model::Vector;
use glint_num::{nearest_f32, nearest_f64, saturating_u8};
use glint_plugin::{js, math};
use std::sync::LazyLock;

/// Where the light comes from: right, up, and towards the viewer.
pub static KEY: LazyLock<Vector> = LazyLock::new(|| unit([-0.42, 0.62, 0.66]));

/// How far away the lamp is, in radiuses of the model.
pub const FAR: f64 = 3.2;

/// A weak light from the other side, so that no side is flat.
pub static FILL: LazyLock<Vector> = LazyLock::new(|| unit([0.8, 0.05, 0.45]));

fn unit(way: Vector) -> Vector {
    let size = math::hypot(&way);
    way.map(|along| along / size)
}

/// How bright each of the 256 steps of a screen's color is, from 0 to 1.
pub static BRIGHT: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|step| nearest_f32(brightness(nearest_f64(step) / 255.0))));

/// How bright a color is that a screen shows as so much, from 0 to 1.
#[must_use]
pub fn brightness(shown: f64) -> f64 {
    if shown <= 0.04045 {
        shown / 12.92
    } else {
        math::pow((shown + 0.055) / 1.055, 2.4)
    }
}

/// What a screen shows for a brightness from 0 to 1: the other way around.
#[must_use]
pub fn shown_as(bright: f64) -> f64 {
    if bright <= 0.003_130_8 {
        bright * 12.92
    } else {
        1.055 * math::pow(bright, 1.0 / 2.4) - 0.055
    }
}

/// How many steps of brightness there are in [`SHOWN`] from black to white. It goes on for as many.
pub const STEPS: usize = 4_096;

/// From this brightness on, more light makes it less and less brighter, so that no place burns out.
const SOFT: f64 = 0.7;

/// What a screen shows for each step of brightness, from 0 to 255.
pub static SHOWN: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let shown = |step: usize| {
        let own = nearest_f64(step) / nearest_f64(STEPS);
        let over = own - SOFT;
        let bright = if over < 0.0 {
            own
        } else {
            1.0 - (1.0 - SOFT) * math::exp(-over / (1.0 - SOFT))
        };
        saturating_u8(js::round(shown_as(bright) * 255.0))
    };
    (0..STEPS * 2).map(shown).collect()
});
