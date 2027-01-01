//! Mends a model for printing: closes cracks and holes, turns triangles outwards and takes out those that are none.

use super::closing::without_holes;
use super::cracks::without_cracks;
use super::doubles::Clean;
use super::edges::Rings;
use super::mesh::Mesh;
use super::sides::wrong_sides_of;
use super::slivers::{thinnest, without_lines, without_slivers};
use super::walls::without_walls;
use crate::memory::{extend, filled, push};
use crate::model::measure::Bounds;
use crate::model::parts::part_of_each;
use crate::model::sorted::sorted_by;
use crate::model::used::keep_used;
use crate::model::{Corners, Model, Part, three};
use crate::pause::{Pause, within};
use glint_plugin::fault::Done;
use std::sync::Arc;

/// How far the two sides of a crack are from each other at most, as a part of the model's longest side.
const CRACK: f64 = 5e-5;

/// What is mended can bring up something else, so it is gone over again, up to so many times.
const ROUNDS: u8 = 6;

/// A mesh that is being mended.
struct Mending {
    mesh: Mesh,
    rings: Rings,
}

impl Mending {
    fn of(mesh: Mesh) -> Done<Self> {
        let Clean { mesh, rings, .. } = Clean::of(mesh)?;
        Ok(Self { mesh, rings })
    }

    /// Goes on with the `next` mesh, if there is another one, and says whether there is.
    fn go_on(&mut self, next: Option<Mesh>) -> Done<bool> {
        let Some(next) = next else { return Ok(false) };
        *self = Self::of(next)?;
        Ok(true)
    }
}

/// The mended `model`. What is still wrong with it, [`super::faults::faults_of`] says.
pub fn repaired(model: &Model, pause: Pause<'_>) -> Done<Model> {
    let size = Bounds::of(model).longest();
    let part_of = part_of_each(model)?;
    let mut own = Mending::of(Mesh::of(model)?)?;
    own.go_on(without_cracks(
        &own.mesh,
        &own.rings,
        &part_of,
        size * CRACK,
        &within(pause, 0.1, 0.3),
    )?)?;
    own.go_on(without_lines(&own.mesh, &own.rings, thinnest(size))?)?;
    own.go_on(without_walls(&own.mesh, &own.rings)?)?;
    // Only once it is closed, it is sure what is inside. So it is looked at again after that.
    for round in (0..ROUNDS).map(f64::from) {
        let step = within(pause, 0.4 + round / 20.0, 0.45 + round / 20.0);
        own.go_on(turned_outwards(&own.mesh, &own.rings, &step)?)?;
        step(1.0, 2.0)?;
        if !own.go_on(without_holes(&own.mesh, &own.rings)?)? {
            break;
        }
    }
    for round in (0..ROUNDS).map(f64::from) {
        pause(0.7 + round / 20.0, 1.0)?;
        if !own.go_on(without_slivers(&own.mesh, &own.rings, thinnest(size))?)? {
            break;
        }
    }
    remade(model, &own.mesh, &part_of)
}

fn turned_outwards(mesh: &Mesh, rings: &Rings, pause: Pause<'_>) -> Done<Option<Mesh>> {
    let is_wrong = wrong_sides_of(mesh, rings, &within(pause, 0.0, 0.5))?;
    if !is_wrong.contains(&true) {
        return Ok(None);
    }
    let turned = |of: &[u32]| {
        let mut turned = filled(of.len(), 0_u32)?;
        turned.copy_from_slice(of);
        for (corners, _) in turned
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(&is_wrong)
            .filter(|(_, is_wrong)| **is_wrong)
        {
            corners.swap(1, 2);
        }
        Done::Ok(Arc::new(turned))
    };
    Ok(Some(Mesh {
        points: Arc::clone(&mesh.points),
        triangles: turned(&mesh.triangles)?,
        sources: turned(&mesh.sources)?,
    }))
}

/// The `model` with the triangles of the `mesh`, part by part. Each looks as the one its first corner comes from.
fn remade(model: &Model, mesh: &Mesh, part_of: &[u32]) -> Done<Model> {
    let owner = |number: usize| mesh.sources[number * 3] as usize / 3;
    let mut keys = filled(mesh.count(), 0_u32)?;
    let mut members = filled(model.parts.len(), 0_usize)?;
    for (number, key) in keys.iter_mut().enumerate() {
        *key = part_of[owner(number)];
        members[*key as usize] += 1;
    }
    let order = sorted_by(&keys, None, model.parts.len())?;
    let (mut triangles, mut sources) = (Vec::new(), Vec::new());
    for number in &order {
        let at = *number as usize * 3;
        extend(&mut triangles, &three(&mesh.triangles, at))?;
        extend(&mut sources, &three(&mesh.sources, at))?;
    }
    let mut points = filled(mesh.points.len(), 0.0_f32)?;
    points.copy_from_slice(&mesh.points);
    keep_used(&mut points, &mut triangles)?;
    let mut to = 0;
    let mut parts = Vec::new();
    for (part, members) in model.parts.iter().zip(members) {
        let from = to;
        to += members;
        if to > from {
            parts.push(Part {
                name: part.name.clone(),
                from,
                to,
            });
        }
    }
    let material_of = model.material_of.as_ref().map(|of| {
        let mut own = Vec::new();
        for number in &order {
            push(&mut own, of[owner(*number as usize)])?;
        }
        Done::Ok(Arc::new(own))
    });
    let colors = model.corners.colors.as_ref().map(|colors| {
        let mut own = Vec::new();
        for source in &sources {
            push(&mut own, colors[*source as usize])?;
        }
        Done::Ok(Arc::new(own))
    });
    let uvs = model.corners.uvs.as_ref().map(|uvs| {
        let mut own = Vec::new();
        for source in &sources {
            let at = *source as usize * 2;
            extend(&mut own, &uvs[at..at + 2])?;
        }
        Done::Ok(Arc::new(own))
    });
    Ok(Model {
        points: Arc::new(points),
        triangles: Arc::new(triangles),
        parts,
        material_of: material_of.transpose()?,
        corners: Corners {
            colors: colors.transpose()?,
            uvs: uvs.transpose()?,
            normals: None,
        },
        ..model.clone()
    })
}
