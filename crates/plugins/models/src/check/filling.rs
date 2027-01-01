//! Finds the triangles that fill a hole.

use super::area::area_of;
use super::edges::{Edges, next_of};
use super::mesh::Mesh;
use crate::memory::filled;
use crate::model::polygon::Cutter;
use crate::model::small;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// Around a hole with more edges than this, not all ways to fill it are compared.
const FEW: usize = 64;

/// Fills holes in a mesh so that the new surface is as small as it can be: that is flat, or goes on around an edge.
pub struct Filler {
    points: Arc<Vec<f32>>,
    edges: Edges,
    cutter: Cutter,
}

impl Filler {
    /// One for the holes of a `mesh`.
    pub fn of(mesh: &Mesh) -> Done<Self> {
        Ok(Self {
            points: Arc::clone(&mesh.points),
            edges: Edges::of(mesh)?,
            cutter: Cutter::default(),
        })
    }

    /// Which corners of a `ring` of points are joined to triangles: three places in the ring for each.
    pub fn fill(&mut self, ring: &[u32]) -> Done<Vec<usize>> {
        let edges = &self.edges;
        let is_there = |one: u32, other: u32| edges.between(one, other).next().is_some();
        // Two holes can have the same two points, and only one of them can have the edge between those.
        let is_taken = |one: u32, other: u32| edges.is_new(one, other) || is_there(one, other);
        let small = if ring.len() > FEW {
            None
        } else if let Some(corners) = least_area(&self.points, ring, is_taken)? {
            Some(corners)
        } else {
            least_area(&self.points, ring, is_there)?
        };
        let corners = match small {
            Some(corners) => corners,
            None => self.cutter.cut(ring, &self.points)?.to_vec(),
        };
        for at in 0..corners.len() {
            self.edges.add(ring[corners[at]], ring[corners[next_of(at)]]);
        }
        Ok(corners)
    }
}

/// Tries all ways to cut a small ring into triangles. What is best for a part of it, is part of the best for more.
/// `is_taken` says whether an edge between two points would be one too many.
fn least_area(points: &[f32], ring: &[u32], is_taken: impl Fn(u32, u32) -> bool) -> Done<Option<Vec<usize>>> {
    let count = ring.len();
    // How small the part of the ring between two corners can be, and the corner of the triangle at its edge.
    let mut least = filled(count * count, 0.0)?;
    let mut thirds = filled(count * count, 0_u32)?;
    for span in 2..count {
        for from in 0..count - span {
            let to = from + span;
            let part = from * count + to;
            least[part] = f64::INFINITY;
            if span < count - 1 && is_taken(ring[from], ring[to]) {
                continue;
            }
            for third in from + 1..to {
                let rest = least[from * count + third] + least[third * count + to];
                let area = rest + area_of(points, [ring[from], ring[third], ring[to]]);
                if area < least[part] {
                    least[part] = area;
                    thirds[part] = small(third);
                }
            }
        }
    }
    if least[count - 1] == f64::INFINITY {
        return Ok(None);
    }
    let mut corners = Vec::new();
    let mut left = vec![(0, count - 1)];
    while let Some((from, to)) = left.pop() {
        if to - from >= 2 {
            let third = thirds[from * count + to] as usize;
            corners.extend([from, third, to]);
            left.extend([(third, to), (from, third)]);
        }
    }
    Ok(Some(corners))
}
