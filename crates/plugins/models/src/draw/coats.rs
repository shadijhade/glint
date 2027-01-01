//! What a model wears in a picture: its own colors and materials, or others that show something about it.

use super::light::brightness;
use super::textures::{Texels, Textures};
use crate::memory::filled;
use crate::model::{Material, Model, Shade, Vector, plain, small};
use glint_plugin::fault::Done;
use glint_plugin::math;
use std::sync::Arc;

/// What a model wears.
#[derive(Debug, Clone)]
pub struct Coat {
    /// What its triangles can look like.
    pub surfaces: Vec<Surface>,
    /// The surface of each triangle, by its number. Without this all have the first.
    pub surface_of: Option<Arc<Vec<u32>>>,
    /// The colors that the corners have, as in a model.
    pub colors: Option<Arc<Vec<u32>>>,
    /// Where the corners are on the pictures, as in a model.
    pub uvs: Option<Arc<Vec<f32>>>,
    /// What is seen of a triangle from behind, if that is something else.
    pub back: Option<Surface>,
}

/// What a material does with the light, in the numbers that are needed for that.
#[derive(Debug, Clone)]
pub struct Surface {
    /// How much of the red, green and blue light it gives back, from 0 to 1.
    pub color: Vector,
    /// How solid it is.
    pub solid: f64,
    /// What lies on it.
    pub texels: Option<Arc<Texels>>,
    /// From this on, a place on the picture is there at all.
    pub cut: f64,
    /// Whether something can be seen through it.
    pub is_clear: bool,
    /// How bright its highlight is.
    pub shine: f64,
    /// How small that is: the power that the light is raised to.
    pub power: f64,
    /// From 0 to 1 for metal.
    pub metal: f64,
    /// Whether its colors have their light in them already.
    pub is_lit: bool,
}

/// Colors that are told from each other by nearly everybody, for parts.
const APART: [Vector; 8] = [
    [0.35, 0.6, 0.86],
    [0.95, 0.62, 0.27],
    [0.4, 0.74, 0.55],
    [0.86, 0.42, 0.46],
    [0.66, 0.55, 0.85],
    [0.91, 0.81, 0.42],
    [0.42, 0.75, 0.8],
    [0.85, 0.6, 0.77],
];

/// The color of something that is wrong, and of what is all right beside it.
const WRONG: Vector = [0.93, 0.27, 0.24];
const RIGHT: Vector = [0.72, 0.76, 0.8];

impl Surface {
    /// The surface that a `material` has.
    #[must_use]
    pub fn of(material: &Material, textures: Option<&Textures>) -> Self {
        let power = (2.0 / math::pow(material.rough.max(0.18), 4.0)).min(1_900.0);
        Self {
            color: material.color.parts().map(brightness),
            solid: material.solid,
            texels: material.picture.as_ref().and_then(|picture| textures?.get(picture)),
            cut: material.cut.unwrap_or(if material.is_clear { 0.02 } else { 0.0 }),
            is_clear: material.is_clear || material.solid < 1.0,
            // The smaller a highlight is, the brighter. What isn't metal gives back a twenty-fifth of a light.
            shine: if material.is_lit {
                0.0
            } else {
                ((power + 2.0) / 200.0).min(0.9)
            },
            power,
            metal: material.metal,
            is_lit: material.is_lit,
        }
    }

    fn in_color(color: Vector) -> Self {
        Self::of(&Material::of(Shade::Of(color)), None)
    }
}

impl Coat {
    /// A model as it is.
    #[must_use]
    pub fn own(model: &Model, textures: &Textures) -> Self {
        let surfaces = model
            .materials
            .iter()
            .map(|material| Surface::of(material, Some(textures)));
        Self {
            surfaces: surfaces.collect(),
            surface_of: model.material_of.clone(),
            colors: model.corners.colors.clone(),
            uvs: model.corners.uvs.clone(),
            back: None,
        }
    }

    fn of_surfaces(surfaces: Vec<Surface>) -> Self {
        Self {
            surfaces,
            surface_of: None,
            colors: None,
            uvs: None,
            back: None,
        }
    }

    /// Only the shape of a model, without its colors.
    #[must_use]
    pub fn shape() -> Self {
        Self::of_surfaces(vec![Surface::of(&plain(), None)])
    }

    /// The parts of a model, each in a color of its own.
    pub fn parts(model: &Model) -> Done<Self> {
        let mut surface_of = filled(model.count(), 0_u32)?;
        for (number, part) in model.parts.iter().enumerate() {
            surface_of[part.from..part.to].fill(small(number % APART.len()));
        }
        Ok(Self {
            surface_of: Some(Arc::new(surface_of)),
            ..Self::of_surfaces(APART.map(Surface::in_color).to_vec())
        })
    }

    /// A model in one color, and what is `wrong` with it in another: the triangles with a 1. So is the inside of it.
    #[must_use]
    pub fn faults(wrong: Arc<Vec<u32>>) -> Self {
        Self {
            surface_of: Some(wrong),
            back: Some(Surface::in_color(WRONG)),
            ..Self::of_surfaces([RIGHT, WRONG].map(Surface::in_color).to_vec())
        }
    }

    /// The surface of the triangle with this number.
    #[must_use]
    pub fn surface_at(&self, number: usize) -> &Surface {
        let own = self.surface_of.as_ref().map_or(0, |of| of[number] as usize);
        &self.surfaces[own]
    }
}
