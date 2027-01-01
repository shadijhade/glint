//! The colors of a model as formats have them that keep them in another way than [`Model`] does.

use crate::memory::{filled, push};
use crate::model::colors::{color_of_material, is_colored};
use crate::model::{Material, Model, Shade, small};
use glint_plugin::fault::Done;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// White, which lets nothing through.
const ALL_WHITE: u32 = u32::MAX;

/// Whether the file of a model says nothing about how that looks.
#[must_use]
pub fn is_plain(model: &Model) -> bool {
    let is_plain = |material: &Arc<Material>| material.color == Shade::Plain && material.picture.is_none();
    model.corners.colors.is_none() && model.materials.iter().all(is_plain)
}

/// Whether a color lies over a picture on it, as in games, where one picture is there in many colors.
#[must_use]
pub fn is_tinted(model: &Model) -> bool {
    if model.materials.iter().all(|material| material.picture.is_none()) {
        return false;
    }
    let own: Vec<u32> = model
        .materials
        .iter()
        .map(|material| {
            if material.picture.is_some() {
                color_of_material(material)
            } else {
                ALL_WHITE
            }
        })
        .collect();
    let Some(colors) = &model.corners.colors else {
        return own.iter().any(|color| *color != ALL_WHITE);
    };
    colors.iter().enumerate().any(|(corner, color)| {
        let number = model.material_of.as_ref().map_or(0, |of| of[corner / 3] as usize);
        let color = if *color == 0 { own[number] } else { *color };
        model.materials[number].picture.is_some() && color != ALL_WHITE
    })
}

/// The same model without the materials that no triangle has, and without pictures on which no corner has a place.
pub fn tidied(model: &Model) -> Done<Model> {
    let used: BTreeSet<u32> = match &model.material_of {
        Some(of) => of.iter().copied().collect(),
        None => BTreeSet::from([0]),
    };
    let mut numbers = vec![0; model.materials.len()];
    let mut materials = Vec::new();
    for (number, before) in used.into_iter().enumerate() {
        numbers[before as usize] = small(number);
        let material = &model.materials[before as usize];
        materials.push(if model.corners.uvs.is_some() {
            Arc::clone(material)
        } else {
            Arc::new(Material {
                picture: None,
                ..Material::clone(material)
            })
        });
    }
    let material_of = model.material_of.as_ref().map(|of| {
        let mut own = filled(of.len(), 0_u32)?;
        for (own, before) in own.iter_mut().zip(of.iter()) {
            *own = numbers[*before as usize];
        }
        Done::Ok(Arc::new(own))
    });
    Ok(Model {
        materials,
        material_of: material_of.transpose()?,
        ..model.clone()
    })
}

/// The color of each corner: its own, or else that of its material. A plain model has none.
pub fn colors_of_corners(model: &Model) -> Done<Option<Vec<u32>>> {
    if is_plain(model) {
        return Ok(None);
    }
    let count = if model.is_cloud() {
        model.points.len() / 3
    } else {
        model.triangles.len()
    };
    let of_materials: Vec<u32> = model
        .materials
        .iter()
        .map(|material| color_of_material(material))
        .collect();
    let mut colors = Vec::new();
    for corner in 0..count {
        let own = model.corners.colors.as_ref().map_or(0, |colors| colors[corner]);
        let of_material = || of_materials[model.material_of.as_ref().map_or(0, |of| of[corner / 3] as usize)];
        push(&mut colors, if own == 0 { of_material() } else { own })?;
    }
    Ok(Some(colors))
}

/// The same model for formats that multiply the color of a corner with that of its material. In a [`Model`] it stands in its
/// place, so here a material is white where the corners have colors, and corners are white where they have none.
///
/// An OBJ has colors for all of its points or for none, and no room in them for how solid they are. So for one, `is_obj`,
/// corners have the color of their material instead, and the material says how solid they are.
pub fn multiplied(model: &Model, is_obj: bool) -> Done<Model> {
    let Some(colors) = &model.corners.colors else {
        return Ok(model.clone());
    };
    let mut made = model.clone();
    let mut corners = filled(colors.len(), ALL_WHITE)?;
    if model.is_cloud() {
        for (corner, color) in corners.iter_mut().zip(colors.iter()).filter(|(_, color)| **color != 0) {
            *corner = *color;
        }
        made.corners.colors = Some(Arc::new(corners));
        return Ok(made);
    }
    let mut whites: HashMap<(u32, bool, u8), u32> = HashMap::new();
    let mut material_of = filled(colors.len() / 3, 0_u32)?;
    for (number, material) in material_of.iter_mut().enumerate() {
        let own = model.material_of.as_ref().map_or(0, |of| of[number]);
        *material = own;
        let at = number * 3;
        let look = &model.materials[own as usize];
        if !is_colored(colors, at) && (!is_obj || look.picture.is_some()) {
            continue;
        }
        let three = &mut corners[at..at + 3];
        for (corner, color) in three.iter_mut().zip(&colors[at..]) {
            *corner = if *color == 0 { color_of_material(look) } else { *color };
        }
        let solids = [three[0], three[1], three[2]].map(|color| color.to_le_bytes()[3]);
        let is_clear = solids[0] & solids[1] & solids[2] < u8::MAX;
        let solid = if is_obj {
            solids[0].max(solids[1]).max(solids[2])
        } else {
            u8::MAX
        };
        *material = *whites
            .entry((own, is_clear, solid))
            .or_insert_with(|| white_of(&mut made.materials, own, is_clear, f64::from(solid) / 255.0));
    }
    made.corners.colors = Some(Arc::new(corners));
    made.material_of = Some(Arc::new(material_of));
    Ok(made)
}

/// The number of a material that is as the one called `own`, but white and this `solid`. If there is none, it is added.
fn white_of(materials: &mut Vec<Arc<Material>>, own: u32, is_clear: bool, solid: f64) -> u32 {
    let material = &materials[own as usize];
    let is_white = material.color == Shade::White && (material.solid - solid).abs() <= 0.0;
    if is_white && (material.is_clear || !is_clear) {
        return own;
    }
    let white = Material {
        color: Shade::White,
        solid,
        is_clear: is_clear || material.is_clear,
        ..Material::clone(material)
    };
    materials.push(Arc::new(white));
    small(materials.len() - 1)
}
