//! The triangles of a model while they are checked and mended.

use crate::memory::{extend, filled};
use crate::model::{Model, small};
use glint_plugin::fault::Done;
use std::sync::Arc;

/// Triangles between points.
#[derive(Debug, Clone)]
pub struct Mesh {
    /// Three numbers for each point.
    pub points: Arc<Vec<f32>>,
    /// Three points for each triangle, by their numbers.
    pub triangles: Arc<Vec<u32>>,
    /// For each corner the one of the model that it comes from. It has the color of that, and all else.
    pub sources: Arc<Vec<u32>>,
}

impl Mesh {
    /// The triangles of a `model`.
    pub fn of(model: &Model) -> Done<Self> {
        let mut sources = filled(model.triangles.len(), 0_u32)?;
        for (corner, source) in sources.iter_mut().enumerate() {
            *source = small(corner);
        }
        Ok(Self {
            points: Arc::clone(&model.points),
            triangles: Arc::clone(&model.triangles),
            sources: Arc::new(sources),
        })
    }

    /// How many triangles there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.triangles.len() / 3
    }

    /// How many points there are.
    #[must_use]
    pub fn points(&self) -> usize {
        self.points.len() / 3
    }

    /// What is left of it without the triangles that are `out`. Where none is, it is nothing.
    pub fn without(&self, out: &[bool]) -> Done<Option<Self>> {
        if !out.contains(&true) {
            return Ok(None);
        }
        let left = |of: &[u32]| {
            let mut left = Vec::new();
            for (corners, _) in of.as_chunks::<3>().0.iter().zip(out).filter(|(_, is_out)| !**is_out) {
                extend(&mut left, corners)?;
            }
            Done::Ok(Arc::new(left))
        };
        Ok(Some(Self {
            points: Arc::clone(&self.points),
            triangles: left(&self.triangles)?,
            sources: left(&self.sources)?,
        }))
    }
}

/// How many of them are so.
#[must_use]
pub fn count_of(are: &[bool]) -> usize {
    are.iter().filter(|is| **is).count()
}
