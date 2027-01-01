//! Which triangles hang together by their edges.

use super::edges::Rings;
use super::holes::Hole;
use crate::memory::filled;
use crate::model::small;
use glint_plugin::fault::Done;
use std::collections::HashSet;

/// The triangles in groups that are numbered from 0 on.
#[derive(Debug, Clone)]
pub struct Groups {
    /// The number of the group of each triangle.
    pub of: Vec<u32>,
    /// How many groups there are.
    pub count: usize,
}

/// Pieces of a surface, within which it is known which triangles face the same way.
#[derive(Debug, Clone)]
pub struct Pieces {
    /// The pieces.
    pub groups: Groups,
    /// Whether each triangle faces the other way than the first one of its piece.
    pub is_turned: Vec<bool>,
}

/// The loose parts of a model: triangles that hang together by whatever edges.
pub fn shells_of(rings: &Rings) -> Done<Groups> {
    grouped(rings, |_, _| true)
}

/// The edges around holes as rings. One side of a slit has other points than the other.
#[derive(Debug, Default)]
pub struct Linked {
    rings: Option<Rings>,
    is_against: HashSet<u32>,
}

impl Linked {
    /// Makes a ring of the edges around a `hole`, in what are else the `rings`.
    pub fn link(&mut self, rings: &Rings, hole: &Hole) {
        let linked = self.rings.get_or_insert_with(|| rings.clone());
        for (at, edge) in hole.edges.iter().enumerate() {
            linked.0[*edge as usize] = hole.edges[(at + 1) % hole.edges.len()];
            if !hole.is_along[at] {
                self.is_against.insert(*edge);
            }
        }
    }
}

/// The pieces of a model: triangles that hang together by edges that no third one has, or over a hole that is `linked`.
pub fn pieces_of(triangles: &[u32], rings: &Rings, linked: &Linked) -> Done<Pieces> {
    let mut is_turned = filled(rings.len() / 3, false)?;
    let is_against = |edge: usize| linked.is_against.contains(&small(edge));
    let groups = grouped(linked.rings.as_ref().unwrap_or(rings), |edge, other| {
        if rings.is_crowded(edge) {
            return false;
        }
        // Two that face the same way go along their edge in opposite directions, and around a hole in the same.
        let is_same = if rings.is_open(edge) {
            is_against(edge) == is_against(other)
        } else {
            triangles[edge] != triangles[other]
        };
        is_turned[other / 3] = is_turned[edge / 3] == is_same;
        true
    })?;
    Ok(Pieces { groups, is_turned })
}

/// Goes from triangle to triangle, over each edge that `goes_over` lets through to the other one in its ring.
fn grouped(rings: &Rings, mut goes_over: impl FnMut(usize, usize) -> bool) -> Done<Groups> {
    let triangles = rings.len() / 3;
    // While this runs, 0 is a triangle that nobody has come to.
    let mut of = filled(triangles, 0_u32)?;
    let mut waiting: Vec<u32> = Vec::new();
    let mut count = 0;
    for first in 0..triangles {
        if of[first] != 0 {
            continue;
        }
        count += 1;
        of[first] = count;
        waiting.push(small(first));
        while let Some(triangle) = waiting.pop() {
            let begin = triangle as usize * 3;
            for edge in begin..begin + 3 {
                for other in rings.others(edge) {
                    let next = other / 3;
                    if of[next] == 0 && goes_over(edge, other) {
                        of[next] = count;
                        crate::memory::push(&mut waiting, small(next))?;
                    }
                }
            }
        }
    }
    for group in &mut of {
        *group -= 1;
    }
    Ok(Groups {
        of,
        count: count as usize,
    })
}
