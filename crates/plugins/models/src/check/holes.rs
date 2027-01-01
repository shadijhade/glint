//! The holes in a surface: the edges around them that only one triangle has, one after another.

use super::edges::{Rings, next_of};
use super::mesh::Mesh;
use crate::memory::{extend, filled, push};
use crate::model::normals::Around;
use crate::model::small;
use glint_plugin::fault::Done;

/// A hole.
#[derive(Debug, Clone, Default)]
pub struct Hole {
    /// The points around it, in the order in which one comes to them.
    pub points: Vec<u32>,
    /// The edge that begins at each of these.
    pub edges: Vec<u32>,
    /// Which of them go this way around. On a surface that faces one way, all of them do, or none.
    pub is_along: Vec<bool>,
}

/// The edges that only one triangle has.
pub fn open_edges_of(rings: &Rings) -> Done<Vec<u32>> {
    let mut open = Vec::new();
    for edge in (0..rings.len()).filter(|edge| rings.is_open(*edge)) {
        push(&mut open, small(edge))?;
    }
    Ok(open)
}

/// Follows the `open` edges of a mesh, and has `take` look at each hole once one is around it. Leaves and grass have a million
/// of them, so whoever needs them twice asks for them twice, and nobody keeps them.
pub fn each_hole(mesh: &Mesh, open: &[u32], mut take: impl FnMut(&Hole) -> Done) -> Done {
    let mut ends = Vec::new();
    for edge in open {
        let edge = *edge as usize;
        extend(&mut ends, &[mesh.triangles[edge], mesh.triangles[next_of(edge)]])?;
    }
    let around = Around::each(mesh.points(), &ends)?;
    let mut is_used = filled(open.len(), false)?;
    // Where each point stands in the way so far, and 1.
    let mut stands = filled(mesh.points(), 0_u32)?;
    let mut way = Hole::default();
    for first in 0..open.len() {
        let mut next = Some(first).filter(|first| !is_used[*first]);
        let mut point = ends[first * 2];
        while let Some(edge) = next {
            let is_along = ends[edge * 2] == point;
            is_used[edge] = true;
            push(&mut way.points, point)?;
            push(&mut way.edges, open[edge])?;
            push(&mut way.is_along, is_along)?;
            stands[point as usize] = small(way.points.len());
            point = ends[edge * 2 + usize::from(is_along)];
            // Where one comes to a point again, a hole is closed.
            if let Some(begin) = (stands[point as usize] as usize).checked_sub(1) {
                let hole = Hole {
                    points: way.points.split_off(begin),
                    edges: way.edges.split_off(begin),
                    is_along: way.is_along.split_off(begin),
                };
                for passed in &hole.points {
                    stands[*passed as usize] = 0;
                }
                take(&hole)?;
            }
            next = onward_from(around.of(point as usize), &is_used);
        }
        for passed in way.points.drain(..) {
            stands[passed as usize] = 0;
        }
        way.edges.clear();
        way.is_along.clear();
    }
    Ok(())
}

/// An edge at a point that nobody has gone along: one that begins there, or else one that ends there. The `ends` of the edges
/// are two for each.
fn onward_from(ends: &[u32], is_used: &[bool]) -> Option<usize> {
    let mut other = None;
    for end in ends {
        let edge = (*end >> 1) as usize;
        if is_used[edge] {
            continue;
        }
        if end.is_multiple_of(2) {
            return Some(edge);
        }
        other = Some(edge);
    }
    other
}
