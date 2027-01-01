//! Puts a cloud of points together while its file is read: what a scanner saw, without triangles between it.

use super::builder::{nothing, origin_of};
use super::colors::has_colors;
use super::{About, Corners, Model, Vector, white};
use crate::memory::{extend, push};
use glint_num::nearest_f32;
use glint_plugin::fault::Done;
use glint_plugin::say;
use std::sync::Arc;

/// The most points that are kept. Of more only some are taken, evenly.
const MOST: u64 = 12_000_000;

/// A cloud that isn't finished.
#[derive(Debug, Default)]
pub struct Cloud {
    places: Vec<f32>,
    colors: Vec<u32>,
    normals: Vec<u32>,
    origin: Vector,
    passed: u64,
    total: u64,
    /// One of so many points is kept.
    step: u64,
}

impl Cloud {
    /// One for a file with so many points.
    #[must_use]
    pub fn new(total: usize) -> Self {
        let total = total as u64;
        Self {
            total,
            step: total.div_ceil(MOST),
            ..Self::default()
        }
    }

    /// Adds a point with its packed color and normal. 0 is where there is none.
    pub fn add(&mut self, place: Vector, color: u32, normal: u32) -> Done {
        self.passed += 1;
        if !self.passed.is_multiple_of(self.step) {
            return Ok(());
        }
        if self.places.is_empty() {
            self.origin = place.map(origin_of);
        }
        let near: [f32; 3] = std::array::from_fn(|axis| nearest_f32(place[axis] - self.origin[axis]));
        if !near.iter().all(|along| along.is_finite()) {
            return Ok(());
        }
        extend(&mut self.places, &near)?;
        push(&mut self.colors, color)?;
        push(&mut self.normals, normal)
    }

    /// The cloud as a model, and what its file says `about` it.
    pub fn finish(self, about: About) -> Done<Model> {
        if self.places.is_empty() {
            return Err(nothing());
        }
        let mut notes = Vec::new();
        if self.step > 1 {
            notes.push(say!(
                "It has {n} points, and one in {step} of them is shown",
                n = self.total,
                step = self.step
            ));
        }
        let some = |list: Vec<u32>, is_some: bool| is_some.then(|| Arc::new(list));
        let (is_colored, is_facing) = (has_colors(&self.colors), self.normals.iter().any(|normal| *normal != 0));
        Ok(Model {
            points: Arc::new(self.places),
            origin: self.origin,
            triangles: Arc::default(),
            parts: Vec::new(),
            materials: vec![white()],
            material_of: None,
            corners: Corners {
                colors: some(self.colors, is_colored),
                normals: some(self.normals, is_facing),
                uvs: None,
            },
            about: About {
                broken: 0,
                notes,
                ..about
            },
        })
    }
}
