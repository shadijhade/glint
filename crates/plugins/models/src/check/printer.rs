//! Whether there is room for a model in a printer, and how much plastic it takes. All lengths are in millimeters.

use crate::model::Vector;

/// How large a thing can be that a printer makes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// From left to right.
    pub width: f64,
    /// From front to back.
    pub depth: f64,
    /// From the plate up.
    pub height: f64,
}

/// How a model fits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fit {
    /// As it stands.
    Standing,
    /// On another of its sides.
    Lying,
    /// Only when it is as small as this part of its size.
    Part(f64),
}

/// How a model with these `sides` fits into a `room`.
#[must_use]
pub fn fit_of(sides: Vector, room: &Room) -> Fit {
    let [wide, deep, high] = sides;
    let Room { width, depth, height } = *room;
    // On the plate it can be turned by a quarter.
    let part = (width / wide)
        .min(depth / deep)
        .min(height / high)
        .max((width / deep).min(depth / wide).min(height / high));
    if part >= 1.0 {
        return Fit::Standing;
    }
    let sorted = |mut sides: Vector| {
        sides.sort_by(f64::total_cmp);
        sides
    };
    let (sides, room) = (sorted(sides), sorted([width, depth, height]));
    if sides.iter().zip(room).all(|(side, room)| *side <= room) {
        Fit::Lying
    } else {
        Fit::Part(part)
    }
}

/// The usual plastics, and how many grams a cubic centimeter of each has.
pub const PLASTICS: [(&str, f64); 6] = [
    ("PLA", 1.24),
    ("PETG", 1.27),
    ("ABS", 1.04),
    ("ASA", 1.07),
    ("TPU", 1.21),
    ("PA", 1.14),
];

/// How thick a slicer makes walls, floors and roofs unless it is told otherwise.
const WALL: f64 = 0.85;

/// How thick the filament is that nearly all printers take.
const FILAMENT: f64 = 1.75;

/// How much plastic goes into a model with this `surface` and `volume`, when its inside is filled to a part of 1.
#[must_use]
pub fn plastic_in(surface: f64, volume: f64, filling: f64) -> f64 {
    let walls = (surface * WALL).min(volume);
    walls + (volume - walls) * filling
}

/// How many grams so much of a plastic has, which weighs so much for each cubic centimeter.
#[must_use]
pub fn weight_of(volume: f64, density: f64) -> f64 {
    (volume / 1_000.0) * density
}

/// How many meters of filament it is.
#[must_use]
pub fn length_of(volume: f64) -> f64 {
    let half = FILAMENT / 2.0;
    volume / (std::f64::consts::PI * (half * half)) / 1_000.0
}
