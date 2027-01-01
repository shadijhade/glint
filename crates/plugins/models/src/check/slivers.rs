//! Triangles without area: their corners are three points, but those lie on one line.

use super::area::{area_of, length_of};
use super::edges::{Edges, Rings, before, next_of};
use super::mesh::Mesh;
use super::shells::shells_of;
use crate::memory::{filled, push};
use glint_plugin::fault::Done;
use std::sync::Arc;

/// Below this height a triangle has no area: a millionth of how large the model is. Numbers in files say no more.
#[must_use]
pub fn thinnest(size: f64) -> f64 {
    size * 1e-6
}

/// The numbers of the triangles that are lower than `least`.
pub fn slivers_in(mesh: &Mesh, least: f64) -> Done<Vec<usize>> {
    let mut slivers = Vec::new();
    for number in 0..mesh.count() {
        if height_of(mesh, [0, 1, 2].map(|corner| number * 3 + corner)) < least {
            push(&mut slivers, number)?;
        }
    }
    Ok(slivers)
}

/// How high the triangle between the points at three `corners` is, over its longest edge.
fn height_of(mesh: &Mesh, corners: [usize; 3]) -> f64 {
    let points = &mesh.points;
    let [a, b, c] = corners.map(|corner| mesh.triangles[corner]);
    let longest = length_of(points, a, b)
        .max(length_of(points, b, c))
        .max(length_of(points, a, c));
    if longest == 0.0 {
        0.0
    } else {
        (area_of(points, [a, b, c]) * 2.0) / longest
    }
}

/// Takes out the loose parts that have nothing but slivers. There is no gap where they were.
pub fn without_lines(mesh: &Mesh, rings: &Rings, least: f64) -> Done<Option<Mesh>> {
    let slivers = slivers_in(mesh, least)?;
    if slivers.is_empty() {
        return Ok(None);
    }
    let shells = shells_of(rings)?;
    let mut left = filled(shells.count, 0_usize)?;
    for shell in &shells.of {
        left[*shell as usize] += 1;
    }
    for number in slivers {
        left[shells.of[number] as usize] -= 1;
    }
    let is_out: Vec<bool> = shells.of.iter().map(|shell| left[*shell as usize] == 0).collect();
    mesh.without(&is_out)
}

/// Takes slivers out without leaving a gap: the triangle at the longest edge of one is cut in two at the corner that lies on
/// that edge. It may take several rounds, as a sliver can be next to others. Where four triangles would share the edge along
/// the cut, it stays: a slicer can do with a sliver, but has to guess at such an edge.
pub fn without_slivers(mesh: &Mesh, rings: &Rings, least: f64) -> Done<Option<Mesh>> {
    let slivers = slivers_in(mesh, least)?;
    if slivers.is_empty() {
        return Ok(None);
    }
    let (mut triangles, mut sources) = (mesh.triangles.to_vec(), mesh.sources.to_vec());
    let mut is_done = filled(mesh.count(), false)?;
    let mut edges = Edges::of(mesh)?;
    for number in slivers {
        let long = longest_of(mesh, number);
        let beside = rings.after(long);
        let other = beside / 3;
        if !rings.is_shared(long) || mesh.triangles[long] == mesh.triangles[beside] {
            continue;
        }
        if is_done[number] || is_done[other] {
            continue;
        }
        // From a to b goes the long edge, with c on it. The triangle beside it has the corners b, a and d.
        let corners @ [a, b, c, d] = [next_of(beside), beside, before(long), before(beside)];
        if height_of(mesh, [a, d, c]) < least || height_of(mesh, [d, b, c]) < least {
            continue;
        }
        let Some(backs) = backs_at(mesh, rings, &edges, corners) else {
            continue;
        };
        if backs.iter().any(|back| is_done[*back]) {
            continue;
        }
        edges.add(mesh.triangles[c], mesh.triangles[d]);
        for (first, corners) in [(number * 3, [a, d, c]), (other * 3, [d, b, c])] {
            for (to, corner) in (first..).zip(corners) {
                triangles[to] = mesh.triangles[corner];
                sources[to] = mesh.sources[corner];
            }
        }
        for done in [number, other].into_iter().chain(backs) {
            is_done[done] = true;
        }
    }
    Ok(is_done.contains(&true).then(|| Mesh {
        points: Arc::clone(&mesh.points),
        triangles: Arc::new(triangles),
        sources: Arc::new(sources),
    }))
}

/// The triangles that lie on the backs of the two that a cut from c to d makes, or nothing if it can't be made. Such a one
/// goes together with the new one, so that no more triangles share the edge than before.
fn backs_at(mesh: &Mesh, rings: &Rings, edges: &Edges, [a, b, c, d]: [usize; 4]) -> Option<Vec<usize>> {
    let triangles = &mesh.triangles;
    let (from, to) = (triangles[c], triangles[d]);
    if edges.is_new(from, to) {
        return None;
    }
    let there: Vec<usize> = edges.between(from, to).collect();
    if there.is_empty() {
        return Some(there);
    }
    let is_back = |edge: &usize| {
        let across = if triangles[*edge] == from { a } else { b };
        triangles[before(*edge)] == triangles[across]
    };
    let backs: Vec<usize> = there.iter().copied().filter(is_back).collect();
    if backs.is_empty() {
        return None;
    }
    // Where nothing else is at their edges, it is a flat body, and one side of that would stay as an open sheet.
    let is_held = there.len() > backs.len() || [a, d, c, before(c)].iter().any(|edge| rings.is_crowded(*edge));
    (is_held && there.len().is_multiple_of(2)).then(|| backs.iter().map(|edge| edge / 3).collect())
}

/// The longest edge of a triangle.
fn longest_of(mesh: &Mesh, number: usize) -> usize {
    let long = |edge: usize| length_of(&mesh.points, mesh.triangles[edge], mesh.triangles[next_of(edge)]);
    let first = number * 3;
    [first + 1, first + 2].into_iter().fold(
        first,
        |longest, edge| if long(edge) > long(longest) { edge } else { longest },
    )
}
