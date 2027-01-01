//! How large a model is, in its own unit.

use super::{Model, Vector, cross, dot, length, place_of, way};
use glint_plugin::js;

/// The box around something, along x, y and z from the origin of the model. It gets larger with each place that has to be
/// in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Its smallest x, y and z.
    pub low: Vector,
    /// Its largest ones.
    pub high: Vector,
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            low: [f64::INFINITY; 3],
            high: [f64::NEG_INFINITY; 3],
        }
    }
}

impl Bounds {
    /// The box around the points of a `model`.
    #[must_use]
    pub fn of(model: &Model) -> Self {
        Self::around(&model.points)
    }

    /// The box around `points`, three numbers for each.
    #[must_use]
    pub fn around(points: &[f32]) -> Self {
        let mut bounds = Self::default();
        for place in points.as_chunks::<3>().0 {
            bounds.add(place.map(f64::from));
        }
        bounds
    }

    /// Makes it as large as it has to be for `place` to be in it. One that lies nowhere changes nothing.
    pub fn add(&mut self, place: Vector) {
        if !(place[0] + place[1] + place[2]).is_finite() {
            return;
        }
        for (axis, along) in place.into_iter().enumerate() {
            if along < self.low[axis] {
                self.low[axis] = along;
            }
            if along > self.high[axis] {
                self.high[axis] = along;
            }
        }
    }

    /// Whether there is nothing in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.low[0] > self.high[0]
    }

    /// How long it is along x, y and z.
    #[must_use]
    pub fn size(&self) -> Vector {
        way(self.low, self.high)
    }

    /// Where its middle is.
    #[must_use]
    pub fn middle(&self) -> Vector {
        std::array::from_fn(|axis| self.low[axis].midpoint(self.high[axis]))
    }

    /// How long its longest side is.
    #[must_use]
    pub fn longest(&self) -> f64 {
        self.size().into_iter().fold(f64::NEG_INFINITY, js::larger)
    }
}

/// How far that of the `points` is away from the `middle` that is furthest from it.
#[must_use]
pub fn reach_of(points: &[f32], middle: Vector) -> f64 {
    let mut most = 0.0;
    for place in points.as_chunks::<3>().0 {
        let way = way(middle, place.map(f64::from));
        most = js::larger(most, dot(way, way));
    }
    most.sqrt()
}

/// How large the surface between some `points` is, and how much is in it. The second is right only for one that is closed,
/// seen from `middle`. The triangles for which `is_turned` is true by their numbers face the wrong way.
#[must_use]
pub fn content_of(points: &[f32], triangles: &[u32], middle: Vector, is_turned: impl Fn(usize) -> bool) -> (f64, f64) {
    let (mut surface, mut volume) = (0.0, 0.0);
    for (number, corners) in triangles.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] = corners.map(|corner| place_of(points, corner));
        let face = cross(way(a, b), way(a, c));
        surface += length(face);
        let more = dot(way(middle, a), face);
        volume += if is_turned(number) { -more } else { more };
    }
    (surface / 2.0, volume / 6.0)
}
