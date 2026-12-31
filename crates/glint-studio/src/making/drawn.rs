//! The drawings that the studio makes itself: for behind the window, as a tile all over it, and for behind the folder's
//! name.

pub mod bauhaus;
pub mod cells;
pub mod city;
pub mod dressed;
pub mod dunes;
pub mod flow;
pub mod glass;
pub mod halftone;
pub mod hills;
pub mod leaves;
pub mod lights;
pub mod maker;
pub mod metro;
pub mod mountains;
pub mod noise;
pub mod orbits;
pub mod paper;
pub mod paths;
pub mod rain;
pub mod reeds;
pub mod rounds;
pub mod sand;
pub mod stars;
pub mod stitches;
pub mod svg;
pub mod terrazzo;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_land;
#[cfg(test)]
mod tests_made;
pub mod tiles;
pub mod waves;
pub mod weave;

use crate::making::record::Record;

pub use dressed::{Side, dressed};
pub use maker::{Maker, Slider, Use};

/// All that can be drawn: first light, landscapes and the sky, then a city and what is made by hand, then plain shapes.
pub static MAKERS: &[&Maker] = &[
    &lights::LIGHTS,
    &mountains::MOUNTAINS,
    &hills::HILLS,
    &dunes::DUNES,
    &waves::WAVES,
    &reeds::REEDS,
    &leaves::LEAVES,
    &rain::RAIN,
    &sand::SAND,
    &stars::STARS,
    &orbits::ORBITS,
    &city::CITY,
    &metro::METRO,
    &tiles::TILES,
    &glass::GLASS,
    &stitches::STITCHES,
    &weave::WEAVE,
    &terrazzo::TERRAZZO,
    &paper::PAPER,
    &bauhaus::BAUHAUS,
    &flow::FLOW,
    &paths::PATHS,
    &halftone::HALFTONE,
];

/// The values that the sliders of a maker begin with.
#[must_use]
pub fn usual(maker: &Maker) -> Record<f64> {
    maker.sliders.iter().map(|slider| (slider.id, slider.usual)).collect()
}
