//! Puts a model into another unit, and turns it for formats that have another side up.

use super::normals::parts_of;
use super::{Corners, Model, Up};
use crate::memory::filled;
use glint_num::nearest_f32;
use glint_plugin::fault::Done;
use std::sync::Arc;

/// What the coordinates of a model mean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// How many millimeters their unit has.
    pub unit: f64,
    /// Which of them goes up.
    pub up: Up,
}

/// The `model`, whose coordinates mean what `from` says, with those that say the same in the frame `to`.
pub fn placed(model: &Model, from: Frame, to: Frame) -> Done<Model> {
    let scale = from.unit / to.unit;
    // The front stays the front: it is towards -y where z is up, and towards z where y is up.
    let turns = match (from.up, to.up) {
        (Up::Y, Up::Z) => Some(1),
        (Up::Z, Up::Y) => Some(-1),
        _ => None,
    };
    let mut placed = model.clone();
    placed.about.unit = Some(to.unit);
    placed.about.up = Some(to.up);
    if (scale - 1.0).abs() > 0.0 || turns.is_some() {
        let side = f64::from(turns.unwrap_or(1));
        let moved = |[x, y, z]: [f64; 3]| match turns {
            None => [x, y, z],
            Some(_) => [x, -side * z, side * y],
        };
        let mut points = filled(model.points.len(), 0.0_f32)?;
        for (place, own) in points
            .as_chunks_mut::<3>()
            .0
            .iter_mut()
            .zip(model.points.as_chunks::<3>().0)
        {
            *place = moved(own.map(|along| f64::from(along) * scale)).map(nearest_f32);
        }
        placed.points = Arc::new(points);
        placed.origin = moved(model.origin.map(|along| along * scale));
        if let (Some(side), Some(normals)) = (turns, &model.corners.normals) {
            placed.corners = Corners {
                normals: Some(Arc::new(turned(normals, side)?)),
                ..placed.corners
            };
        }
    }
    Ok(placed)
}

/// The packed `normals` of a model that is turned to one `side`: ten bits each for x, y and z, with 512 as the middle.
fn turned(normals: &[u32], side: i32) -> Done<Vec<u32>> {
    let mut turned = filled(normals.len(), 0_u32)?;
    for (turned, normal) in turned.iter_mut().zip(normals).filter(|(_, normal)| **normal != 0) {
        let [_, y, z] = parts_of(*normal);
        *turned = (normal & 1023) | ((512 - side * z).unsigned_abs() << 10) | ((512 + side * y).unsigned_abs() << 20);
    }
    Ok(turned)
}
