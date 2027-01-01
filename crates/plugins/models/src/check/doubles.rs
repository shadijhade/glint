//! Takes out the triangles that are none: those that have a corner twice, and those that are there already.

use super::edges::{Rings, before};
use super::mesh::{Mesh, count_of};
use crate::memory::filled;
use crate::model::leaders::{join, leader_of, leaders_of};
use crate::model::small;
use glint_plugin::fault::Done;

/// A mesh in which all triangles lie between three different points, and none is there twice.
#[derive(Debug)]
pub struct Clean {
    /// The mesh.
    pub mesh: Mesh,
    /// How its edges lie next to each other.
    pub rings: Rings,
    /// How many triangles had a corner twice.
    pub empty: usize,
    /// How many were there already.
    pub doubles: usize,
    /// Which triangles were there from their other side too.
    pub had_back: Vec<bool>,
}

impl Clean {
    /// What is left of a `mesh`.
    pub fn of(mesh: Mesh) -> Done<Self> {
        let is_empty: Vec<bool> = mesh.triangles.as_chunks::<3>().0.iter().map(is_line).collect();
        let whole = mesh.without(&is_empty)?.unwrap_or(mesh);
        let rings = Rings::of(&whole.triangles, whole.points())?;
        let (is_out, had_back) = doubles_in(&whole, &rings)?;
        let empty = count_of(&is_empty);
        let Some(clean) = whole.without(&is_out)? else {
            return Ok(Self {
                mesh: whole,
                rings,
                empty,
                doubles: 0,
                had_back,
            });
        };
        let stays = had_back.iter().zip(&is_out).filter(|(_, is_out)| !**is_out);
        Ok(Self {
            rings: Rings::of(&clean.triangles, clean.points())?,
            mesh: clean,
            empty,
            doubles: count_of(&is_out) - count_of(&had_back),
            had_back: stays.map(|(had_back, _)| *had_back).collect(),
        })
    }
}

/// Whether a triangle has a corner twice.
fn is_line([a, b, c]: &[u32; 3]) -> bool {
    a == b || b == c || a == c
}

/// Which triangles go of those between the same three points, and which stay without their back.
fn doubles_in(mesh: &Mesh, rings: &Rings) -> Done<(Vec<bool>, Vec<bool>)> {
    let mut is_out = filled(mesh.count(), false)?;
    let mut is_pair = filled(mesh.count(), false)?;
    for number in 0..mesh.count() {
        if is_out[number] {
            continue;
        }
        let Some((front, back)) = same_as(&mesh.triangles, rings, number) else {
            continue;
        };
        for other in front.iter().chain(&back) {
            is_out[*other] = true;
        }
        if front.len() == back.len() {
            is_pair[number] = true;
        } else {
            is_out[if front.len() > back.len() { number } else { back[0] }] = false;
        }
    }
    if !is_pair.contains(&true) {
        return Ok((is_out, is_pair));
    }
    let had_back = surface_in(rings, &is_out, &is_pair)?;
    for (is_out, had_back) in is_out.iter_mut().zip(&had_back) {
        *is_out &= !had_back;
    }
    Ok((is_out, had_back))
}

/// The triangles with the same points as this one, itself too, by which way they face. Nothing if it is alone.
fn same_as(triangles: &[u32], rings: &Rings, number: usize) -> Option<(Vec<usize>, Vec<usize>)> {
    let edge = number * 3;
    let mut same: Option<(Vec<usize>, Vec<usize>)> = None;
    for other in rings.others(edge) {
        if triangles[before(other)] != triangles[edge + 2] {
            continue;
        }
        let (front, back) = same.get_or_insert_with(|| (vec![number], Vec::new()));
        let side = if triangles[other] == triangles[edge] {
            front
        } else {
            back
        };
        side.push(other / 3);
    }
    same
}

/// Which pairs are a part of the surface: some programs write it from both sides. Without them there would be a hole, or
/// nothing at all. The others are walls between two rooms, which are one without them.
fn surface_in(rings: &Rings, is_out: &[bool], is_pair: &[bool]) -> Done<Vec<bool>> {
    let mut leaders = leaders_of(is_pair.len())?;
    // How many more edges of the pairs that hang together would be open without them than closed.
    let mut open = filled(is_pair.len(), 0_i64)?;
    let pairs = || (0..is_pair.len()).filter(|number| is_pair[*number]);
    for number in pairs() {
        for edge in number * 3..number * 3 + 3 {
            let (mut others, mut left) = (Vec::new(), 0);
            for next in rings.others(edge).map(|other| other / 3) {
                left += usize::from(!is_out[next]);
                if is_pair[next] {
                    others.push(next);
                }
            }
            if left > 0 {
                open[number] += if left % 2 == 1 { 1 } else { -1 };
            } else if let [other] = *others {
                join(&mut leaders, small(number), small(other));
            }
        }
    }
    for number in pairs() {
        let leader = leader_of(&mut leaders, small(number)) as usize;
        if leader != number {
            open[leader] += open[number];
        }
    }
    let mut is_surface = filled(is_pair.len(), false)?;
    for number in pairs() {
        is_surface[number] = open[leader_of(&mut leaders, small(number)) as usize] >= 0;
    }
    Ok(is_surface)
}
