//! Colors as four bytes in one number: red in the lowest eight bits, then green, blue, and how solid it is.

use super::{Material, three};
use glint_num::saturating_u8;
use glint_plugin::js;

/// What is black and lets everything through. It has a little red, which nobody sees, as it can't be 0.
const CLEAR: u32 = 1;

/// The color of these four: red, green, blue and how solid. It is never 0, so that this can say that there is none.
#[must_use]
pub fn packed(parts: [u8; 4]) -> u32 {
    u32::from_le_bytes(parts).max(CLEAR)
}

/// The color of these four, each from 0 to 1.
#[must_use]
pub fn color_of(red: f64, green: f64, blue: f64, solid: f64) -> u32 {
    packed([red, green, blue, solid].map(eight))
}

/// The color of a material.
#[must_use]
pub fn color_of_material(material: &Material) -> u32 {
    let [red, green, blue] = material.color.parts();
    color_of(red, green, blue, material.solid)
}

/// A packed `color` that is so `solid` now, from 0 to 1. Where there is none, there is still none.
#[must_use]
pub fn made_solid(color: u32, solid: f64) -> u32 {
    if color == 0 {
        return 0;
    }
    let [red, green, blue, _] = color.to_le_bytes();
    packed([red, green, blue, eight(solid)])
}

/// Whether one of the three corners from `at` on has a color.
#[must_use]
pub fn is_colored(colors: &[u32], at: usize) -> bool {
    three(colors, at) != [0; 3]
}

/// Whether there is a color in these. Some files have room for colors, and nothing in it.
#[must_use]
pub fn has_colors(colors: &[u32]) -> bool {
    colors.iter().any(|color| *color > CLEAR)
}

/// A part of a color from 0 to 1 as a byte. What is no number is none of it.
fn eight(part: f64) -> u8 {
    saturating_u8(js::round(part.clamp(0.0, 1.0) * 255.0))
}
