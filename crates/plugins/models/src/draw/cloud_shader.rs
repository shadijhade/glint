//! Says what color a point of a cloud has: its own, or one by how high it is.

use super::light::{BRIGHT, brightness};
use super::paint::Shades;
use crate::model::{Model, Vector};
use glint_num::{nearest_f32, nearest_f64, saturating_usize};
use std::sync::LazyLock;

/// The colors from the lowest point up to the highest.
const HEIGHTS: [Vector; 5] = [
    [0.21, 0.35, 0.58],
    [0.27, 0.62, 0.65],
    [0.62, 0.78, 0.5],
    [0.95, 0.77, 0.42],
    [0.9, 0.42, 0.35],
];

/// The same in 256 steps, as brightnesses.
static RAMP: LazyLock<[[f32; 3]; 256]> = LazyLock::new(|| {
    std::array::from_fn(|step| {
        let place = (nearest_f64(step) / 255.0) * nearest_f64(HEIGHTS.len() - 1);
        let from = saturating_usize(place).min(HEIGHTS.len() - 2);
        std::array::from_fn(|part| {
            let (low, high) = (HEIGHTS[from][part], HEIGHTS[from + 1][part]);
            nearest_f32(brightness(low + (high - low) * (place - nearest_f64(from))))
        })
    })
});

/// Shades the points of a cloud.
#[derive(Debug, Clone)]
pub struct CloudShader<'a> {
    model: &'a Model,
    /// Which coordinate says how high a point is, where they begin, and how many steps there are for each unit.
    axis: usize,
    low: f64,
    steps: f64,
}

impl<'a> CloudShader<'a> {
    /// One for a model whose points go from `low` up to `high` along an `axis`.
    #[must_use]
    pub fn of(model: &'a Model, axis: usize, low: f64, high: f64) -> Self {
        let size = high - low;
        Self {
            model,
            axis,
            low,
            steps: 255.0 / if size == 0.0 { 1.0 } else { size },
        }
    }
}

impl Shades for CloudShader<'_> {
    fn shade(&mut self, number: usize, _: usize, _: usize) -> [f64; 4] {
        let own = self.model.corners.colors.as_ref().map_or(0, |colors| colors[number]);
        let [red, green, blue] = if own == 0 {
            let along = f64::from(self.model.points[number * 3 + self.axis]);
            RAMP[saturating_usize((along - self.low) * self.steps).min(255)]
        } else {
            let [red, green, blue, _] = own.to_le_bytes();
            [red, green, blue].map(|part| BRIGHT[usize::from(part)])
        };
        let [red, green, blue] = [red, green, blue].map(f64::from);
        [red, green, blue, 1.0]
    }
}
