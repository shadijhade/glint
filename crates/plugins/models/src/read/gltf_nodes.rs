//! Where the nodes of a glTF are in the end. Each stands within the one around it.

use super::gltf_file::{at, entry_at, list_at, numbers_at, place_of};
use crate::model::matrix::{AS_IT_IS, Matrix, both};
use crate::ordered::Ordered;
use glint_plugin::fault::Done;
use serde_json::Value as Json;
use std::collections::HashSet;

/// The nodes of the scene that is shown, by their numbers, with their places.
pub fn places_in(json: &Json) -> Done<Ordered<usize, Matrix>> {
    let nodes = list_at(json, "nodes");
    let scene = at(json, "scene").map_or(0, place_of);
    let scene = list_at(json, "scenes").get(scene).and_then(|scene| at(scene, "nodes"));
    let roots: Vec<usize> = if let Some(roots) = scene.and_then(Json::as_array) {
        roots.iter().map(place_of).collect()
    } else {
        let inner = nodes.iter().flat_map(|node| list_at(node, "children"));
        let inner: HashSet<usize> = inner.map(place_of).collect();
        (0..nodes.len()).filter(|node| !inner.contains(node)).collect()
    };
    let mut places = Ordered::default();
    // Those that are still to be placed, the next one at the end.
    let mut left: Vec<(usize, Matrix)> = roots.iter().rev().map(|root| (*root, AS_IT_IS)).collect();
    while let Some((number, around)) = left.pop() {
        // A node can't be in two others, or in itself.
        if places.has(&number) {
            continue;
        }
        let node = entry_at(nodes, number)?;
        let matrix = both(&matrix_of(node), &around);
        places.insert(number, matrix);
        let children = list_at(node, "children").iter().rev();
        left.extend(children.map(|child| (place_of(child), matrix)));
    }
    Ok(places)
}

/// Where a node is within the one around it.
fn matrix_of(node: &Json) -> Matrix {
    if let Some(columns) = numbers_at(node, "matrix") {
        return from_columns(|at| columns.get(at).copied());
    }
    let [moves, rotation, scale] = ["translation", "rotation", "scale"].map(|key| numbers_at(node, key));
    matrix_by(moves.as_deref(), rotation.as_deref(), scale.as_deref())
}

/// What makes something as much larger as `scale` says, then turns it by a quaternion, and then moves it.
#[must_use]
pub fn matrix_by(moves: Option<&[f64]>, rotation: Option<&[f64]>, scale: Option<&[f64]>) -> Matrix {
    let part = |list: Option<&[f64]>, at: usize, plain: f64| {
        list.map_or(plain, |list| list.get(at).copied().unwrap_or(f64::NAN))
    };
    let [x, y, z] = [0, 1, 2].map(|at| part(rotation, at, 0.0));
    let w = part(rotation, 3, 1.0);
    let scale = [0, 1, 2].map(|at| part(scale, at, 1.0));
    [
        (1.0 - 2.0 * (y * y + z * z)) * scale[0],
        2.0 * (x * y + z * w) * scale[0],
        2.0 * (x * z - y * w) * scale[0],
        2.0 * (x * y - z * w) * scale[1],
        (1.0 - 2.0 * (x * x + z * z)) * scale[1],
        2.0 * (y * z + x * w) * scale[1],
        2.0 * (x * z + y * w) * scale[2],
        2.0 * (y * z - x * w) * scale[2],
        (1.0 - 2.0 * (x * x + y * y)) * scale[2],
        part(moves, 0, 0.0),
        part(moves, 1, 0.0),
        part(moves, 2, 0.0),
    ]
}

/// The matrix that stands in a glTF as four columns of four numbers, of which the last is always 0 or 1.
#[must_use]
pub fn from_columns(column: impl Fn(usize) -> Option<f64>) -> Matrix {
    [0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14].map(|at| column(at).unwrap_or(f64::NAN))
}
