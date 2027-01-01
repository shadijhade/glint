//! The points of a GLB: rows with all that a corner has, each written once, and the triangles in the order of their
//! materials.

use crate::draw::light::BRIGHT;
use crate::memory::{filled, push};
use crate::model::joined::{Columns, join_rows};
use crate::model::normals::{normals_for, way_of};
use crate::model::parts::part_of_each;
use crate::model::sorted::sorted_by;
use crate::model::{Model, Part, Vector, place_of, small};
use glint_num::{nearest_f32, saturating_u16};
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::sync::Arc;

/// The kinds of numbers, as glTF calls them.
pub const USHORT: u32 = 5123;
/// Whole numbers of 32 bits.
pub const UINT: u32 = 5125;
/// Floats of 32 bits.
pub const FLOAT: u32 = 5126;

/// One thing that every row has.
#[derive(Debug, Clone)]
pub enum Attribute {
    /// Its place.
    Place,
    /// Its packed normal.
    Normal(Arc<Vec<u32>>),
    /// Its color.
    Color(Arc<Vec<u32>>),
    /// Where it is on the picture.
    Uv(Arc<Vec<f32>>),
}

impl Attribute {
    /// What glTF calls it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Place => "POSITION",
            Self::Normal(_) => "NORMAL",
            Self::Color(_) => "COLOR_0",
            Self::Uv(_) => "TEXCOORD_0",
        }
    }

    /// How many numbers it has, as glTF says that.
    #[must_use]
    pub const fn shape(&self) -> &'static str {
        match self {
            Self::Place | Self::Normal(_) => "VEC3",
            Self::Color(_) => "VEC4",
            Self::Uv(_) => "VEC2",
        }
    }

    /// What kind of numbers these are. With 16 bits for each brightness, dark colors stay as they are.
    #[must_use]
    pub const fn kind(&self) -> u32 {
        if matches!(self, Self::Color(_)) { USHORT } else { FLOAT }
    }

    /// How many bytes it has.
    #[must_use]
    pub const fn size(&self) -> usize {
        match self {
            Self::Place | Self::Normal(_) => 12,
            Self::Color(_) | Self::Uv(_) => 8,
        }
    }

    /// Adds that of a corner, or of a point in a cloud.
    pub fn write(&self, bytes: &mut Vec<u8>, model: &Model, corner: usize) {
        match self {
            Self::Place => bytes.extend(place_at(model, corner).into_iter().flat_map(float)),
            Self::Normal(normals) => bytes.extend(way_of(normals[corner]).into_iter().flat_map(float)),
            Self::Color(colors) => {
                for (part, step) in colors[corner].to_le_bytes().into_iter().enumerate() {
                    let bright = if part < 3 {
                        f64::from(BRIGHT[usize::from(step)])
                    } else {
                        f64::from(step) / 255.0
                    };
                    bytes.extend(saturating_u16(js::round(bright * 65_535.0)).to_le_bytes());
                }
            }
            Self::Uv(uvs) => bytes.extend(
                uvs[corner * 2..corner * 2 + 2]
                    .iter()
                    .flat_map(|along| along.to_le_bytes()),
            ),
        }
    }
}

fn float(number: f64) -> [u8; 4] {
    nearest_f32(number).to_le_bytes()
}

/// Where a corner is, or a point in a cloud.
#[must_use]
pub fn place_at(model: &Model, corner: usize) -> Vector {
    let point = if model.is_cloud() {
        small(corner)
    } else {
        model.triangles[corner]
    };
    place_of(&model.points, point)
}

/// What is written of the corners of a model. No row belongs to two parts.
#[derive(Debug)]
pub struct Rows {
    /// What each row has.
    pub attributes: Vec<Attribute>,
    /// The row of each corner.
    pub numbers: Vec<u32>,
    /// For each row a corner that has it.
    pub firsts: Vec<u32>,
    /// The first row of each part, and how many rows there are behind that of the last one.
    pub starts: Vec<usize>,
}

impl Rows {
    /// Those of a `model` whose colors are multiplied with its materials.
    pub fn of(model: &Model) -> Done<Self> {
        let corners = &model.corners;
        let normals = if model.is_cloud() {
            corners.normals.clone()
        } else {
            Some(normals_for(model)?)
        };
        let attributes = std::iter::once(Attribute::Place)
            .chain(normals.clone().map(Attribute::Normal))
            .chain(corners.colors.clone().map(Attribute::Color))
            .chain(corners.uvs.clone().map(Attribute::Uv))
            .collect();
        if model.is_cloud() {
            let mut firsts = filled(model.points.len() / 3, 0_u32)?;
            for (point, first) in firsts.iter_mut().enumerate() {
                *first = small(point);
            }
            return Ok(Self {
                attributes,
                numbers: Vec::new(),
                starts: vec![0, firsts.len()],
                firsts,
            });
        }
        let mut part_of = Vec::new();
        if model.parts.len() > 1 {
            part_of = filled(model.triangles.len(), 0_u32)?;
            for (number, Part { from, to, .. }) in model.parts.iter().enumerate() {
                part_of[from * 3..to * 3].fill(small(number));
            }
        }
        let columns: Vec<Columns<'_>> = std::iter::once(Columns::Of(&model.triangles))
            .chain((!part_of.is_empty()).then_some(Columns::Of(&part_of)))
            .chain(normals.as_ref().map(|normals| Columns::Of(normals)))
            .chain(corners.colors.as_ref().map(|colors| Columns::Of(colors)))
            .chain(corners.uvs.as_ref().map(|uvs| Columns::Pairs(uvs)))
            .collect();
        let joined = join_rows(&columns, model.triangles.len())?;
        // New rows come in the order of the triangles, so those of a part follow each other.
        let start = |part: &Part| joined.firsts.partition_point(|first| (*first as usize) < part.from * 3);
        let starts = model.parts.iter().map(start).chain([joined.firsts.len()]).collect();
        Ok(Self {
            attributes,
            numbers: joined.numbers,
            firsts: joined.firsts,
            starts,
        })
    }
}

/// Triangles of one part with the same material: those from `from` up to `to` in the order of all.
#[derive(Debug, Clone, Copy)]
pub struct Group {
    /// The part.
    pub part: usize,
    /// The material.
    pub material: u32,
    /// The first of them.
    pub from: usize,
    /// The one behind the last.
    pub to: usize,
}

/// Puts the triangles of each part in the order of their materials, and says where each of these begins.
pub fn groups_of(model: &Model) -> Done<(Vec<u32>, Vec<Group>)> {
    let part_of = part_of_each(model)?;
    let none = if model.material_of.is_some() {
        Vec::new()
    } else {
        filled(part_of.len(), 0_u32)?
    };
    let material_of = model.material_of.as_ref().map_or(&none, |of| of);
    let by_material = sorted_by(material_of, None, model.materials.len())?;
    let order = sorted_by(&part_of, Some(&by_material), model.parts.len())?;
    let mut groups: Vec<Group> = Vec::new();
    for (at, number) in order.iter().enumerate() {
        let (part, material) = (part_of[*number as usize] as usize, material_of[*number as usize]);
        match groups
            .last_mut()
            .filter(|last| last.part == part && last.material == material)
        {
            Some(last) => last.to = at + 1,
            None => push(
                &mut groups,
                Group {
                    part,
                    material,
                    from: at,
                    to: at + 1,
                },
            )?,
        }
    }
    Ok((order, groups))
}
