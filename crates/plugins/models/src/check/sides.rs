//! Which triangles face the wrong way: into what the surface encloses, or against the triangles next to them.

use super::area::{flat_size, length_of};
use super::edges::{Rings, next_of};
use super::holes::{each_hole, open_edges_of};
use super::inside::{Bodies, hollows_in};
use super::mesh::Mesh;
use super::shells::{Linked, Pieces, pieces_of};
use crate::memory::filled;
use crate::model::{cross, dot, length, place_of, small, three, way};
use crate::pause::Pause;
use glint_plugin::fault::Done;

/// What is known of a piece, seen from its first point as if all of it faced as its first triangle does.
#[derive(Debug, Clone, Copy, Default)]
struct Measured {
    /// Six times what it encloses.
    volume: f64,
    /// How large the holes in it are together, or at most so large.
    open: f64,
    /// How far it reaches from its first point.
    reach: f64,
    /// How many triangles it has, and how many of them face the other way.
    triangles: usize,
    turned: usize,
}

/// Which triangles face the wrong way.
pub fn wrong_sides_of(mesh: &Mesh, rings: &Rings, pause: Pause<'_>) -> Done<Vec<bool>> {
    let open = open_edges_of(rings)?;
    let mut linked = Linked::default();
    each_hole(mesh, &open, |hole| {
        linked.link(rings, hole);
        Ok(())
    })?;
    let pieces = pieces_of(&mesh.triangles, rings, &linked)?;
    drop(linked);
    let (mut measured, firsts) = measure(mesh, rings, &pieces)?;
    each_hole(mesh, &open, |hole| {
        let piece = pieces.groups.of[hole.edges[0] as usize / 3];
        measured[piece as usize].open += flat_size(&mesh.points, &hole.points);
        Ok(())
    })?;
    let is_wrong = wrong_pieces_of(mesh, &pieces, &measured, &firsts, pause)?;
    let sides = pieces.is_turned.iter().zip(&pieces.groups.of);
    Ok(sides
        .map(|(is_turned, piece)| is_turned ^ is_wrong[*piece as usize])
        .collect())
}

/// Which pieces have a first triangle that faces the wrong way.
fn wrong_pieces_of(
    mesh: &Mesh,
    pieces: &Pieces,
    measured: &[Measured],
    firsts: &[u32],
    pause: Pause<'_>,
) -> Done<Vec<bool>> {
    let is_turned: Vec<bool> = measured.iter().map(|one| one.turned * 2 > one.triangles).collect();
    let mut is_wrong = is_turned.clone();
    let mut numbers = Vec::new();
    for (piece, one) in measured.iter().enumerate() {
        // Where the volume could come from the holes alone, it says nothing, and most of the triangles are right.
        if one.volume.abs() / 6.0 > (one.open * one.reach) / 3.0 {
            is_wrong[piece] = one.volume < 0.0;
            numbers.push(piece);
        }
    }
    let is_inwards: Vec<bool> = is_wrong
        .iter()
        .zip(&is_turned)
        .map(|(is_wrong, is_turned)| is_wrong ^ is_turned)
        .collect();
    let bodies = Bodies {
        numbers: &numbers,
        firsts,
        is_turned: &is_turned,
        is_inwards: &is_inwards,
    };
    // Around a hollow in a model, the surface faces into that, and is right.
    for piece in hollows_in(mesh, pieces, &bodies, pause)? {
        is_wrong[piece] ^= true;
    }
    Ok(is_wrong)
}

/// What is known of each piece but for its holes, and its first triangle.
fn measure(mesh: &Mesh, rings: &Rings, pieces: &Pieces) -> Done<(Vec<Measured>, Vec<u32>)> {
    let (points, triangles) = (&mesh.points, &mesh.triangles);
    let count = pieces.groups.count;
    let mut measured = filled(count, Measured::default())?;
    let (mut firsts, mut rims) = (filled(count, 0_u32)?, filled(count, 0.0)?);
    for (number, piece) in pieces.groups.of.iter().enumerate() {
        let piece = *piece as usize;
        let (one, is_turned) = (&mut measured[piece], pieces.is_turned[number]);
        if one.triangles == 0 {
            firsts[piece] = small(number);
        }
        one.triangles += 1;
        one.turned += usize::from(is_turned);
        let from = place_of(points, triangles[firsts[piece] as usize * 3]);
        let [a, b, c] = three(triangles, number * 3).map(|point| way(from, place_of(points, point)));
        let six = dot(a, cross(b, c));
        one.volume += if is_turned { -six } else { six };
        one.reach = one.reach.max(length(a));
        for edge in number * 3..number * 3 + 3 {
            if rings.is_crowded(edge) && !is_paired(triangles, rings, pieces, edge) {
                rims[piece] += length_of(points, triangles[edge], triangles[next_of(edge)]);
            }
        }
    }
    // What an edge leaves open is no larger than a circle that has it as its rim.
    for (one, rim) in measured.iter_mut().zip(rims) {
        one.open = rim * rim / (4.0 * std::f64::consts::PI);
    }
    Ok((measured, firsts))
}

/// Whether a piece touches itself at an edge, and is closed there: as many of its triangles go along it each way.
fn is_paired(triangles: &[u32], rings: &Rings, pieces: &Pieces, edge: usize) -> bool {
    let of = &pieces.groups.of;
    let ways = std::iter::once(edge).chain(rings.others(edge)).map(|other| {
        let number = other / 3;
        if of[number] != of[edge / 3] {
            return 0;
        }
        let is_same = triangles[other] == triangles[edge];
        if is_same == pieces.is_turned[number] { -1 } else { 1 }
    });
    ways.sum::<i64>() == 0
}
