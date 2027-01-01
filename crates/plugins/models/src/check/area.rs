//! How large triangles and holes are.

use super::mesh::Mesh;
use super::shells::Groups;
use crate::memory::filled;
use crate::model::{cross, length, place_of, three, way};
use glint_plugin::fault::Done;

/// How large the triangle between three points is.
#[must_use]
pub fn area_of(points: &[f32], corners: [u32; 3]) -> f64 {
    let [a, b, c] = corners.map(|corner| place_of(points, corner));
    length(cross(way(a, b), way(a, c))) / 2.0
}

/// How far two points are from each other.
#[must_use]
pub fn length_of(points: &[f32], one: u32, other: u32) -> f64 {
    length(way(place_of(points, one), place_of(points, other)))
}

/// How large the surface of each group of triangles is.
pub fn surfaces_of(mesh: &Mesh, groups: &Groups) -> Done<Vec<f64>> {
    let mut surfaces = filled(groups.count, 0.0)?;
    for (number, group) in groups.of.iter().enumerate() {
        surfaces[*group as usize] += area_of(&mesh.points, three(&mesh.triangles, number * 3));
    }
    Ok(surfaces)
}

/// How large a hole is that has these points around it, seen from where it is largest.
#[must_use]
pub fn flat_size(points: &[f32], ring: &[u32]) -> f64 {
    let Some((first, others)) = ring.split_first() else {
        return 0.0;
    };
    let first = place_of(points, *first);
    let mut sum = [0.0; 3];
    for pair in others.windows(2) {
        let [b, c] = [pair[0], pair[1]].map(|point| way(first, place_of(points, point)));
        for (sum, part) in sum.iter_mut().zip(cross(b, c)) {
            *sum += part;
        }
    }
    length(sum) / 2.0
}
