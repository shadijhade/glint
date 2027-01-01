//! How the numbers of a model read: its dimensions, its surface and what it holds.

use crate::model::measure::Bounds;
use crate::model::placed::Frame;
use crate::model::{Up, Vector};
use glint_num::saturating_usize;
use glint_plugin::{format, js, say};

/// How wide, deep and high something is as it stands, in millimeters.
#[must_use]
pub fn sides_of(bounds: &Bounds, frame: Frame) -> Vector {
    let [x, y, z] = bounds.size().map(|side| side * frame.unit);
    if frame.up == Up::Z { [x, y, z] } else { [x, z, y] }
}

/// The three sides of something, given in millimeters: "120 × 80 × 35 mm". What is large is in meters.
#[must_use]
pub fn sides_text(sides: Vector) -> String {
    let most = sides.into_iter().fold(f64::NEG_INFINITY, js::larger);
    let is_large = as_shown(most) >= 1_000.0;
    let unit = if is_large { 1_000.0 } else { 1.0 };
    let digits = digits_for(most / unit);
    let [width, depth, height] = sides.map(|side| format::number(side / unit, digits));
    if is_large {
        say!(
            "{width} × {depth} × {height} m",
            width = width,
            depth = depth,
            height = height
        )
    } else {
        say!(
            "{width} × {depth} × {height} mm",
            width = width,
            depth = depth,
            height = height
        )
    }
}

/// A surface that is given in square millimeters.
#[must_use]
pub fn surface_text(surface: f64) -> String {
    if as_shown(surface) >= 1e6 {
        say!("{number} m²", number = rounded(surface / 1e6))
    } else if as_shown(surface) < 100.0 {
        say!("{number} mm²", number = rounded(surface))
    } else {
        say!("{number} cm²", number = rounded(surface / 100.0))
    }
}

/// What something holds, given in cubic millimeters.
#[must_use]
pub fn volume_text(volume: f64) -> String {
    if as_shown(volume) >= 1e9 {
        say!("{number} m³", number = rounded(volume / 1e9))
    } else if as_shown(volume) < 1_000.0 {
        say!("{number} mm³", number = rounded(volume))
    } else {
        say!("{number} cm³", number = rounded(volume / 1_000.0))
    }
}

/// A number with the digits that are shown of it. In some files a box of 1 cm³ has 999.99994 mm³.
fn as_shown(number: f64) -> f64 {
    js::precise(number, 4)
}

/// A number with about four digits, whatever its size is.
#[must_use]
pub fn rounded(number: f64) -> String {
    format::number(number, digits_for(number))
}

/// How many decimals a number needs for about four digits in all.
fn digits_for(number: f64) -> usize {
    if number > 0.0 {
        saturating_usize((3.0 - number.log10().floor()).clamp(0.0, 8.0))
    } else {
        8
    }
}
