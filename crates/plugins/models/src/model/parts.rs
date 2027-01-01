//! Which part of a model a triangle belongs to.

use super::{Model, small};
use crate::memory::filled;
use glint_plugin::fault::Done;

/// The number of the part of each triangle.
pub fn part_of_each(model: &Model) -> Done<Vec<u32>> {
    let mut part_of = filled(model.count(), 0_u32)?;
    for (number, part) in model.parts.iter().enumerate() {
        part_of[part.from..part.to].fill(small(number));
    }
    Ok(part_of)
}
