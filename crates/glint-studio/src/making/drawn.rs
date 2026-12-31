//! The drawings that the studio makes itself: for behind the window, as a tile all over it, and for behind the folder's
//! name.

pub mod dressed;
pub mod maker;
pub mod noise;
pub mod svg;
#[cfg(test)]
mod tests;

use crate::making::record::Record;

pub use dressed::{Side, dressed};
pub use maker::{Maker, Slider, Use};

/// All that can be drawn: first light, landscapes and the sky, then a city and what is made by hand, then plain shapes.
pub static MAKERS: &[&Maker] = &[];

/// The values that the sliders of a maker begin with.
#[must_use]
pub fn usual(maker: &Maker) -> Record<f64> {
    maker.sliders.iter().map(|slider| (slider.id, slider.usual)).collect()
}
