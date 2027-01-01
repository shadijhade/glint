//! What is wrong with a model that is to be printed.

use super::doubles::Clean;
use super::edges::{Rings, next_of};
use super::holes::{each_hole, open_edges_of};
use super::mesh::Mesh;
use super::shells::shells_of;
use super::sides::wrong_sides_of;
use super::slivers::{slivers_in, thinnest};
use crate::memory::{extend, filled, push};
use crate::model::measure::{Bounds, content_of};
use crate::model::{Model, Vector, place_of, small, three, way};
use crate::pause::{Pause, within};
use glint_num::{nearest_f32, nearest_f64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{math, say};

/// How many faults of each kind there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Counts {
    /// How many holes.
    pub holes: usize,
    /// How many triangles face the wrong way.
    pub turned: usize,
    /// How many edges more than two triangles share.
    pub crowded: usize,
    /// How many triangles are there already.
    pub doubles: usize,
    /// How many triangles have no area.
    pub empty: usize,
    /// How many parts there are that don't hang together. That is no fault.
    pub loose: usize,
}

/// The faults, where they are, and what is measured without the triangles that aren't needed.
#[derive(Debug, Clone)]
pub struct Faults {
    /// How many there are.
    pub counts: Counts,
    /// How large the surface is.
    pub surface: f64,
    /// How much is in it.
    pub volume: f64,
    /// 1 for each triangle of the model that faces the wrong way.
    pub is_turned: Vec<u32>,
    /// Where the edges of the holes begin and end: six numbers for each.
    pub open_edges: Vec<f32>,
    /// The same of the crowded ones.
    pub crowded_edges: Vec<f32>,
    /// The middle of each hole, and how far it reaches from there.
    pub holes_at: Vec<[f32; 4]>,
}

/// The most triangles that are checked. To mend more of them takes more memory than a plugin has.
const MOST: usize = 6_000_000;

/// The most holes whose places are kept, and the most edges. Nobody can tell more apart in a picture.
const MOST_PLACES: usize = 1_000;
const MOST_EDGES: usize = 50_000;

impl Counts {
    /// Whether a printer can make something of it: a slicer has to know what is inside.
    #[must_use]
    pub const fn is_sound(&self) -> bool {
        self.holes + self.turned + self.crowded == 0
    }

    /// Whether there is anything that can be mended.
    #[must_use]
    pub const fn is_mendable(&self) -> bool {
        self.holes + self.turned + self.doubles + self.empty > 0
    }
}

/// What is wrong with a `model`.
pub fn faults_of(model: &Model, pause: Pause<'_>) -> Done<Faults> {
    if model.count() > MOST {
        return Err(Fault::said(say!(
            "It can't be checked for holes, as it has more than {n} triangles",
            n = MOST
        )));
    }
    let clean = Clean::of(Mesh::of(model)?)?;
    let (mesh, rings) = (&clean.mesh, &clean.rings);
    let bounds = Bounds::of(model);
    let slivers = slivers_in(mesh, thinnest(bounds.longest()))?.len();
    if slivers == mesh.count() {
        return Err(Fault::said(say!(
            "None of its triangles has an area, so there is no surface that could be printed"
        )));
    }
    pause(1.0, 4.0)?;
    let is_wrong = wrong_sides_of(mesh, rings, &within(pause, 0.25, 0.5))?;
    pause(2.0, 4.0)?;
    let open = open_edges_of(rings)?;
    let crowded = crowded_in(rings)?;
    let (mut holes, mut holes_at) = (0, Vec::new());
    each_hole(mesh, &open, |hole| {
        holes += 1;
        if holes <= MOST_PLACES {
            holes_at.push(place_around(&mesh.points, &hole.points));
        }
        Ok(())
    })?;
    pause(3.0, 4.0)?;
    let mut is_turned = filled(model.count(), 0_u32)?;
    for (number, is_wrong) in is_wrong.iter().enumerate() {
        is_turned[mesh.sources[number * 3] as usize / 3] = u32::from(*is_wrong);
    }
    let (surface, volume) = content_of(&mesh.points, &mesh.triangles, bounds.middle(), |number| {
        is_wrong[number]
    });
    Ok(Faults {
        counts: Counts {
            holes,
            // Of two sides at one place, one faces inwards.
            turned: is_wrong
                .iter()
                .zip(&clean.had_back)
                .filter(|(is, had_back)| **is || **had_back)
                .count(),
            crowded: crowded.len(),
            doubles: clean.doubles,
            empty: clean.empty + slivers,
            loose: shells_of(rings)?.count,
        },
        surface,
        volume,
        is_turned,
        open_edges: ends_of(mesh, &open)?,
        crowded_edges: ends_of(mesh, &crowded)?,
        holes_at,
    })
}

/// One edge of each ring of more than two.
fn crowded_in(rings: &Rings) -> Done<Vec<u32>> {
    let mut crowded = Vec::new();
    for edge in (0..rings.len()).filter(|edge| rings.is_crowded(*edge)) {
        if rings.others(edge).all(|other| other > edge) {
            push(&mut crowded, small(edge))?;
        }
    }
    Ok(crowded)
}

fn ends_of(mesh: &Mesh, edges: &[u32]) -> Done<Vec<f32>> {
    let step = edges.len().div_ceil(MOST_EDGES).max(1);
    let mut ends = Vec::new();
    for edge in edges.iter().step_by(step) {
        for corner in [*edge as usize, next_of(*edge as usize)] {
            extend(&mut ends, &three(&mesh.points, mesh.triangles[corner] as usize * 3))?;
        }
    }
    Ok(ends)
}

/// The middle of the points around a hole, and how far the furthest is from there.
fn place_around(points: &[f32], ring: &[u32]) -> [f32; 4] {
    let places = || ring.iter().map(|point| place_of(points, *point));
    let middle: Vector =
        std::array::from_fn(|axis| places().fold(0.0, |sum, place| sum + place[axis]) / nearest_f64(ring.len()));
    let far = places()
        .map(|place| math::hypot(&way(middle, place)))
        .fold(0.0, f64::max);
    let [x, y, z] = middle;
    [x, y, z, far].map(nearest_f32)
}
