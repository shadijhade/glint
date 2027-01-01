//! Writes STL: 50 bytes for each triangle, and nothing about colors, parts or units.

use super::Sink;
use crate::model::normals::face_of;
use crate::model::{Model, place_of, small};
use crate::pause::Pause;
use crate::read::stl::RECORD;
use glint_num::{nearest_f32, nearest_f64};
use glint_plugin::fault::Done;
use glint_plugin::math;

const HEAD: usize = 84;

/// How many triangles are written at once.
const AT_ONCE: usize = 20_000;

/// How much a point can be off, in the unit of the file.
const MOST_OFF: f64 = 1.0 / 1_000.0;

/// Whether a model can stay where it is once it is so many `times` as large. Far from zero, 32 bits can be too few for its
/// shape.
#[must_use]
pub fn can_stay(model: &Model, times: f64) -> bool {
    if model.origin.iter().all(|along| *along == 0.0) {
        return true;
    }
    model.points.iter().enumerate().all(|(at, along)| {
        let place = (f64::from(*along) + model.origin[at % 3]) * times;
        (f64::from(nearest_f32(place)) - place).abs() <= MOST_OFF
    })
}

/// Writes a `model`.
pub fn write(model: &Model, sink: &mut dyn Sink, pause: Pause<'_>) -> Done {
    let origin = if can_stay(model, 1.0) { model.origin } else { [0.0; 3] };
    let count = model.count();
    // It must not begin with "solid", as that is for the ones that are a text.
    let mut head = b"Written by Models for Glint".to_vec();
    head.resize(HEAD - 4, 0);
    head.extend(small(count).to_le_bytes());
    sink.add(&head)?;
    let mut bytes = Vec::with_capacity(AT_ONCE * RECORD);
    for (number, some) in model.triangles.as_chunks::<3>().0.chunks(AT_ONCE).enumerate() {
        bytes.clear();
        for corners in some {
            let face = face_of(&model.points, *corners).map(|along| f64::from(nearest_f32(along)));
            let size = math::hypot(&face);
            let size = if size == 0.0 || size.is_nan() { 1.0 } else { size };
            let places = corners.map(|corner| {
                let place = place_of(&model.points, corner);
                std::array::from_fn(|axis| place[axis] + origin[axis])
            });
            let ways = std::iter::once(face.map(|along| along / size)).chain(places);
            for along in ways.flatten() {
                bytes.extend_from_slice(&nearest_f32(along).to_le_bytes());
            }
            // Some programs have a color there.
            bytes.extend_from_slice(&[0; 2]);
        }
        sink.add(&bytes)?;
        pause(nearest_f64(number * AT_ONCE + some.len()), nearest_f64(count))?;
    }
    Ok(())
}
