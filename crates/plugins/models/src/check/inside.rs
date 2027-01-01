//! Which bodies of a model are around a hollow: they lie in another one, and face the other way than that.

use super::grid::Grid;
use super::mesh::Mesh;
use super::shells::Pieces;
use crate::memory::filled;
use crate::model::measure::Bounds;
use crate::model::{small, three};
use crate::pause::{EVERY, Pause};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;

/// A place in a triangle: so much of each corner. By chance, no edge of another one is right above it.
const SHARES: [f64; 3] = [0.2319, 0.3467, 0.4214];

/// How many ends a body has: the last place in its triangles and the first one along each axis.
const ENDS: usize = 6;

/// How deep in it these are taken, as a part of the model's longest side: a hollow can go up to the outside.
const DEPTH: f64 = 1e-5;

/// The pieces of a model that enclose something.
pub struct Bodies<'a> {
    /// Their numbers among all pieces.
    pub numbers: &'a [usize],
    /// The first triangle of each piece.
    pub firsts: &'a [u32],
    /// Whether most of the triangles of each piece face the other way than its first one.
    pub is_turned: &'a [bool],
    /// Whether most of the triangles of each piece face into what it encloses.
    pub is_inwards: &'a [bool],
}

/// The bodies that are around a hollow. Such a one faces inwards and has another one around all of its ends. In one that is
/// inside out with all that is in it, it faces outwards.
pub fn hollows_in(mesh: &Mesh, pieces: &Pieces, bodies: &Bodies<'_>, pause: Pause<'_>) -> Done<Vec<usize>> {
    if bodies.numbers.is_empty() || !bodies.is_inwards.contains(&true) {
        return Ok(Vec::new());
    }
    let around = bodies_around(mesh, pieces, bodies, pause)?;
    let is_hollow = |(number, piece): &(usize, &usize)| {
        let way = if bodies.is_inwards[**piece] { 1 } else { -1 };
        let ends = &around[number * ENDS..(number + 1) * ENDS];
        // Where one of the two ways out goes through a hole, nobody knows.
        let mut sure = ends.iter().filter(|(above, below)| above == below).peekable();
        if sure.peek().is_none() {
            way > 0
        } else {
            sure.all(|(above, _)| above * way > 0)
        }
    };
    let hollows = bodies.numbers.iter().enumerate().filter(is_hollow);
    Ok(hollows.map(|(_, piece)| *piece).collect())
}

/// How many other bodies are around each end of the `bodies`: so many one leaves on the way up from there, out of the model,
/// and on the way down. One that is inside out counts as -1.
fn bodies_around(mesh: &Mesh, pieces: &Pieces, bodies: &Bodies<'_>, pause: Pause<'_>) -> Done<Vec<(i64, i64)>> {
    let bounds = Bounds::around(&mesh.points);
    let sides = bounds.size();
    // The shortest way out meets the fewest triangles.
    let least = sides[0].min(sides[1]).min(sides[2]);
    let up = sides.iter().position(|side| *side <= least).unwrap_or(0);
    let axes = [(up + 1) % 3, (up + 2) % 3, up];
    let of = &pieces.groups.of;
    let ends = ends_of(mesh, of, bodies)?;
    let depth = bounds.longest() * DEPTH;
    let places = axes.map(|axis| places_of(mesh, &ends, axis, depth));
    let grid = Grid::of(&places[0], &places[1])?;
    let mut around = filled(ends.len(), (0_i64, 0_i64))?;
    for (number, piece) in of.iter().enumerate() {
        if number.is_multiple_of(EVERY) {
            pause(nearest_f64(number), nearest_f64(of.len()))?;
        }
        let corners = three(&mesh.triangles, number * 3).map(|point| {
            let at = point as usize * 3;
            axes.map(|axis| f64::from(mesh.points[at + axis]))
        });
        let piece = *piece as usize;
        let is_against = pieces.is_turned[number] != bodies.is_turned[piece];
        let side = |axis: usize, of: fn(f64, f64) -> f64| of(of(corners[0][axis], corners[1][axis]), corners[2][axis]);
        let (low, high) = (
            [side(0, f64::min), side(1, f64::min)],
            [side(0, f64::max), side(1, f64::max)],
        );
        grid.each_in(low, high, |end| {
            if bodies.numbers[end / ENDS] == piece {
                return;
            }
            let [a, b, c] = corners.map(|corner| [corner[0] - places[0][end], corner[1] - places[1][end]]);
            // How much of the triangle is across from each corner, seen from above. In it, all have the same sign.
            let shares = [
                b[0] * c[1] - c[0] * b[1],
                c[0] * a[1] - a[0] * c[1],
                a[0] * b[1] - b[0] * a[1],
            ];
            let is_in = shares.iter().all(|share| *share > 0.0) || shares.iter().all(|share| *share < 0.0);
            if !is_in {
                return;
            }
            let sum = shares[0] * corners[0][2] + shares[1] * corners[1][2] + shares[2] * corners[2][2];
            let height = sum / (shares[0] + shares[1] + shares[2]);
            // The way up leaves a body through a triangle that faces up, and comes into it through one that faces down.
            let facing = if (shares[0] > 0.0) == is_against { -1 } else { 1 };
            let (above, below) = &mut around[end];
            if height > places[2][end] {
                *above += facing;
            } else {
                *below -= facing;
            }
        });
    }
    Ok(around)
}

/// For each of the `bodies` the triangles that it ends with: the last one and the first one along each axis.
fn ends_of(mesh: &Mesh, of: &[u32], bodies: &Bodies<'_>) -> Done<Vec<u32>> {
    let firsts = bodies.numbers.iter().flat_map(|piece| [bodies.firsts[*piece]; ENDS]);
    let mut ends: Vec<u32> = firsts.collect();
    // Where each of these places is, and where the ends of each piece begin, and 1.
    let mut places: Vec<f64> = Vec::new();
    for (end, number) in ends.iter().enumerate() {
        places.push(place_in(mesh, *number as usize, end % ENDS / 2));
    }
    let mut begins = filled(bodies.firsts.len(), 0_usize)?;
    for (number, piece) in bodies.numbers.iter().enumerate() {
        begins[*piece] = number * ENDS + 1;
    }
    for (number, piece) in of.iter().enumerate() {
        let Some(begin) = begins[*piece as usize].checked_sub(1) else {
            continue;
        };
        for axis in 0..3 {
            let (last, first) = (begin + axis * 2, begin + axis * 2 + 1);
            let place = place_in(mesh, number, axis);
            if place > places[last] {
                (places[last], ends[last]) = (place, small(number));
            }
            if place < places[first] {
                (places[first], ends[first]) = (place, small(number));
            }
        }
    }
    Ok(ends)
}

/// Where the `ends` are along an `axis`. Those that are the last or the first along it are taken so much deeper.
fn places_of(mesh: &Mesh, ends: &[u32], axis: usize, depth: f64) -> Vec<f64> {
    let places = ends.iter().enumerate().map(|(end, number)| {
        let place = place_in(mesh, *number as usize, axis);
        match end % ENDS {
            own if own == axis * 2 => place - depth,
            own if own == axis * 2 + 1 => place + depth,
            _ => place,
        }
    });
    places.collect()
}

/// Where the place in a triangle is along an `axis`.
fn place_in(mesh: &Mesh, number: usize, axis: usize) -> f64 {
    let corners = three(&mesh.triangles, number * 3).map(|point| f64::from(mesh.points[point as usize * 3 + axis]));
    SHARES[0] * corners[0] + SHARES[1] * corners[1] + SHARES[2] * corners[2]
}
