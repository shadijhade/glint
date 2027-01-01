//! Closes holes with triangles between the edges around them.

use super::area::{flat_size, surfaces_of};
use super::edges::Rings;
use super::filling::Filler;
use super::holes::{Hole, each_hole, open_edges_of};
use super::mesh::Mesh;
use super::shells::{Groups, shells_of};
use crate::memory::{extend, filled, push};
use glint_plugin::fault::Done;
use std::sync::Arc;

/// A hole with more edges than this isn't closed. It would take too long, and nobody could say what belongs there.
const MOST_EDGES: usize = 20_000;

/// A part that is open to more than so much of its surface has no inside. It is a sheet, as a landscape can be.
const SHEET: f64 = 0.6;

/// A sheet that is less than so much of all the surface is a scrap, as the last triangle of something that is gone. When there
/// are many, all of them together are the leaves of a tree, and stay.
const SCRAP: f64 = 0.01;
const SCRAPS: f64 = 0.04;

/// Closes the holes of a mesh as far as that can be done, and takes out its scraps.
pub fn without_holes(mesh: &Mesh, rings: &Rings) -> Done<Option<Mesh>> {
    let open = open_edges_of(rings)?;
    if open.is_empty() {
        return Ok(None);
    }
    let shells = shells_of(rings)?;
    let sheets = Sheets::in_mesh(mesh, &shells, &open)?;
    let mut filler = Filler::of(mesh)?;
    let (mut triangles, mut sources) = (Vec::new(), Vec::new());
    each_hole(mesh, &open, |hole| {
        let is_odd = hole.is_along.contains(&false) || hole.edges.len() > MOST_EDGES;
        if is_odd || sheets.is_sheet(shell_at(&shells, hole)) {
            return Ok(());
        }
        // What closes it goes along each edge the other way than the triangle that is there.
        let ring: Vec<u32> = hole.points.iter().rev().copied().collect();
        for corner in filler.fill(&ring)? {
            push(&mut triangles, ring[corner])?;
            push(
                &mut sources,
                mesh.sources[hole.edges[hole.edges.len() - 1 - corner] as usize],
            )?;
        }
        Ok(())
    })?;
    let is_out: Vec<bool> = shells.of.iter().map(|shell| sheets.is_scrap(*shell as usize)).collect();
    let left = mesh.without(&is_out)?;
    if triangles.is_empty() {
        return Ok(left);
    }
    let left = left.as_ref().unwrap_or(mesh);
    let added = |numbers: &[u32], more: &[u32]| {
        let mut all = Vec::new();
        extend(&mut all, numbers)?;
        extend(&mut all, more)?;
        Done::Ok(Arc::new(all))
    };
    Ok(Some(Mesh {
        points: Arc::clone(&mesh.points),
        triangles: added(&left.triangles, &triangles)?,
        sources: added(&left.sources, &sources)?,
    }))
}

fn shell_at(shells: &Groups, hole: &Hole) -> usize {
    shells.of[hole.edges[0] as usize / 3] as usize
}

/// Tells which shells have no inside, by how large their surface is and how large their holes are.
struct Sheets {
    surfaces: Vec<f64>,
    openness: Vec<f64>,
    /// How large a scrap is at most.
    scrap: Option<f64>,
}

impl Sheets {
    fn in_mesh(mesh: &Mesh, shells: &Groups, open: &[u32]) -> Done<Self> {
        let mut openness = filled(shells.count, 0.0)?;
        each_hole(mesh, open, |hole| {
            openness[shell_at(shells, hole)] += flat_size(&mesh.points, &hole.points);
            Ok(())
        })?;
        let surfaces = surfaces_of(mesh, shells)?;
        let all = surfaces.iter().fold(0.0, |sum, surface| sum + surface);
        let mut sheets = Self {
            surfaces,
            openness,
            scrap: Some(all * SCRAP),
        };
        let small = (0..shells.count).filter(|shell| sheets.is_scrap(*shell));
        let small = small.fold(0.0, |sum, shell| sum + sheets.surfaces[shell]);
        if small.is_nan() || small >= all * SCRAPS {
            sheets.scrap = None;
        }
        Ok(sheets)
    }

    fn is_sheet(&self, shell: usize) -> bool {
        self.openness[shell] > self.surfaces[shell] * SHEET
    }

    fn is_scrap(&self, shell: usize) -> bool {
        self.is_sheet(shell) && self.scrap.is_some_and(|most| self.surfaces[shell] < most)
    }
}
