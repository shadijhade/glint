//! Closes cracks: gaps between triangles whose points are nearly the same, as when a program has rounded them.

use super::edges::{Rings, next_of};
use super::holes::open_edges_of;
use super::mesh::Mesh;
use crate::memory::{filled, push};
use crate::model::leaders::{join, leader_of, leaders_of};
use crate::model::points::{NOWHERE, Points};
use crate::model::sorted::sorted_by;
use crate::model::{place_of, small, way};
use crate::pause::Pause;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::math;
use std::sync::Arc;

/// Two near points are in the same cell of a grid, or of one that is moved by half a cell in some direction.
const GRIDS: u32 = 8;

/// Joins the points of open edges that are nearer to each other than `reach`, but none of two parts. `part_of` is the part of
/// each triangle of the model.
pub fn without_cracks(mesh: &Mesh, rings: &Rings, part_of: &[u32], reach: f64, pause: Pause<'_>) -> Done<Option<Mesh>> {
    let open = open_edges_of(rings)?;
    if open.is_empty() {
        return Ok(None);
    }
    let mut leaders = leaders_of(mesh.points())?;
    let mut parts = filled(mesh.points(), 0_u32)?;
    let mut is_at_rim = filled(mesh.points(), false)?;
    for edge in open {
        for corner in [edge as usize, next_of(edge as usize)] {
            let point = mesh.triangles[corner] as usize;
            is_at_rim[point] = true;
            parts[point] = part_of[mesh.sources[corner] as usize / 3];
        }
    }
    let (mut found, mut part_of_point) = (Vec::new(), Vec::new());
    for (point, part) in parts.iter().enumerate().filter(|(point, _)| is_at_rim[*point]) {
        push(&mut found, small(point))?;
        push(&mut part_of_point, *part)?;
    }
    let count = part_of_point.iter().max().map_or(0, |part| *part as usize + 1);
    let mut rim = sorted_by(&part_of_point, None, count)?;
    for point in &mut rim {
        *point = found[*point as usize];
    }
    for moved in 0..GRIDS {
        pause(f64::from(moved), f64::from(GRIDS))?;
        join_cells(&mesh.points, &rim, &mut leaders, &parts, reach, moved)?;
    }
    let mut triangles = filled(mesh.triangles.len(), 0_u32)?;
    for (point, own) in triangles.iter_mut().zip(mesh.triangles.iter()) {
        *point = leader_of(&mut leaders, *own);
    }
    Ok(Some(Mesh {
        triangles: Arc::new(triangles),
        ..mesh.clone()
    }))
}

/// Joins the points in `rim` that share a cell, in a grid that is moved along x, y and z where `moved` has a bit. Those of one
/// part stand together there, and each part has cells of its own.
fn join_cells(points: &[f32], rim: &[u32], leaders: &mut [u32], parts: &[u32], reach: f64, moved: u32) -> Done {
    let mut grid = Points::default();
    // The first point in each cell, and that in the one that is nowhere: when all points are at one place, each is there.
    let (mut firsts, mut nowhere) = (Vec::new(), None);
    let shift = [0, 1, 2].map(|axis| nearest_f64((moved >> axis) & 1) / 2.0);
    let scale = 1.0 / (reach * 2.0);
    let mut last = None;
    for point in rim {
        let own = parts[*point as usize];
        if last != Some(own) {
            grid.begin_part();
        }
        last = Some(own);
        let place = place_of(points, *point);
        let cell = grid.add(std::array::from_fn(|axis| (place[axis] * scale + shift[axis]).floor()))?;
        let first = if cell == NOWHERE {
            *nowhere.get_or_insert(*point)
        } else {
            if cell as usize == firsts.len() {
                push(&mut firsts, *point)?;
            }
            firsts[cell as usize]
        };
        if math::hypot(&way(place, place_of(points, first))) <= reach {
            join(leaders, first, *point);
        }
    }
    Ok(())
}
