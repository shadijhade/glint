//! A glTF that has only points: what a scanner saw, or what a program has found out from photos.

use super::gltf_file::{GltfFile, about_of, at, entry_at, list_at, number_at, place_of, primitives_of};
use super::gltf_looks::{Looks, colors_on};
use super::gltf_nodes::places_in;
use crate::model::Model;
use crate::model::cloud::Cloud;
use crate::model::colors::color_of_material;
use crate::model::matrix::{facing, moved};
use crate::model::normals::packed;
use crate::pause::EVERY;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use serde_json::Value as Json;

/// Whether all that a file has are points that are to be seen by themselves.
#[must_use]
pub fn has_only_points(json: &Json) -> bool {
    let mut primitives = list_at(json, "meshes")
        .iter()
        .flat_map(|mesh| list_at(mesh, "primitives"))
        .peekable();
    let is_point = |primitive: &Json| at(primitive, "mode").map(place_of) == Some(0);
    primitives.peek().is_some() && primitives.all(is_point)
}

/// Reads them as a cloud.
pub fn read(file: &GltfFile<'_>) -> Done<Model> {
    let json = &file.json;
    let mut looks = Looks::of(file);
    let places = places_in(json)?;
    let mut all = Vec::new();
    for (node, matrix) in places.iter() {
        for primitive in primitives_of(json, entry_at(list_at(json, "nodes"), *node)?)? {
            let attributes = at(primitive, "attributes").unwrap_or(&Json::Null);
            let position = at(attributes, "POSITION").map_or(usize::MAX, place_of);
            let about = entry_at(list_at(json, "accessors"), position)?;
            let count = saturating_usize(number_at(about, "count").unwrap_or(0.0));
            all.push((primitive, attributes, position, *matrix, count));
        }
    }
    let total = all.iter().fold(0_usize, |sum, (.., count)| sum.saturating_add(*count));
    let mut cloud = Cloud::new(total);
    let mut done = 0;
    for (primitive, attributes, position, matrix, count) in all {
        let points = file.entries(position)?;
        let entries = |name: &str| {
            at(attributes, name)
                .map(|number| file.entries(place_of(number)))
                .transpose()
        };
        let normals = entries("NORMAL")?;
        let bright = entries("COLOR_0")?;
        let material = at(primitive, "material").map(place_of);
        let look = looks.look(material)?;
        let colors = bright.map(|bright| colors_on(&look.material, &bright)).transpose()?;
        let own = material.map_or(0, |_| color_of_material(&look.material));
        let way = facing(&matrix);
        for point in 0..count {
            if point.is_multiple_of(EVERY) {
                (file.source.pause)(nearest_f64(done + point), nearest_f64(total))?;
            }
            let normal = normals
                .as_ref()
                .map_or(0, |normals| packed(moved(normals.place(point), &way)));
            let color = match &colors {
                Some(colors) => colors.get(point).copied().unwrap_or(0),
                None => own,
            };
            cloud.add(moved(points.place(point), &matrix), color, normal)?;
        }
        done += count;
    }
    cloud.finish(about_of(json))
}
