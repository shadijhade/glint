//! How large a model is and how many triangles it has, for folders full of them: as little of a file is read as says it.

use super::gltf::TRIANGLES;
use super::gltf_file::{
    FLOATS, GltfFile, at, entry_at, list_at, number_at, numbers_at, place_of, primitives_of, weights_of, within,
};
use super::gltf_nodes::places_in;
use super::ply_head::{Element, Head, Written, head_of};
use super::ply_rows::Rows;
use super::stl::{each_record, is_text, places_in as places_in_record, triangles_in};
use super::{Source, read_model};
use crate::memory::filled;
use crate::model::matrix::{Matrix, moved};
use crate::model::measure::Bounds;
use crate::model::{About, Up};
use glint_num::{nearest_f64, saturating_u64, saturating_usize};
use glint_plugin::fault::Done;
use serde_json::Value as Json;

/// What is known of a file without a model of it.
#[derive(Debug, Clone)]
pub struct Glance {
    /// How many triangles it has.
    pub triangles: u64,
    /// The box around it. A file that is too large to go through has none.
    pub bounds: Option<Bounds>,
    /// What it says of itself: its unit, and which way is up.
    pub about: About,
}

/// The most bytes of a file that are gone through. The XML in a 3MF takes several times the room of the file.
const MOST: u64 = 64 << 20;
const MOST_OF_3MF: u64 = 12 << 20;

/// What can be told of a file without making a model of it.
pub fn glance_at(source: &Source<'_>) -> Done<Option<Glance>> {
    match source.item.kind().as_str() {
        "stl" => glance_at_stl(source),
        "ply" => glance_at_ply(source),
        "glb" | "gltf" => glance_at_gltf(source),
        _ => Ok(None),
    }
}

/// Whether a file is so small that a model can be made of it, to tell what it has.
#[must_use]
pub fn is_small(source: &Source<'_>) -> bool {
    source.size() <= if source.item.kind() == "3mf" { MOST_OF_3MF } else { MOST }
}

/// What a model says that is made of a file, without anything that lies beside it.
pub fn look_at(source: &Source<'_>) -> Done<Glance> {
    let model = read_model(&Source {
        is_alone: true,
        ..*source
    })?;
    Ok(Glance {
        triangles: model.count() as u64,
        bounds: Some(Bounds::of(&model)),
        about: model.about,
    })
}

fn glance_at_stl(source: &Source<'_>) -> Done<Option<Glance>> {
    let head = source.bytes(0, 1 << 10)?;
    let triangles = if is_text(&head) {
        None
    } else {
        triangles_in(&head, source.size())
    };
    let Some(mut triangles) = triangles else {
        return Ok(None);
    };
    let about = About::default();
    if source.size() > MOST {
        return Ok(Some(Glance {
            triangles,
            bounds: None,
            about,
        }));
    }
    let mut bounds = Bounds::default();
    each_record(source, triangles, |record| {
        let places = places_in_record(record);
        // The model hasn't a triangle with a coordinate that is no number.
        if places.iter().flatten().all(|along| along.is_finite()) {
            for place in places {
                bounds.add(place);
            }
        } else {
            triangles -= 1;
        }
        Ok(())
    })?;
    Ok(Some(Glance {
        triangles,
        bounds: Some(bounds),
        about,
    }))
}

fn glance_at_ply(source: &Source<'_>) -> Done<Option<Glance>> {
    let head = head_of(source)?;
    let Some(triangles) = triangles_by(&head, source.size()) else {
        return Ok(None);
    };
    let mut glance = Glance {
        triangles,
        bounds: None,
        about: About::default(),
    };
    let points = head.elements.first();
    let Some(points) = points.filter(|points| points.name == "vertex" && size_of(points) <= MOST) else {
        return Ok(Some(glance));
    };
    let used = if triangles > 0 && source.size() <= MOST {
        used_points(source, &head, points)?
    } else {
        None
    };
    let mut bounds = Bounds::default();
    let places = points.columns(["x", "y", "z"]);
    let mut number = 0;
    Rows::of(source, &head)?.each(points, |row| {
        let is_used = used.as_ref().is_none_or(|used| used.get(number).is_none_or(|is| *is));
        if is_used {
            bounds.add(places.map(|column| row.value(column)));
        }
        number += 1;
        Ok(())
    })?;
    glance.bounds = Some(bounds);
    Ok(Some(glance))
}

/// Which points a face has. Those that a scan has besides are no part of the model.
fn used_points(source: &Source<'_>, head: &Head, points: &Element) -> Done<Option<Vec<bool>>> {
    let Some(faces) = head.elements.get(1) else {
        return Ok(None);
    };
    let is_list = |name: &str| matches!(name, "vertex_indices" | "vertex_index");
    let Some(corners) = faces.properties.iter().position(|property| is_list(&property.name)) else {
        return Ok(None);
    };
    let mut used = filled(points.count, false)?;
    let behind = Head {
        size: head.size + size_of(points),
        ..head.clone()
    };
    Rows::of(source, &behind)?.each(faces, |row| {
        for point in row.list(Some(corners)).unwrap_or_default() {
            let place = if *point >= 0.0 {
                used.get_mut(saturating_usize(*point))
            } else {
                None
            };
            if let Some(place) = place {
                *place = true;
            }
        }
        Ok(())
    })?;
    Ok(Some(used))
}

/// How many triangles there are, if each face is one. With bytes, a file has just the right size then.
fn triangles_by(head: &Head, whole: u64) -> Option<u64> {
    let has_strips = |element: &Element| element.name == "tristrips" && element.count > 0;
    if head.written == Written::Text || head.elements.iter().any(has_strips) {
        return None;
    }
    let bytes = head
        .elements
        .iter()
        .fold(head.size, |sum, element| sum.saturating_add(size_of(element)));
    let faces = head.elements.iter().find(|element| element.name == "face");
    (bytes == whole).then(|| faces.map_or(0, |faces| faces.count as u64))
}

/// How many bytes all rows of an element have when all lists in them are of three.
fn size_of(element: &Element) -> u64 {
    let sizes = element.properties.iter().map(|property| match property.length {
        Some(length) => length.size() + 3 * property.kind.size(),
        None => property.kind.size(),
    });
    (element.count as u64).saturating_mul(sizes.sum::<usize>() as u64)
}

/// A glTF says for all of its numbers how many there are, and the lowest and the highest of them.
fn glance_at_gltf(source: &Source<'_>) -> Done<Option<Glance>> {
    if source.item.kind() == "gltf" && source.size() > MOST {
        return Ok(None);
    }
    let file = GltfFile::open(source)?;
    let json = &file.json;
    let mut bounds = Bounds::default();
    let mut triangles = 0.0;
    for (number, matrix) in places_in(json)?.iter() {
        let node = entry_at(list_at(json, "nodes"), *number)?;
        let primitives = primitives_of(json, node)?;
        // A box that is turned by an angle is larger than what is in it.
        if !primitives.is_empty() && (is_changed(json, node)? || is_oblique(matrix)) {
            return Ok(None);
        }
        for primitive in primitives {
            let mode = at(primitive, "mode").map_or(TRIANGLES, place_of);
            let position = within(primitive, &["attributes", "POSITION"]);
            let Some(position) = position.filter(|_| mode >= TRIANGLES) else {
                continue;
            };
            let accessors = list_at(json, "accessors");
            let places = entry_at(accessors, place_of(position))?;
            let ends = (numbers_at(places, "min"), numbers_at(places, "max"));
            let is_plain = mode == TRIANGLES && at(places, "componentType").map(place_of) == Some(FLOATS);
            let (Some(low), Some(high), true) = (ends.0, ends.1, is_plain) else {
                return Ok(None);
            };
            let counted = match at(primitive, "indices") {
                Some(indices) => entry_at(accessors, place_of(indices))?,
                None => places,
            };
            triangles += (number_at(counted, "count").unwrap_or(0.0) / 3.0).trunc();
            for end in [low, high] {
                let place = [0, 1, 2].map(|axis| end.get(axis).copied().unwrap_or(f64::NAN));
                bounds.add(moved(place, matrix));
            }
        }
    }
    Ok((triangles > 0.0).then(|| Glance {
        triangles: saturating_u64(triangles),
        bounds: Some(bounds),
        about: About {
            unit: Some(1000.0),
            up: Some(Up::Y),
            ..About::default()
        },
    }))
}

/// Whether more is done with the mesh of a node than to put it in one place.
fn is_changed(json: &Json, node: &Json) -> Done<bool> {
    let is_many = within(node, &["extensions", "EXT_mesh_gpu_instancing"]).is_some();
    Ok(at(node, "skin").is_some() || is_many || weights_of(json, node)?.iter().any(|weight| *weight != 0.0))
}

/// Whether something is turned so that its sides aren't along x, y and z any more.
fn is_oblique(matrix: &Matrix) -> bool {
    matrix
        .iter()
        .take(9)
        .copied()
        .collect::<Vec<f64>>()
        .as_chunks::<3>()
        .0
        .iter()
        .any(|row| {
            let mut row = row.map(f64::abs);
            row.sort_by(f64::total_cmp);
            row[0] + row[1] > row[2] * 1e-5
        })
}

/// A number of triangles as a column has it.
#[must_use]
pub fn counted(triangles: u64) -> f64 {
    nearest_f64(triangles)
}
