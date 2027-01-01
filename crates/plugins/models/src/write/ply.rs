//! Writes PLY: points with their colors, and triangles between them.

use super::Sink;
use super::colors::colors_of_corners;
use crate::memory::filled;
use crate::model::joined::{Columns, Joined, join_rows};
use crate::model::normals::way_of;
use crate::model::{Model, place_of, small, three};
use crate::pause::Pause;
use glint_num::{nearest_f32, nearest_f64};
use glint_plugin::fault::Done;

/// How many points or triangles are written at once.
const AT_ONCE: usize = 1 << 16;

/// Writes a `model`. `picture` is the name of a file beside it, for one that has one picture everywhere.
pub fn write(model: &Model, picture: Option<&str>, sink: &mut dyn Sink, pause: Pause<'_>) -> Done {
    let count = model.count();
    let colors = if picture.is_some() {
        None
    } else {
        colors_of_corners(model)?
    };
    let joined = if model.is_cloud() {
        let mut firsts = filled(model.points.len() / 3, 0_u32)?;
        for (point, first) in firsts.iter_mut().enumerate() {
            *first = small(point);
        }
        Joined {
            numbers: Vec::new(),
            firsts,
        }
    } else {
        let colors = colors.as_ref().map(|colors| Columns::Of(colors));
        let columns: Vec<Columns<'_>> = std::iter::once(Columns::Of(&model.triangles)).chain(colors).collect();
        join_rows(&columns, model.triangles.len())?
    };
    let normals = model.corners.normals.as_ref().filter(|_| model.is_cloud());
    let uvs = model.corners.uvs.as_ref().filter(|_| picture.is_some());
    // Far from zero, 32 bits would be too few for a place.
    let is_far = model.origin.iter().any(|along| *along != 0.0);
    let points = joined.firsts.len();
    let mut head = vec![
        "ply".to_owned(),
        "format binary_little_endian 1.0".to_owned(),
        "comment Written by Models for Glint".to_owned(),
    ];
    head.extend(picture.map(|picture| format!("comment TextureFile {picture}")));
    head.push(format!("element vertex {points}"));
    let kind = if is_far { "double" } else { "float" };
    head.extend(["x", "y", "z"].map(|axis| format!("property {kind} {axis}")));
    if normals.is_some() {
        head.extend(["nx", "ny", "nz"].map(|axis| format!("property float {axis}")));
    }
    if colors.is_some() {
        head.extend(["red", "green", "blue", "alpha"].map(|part| format!("property uchar {part}")));
    }
    if count > 0 {
        head.push(format!("element face {count}"));
        head.push("property list uchar int vertex_indices".to_owned());
        head.extend(uvs.map(|_| "property list uchar float texcoord".to_owned()));
    }
    head.push("end_header\n".to_owned());
    sink.add(head.join("\n").as_bytes())?;
    let all = nearest_f64(points + count);
    let floats = |bytes: &mut Vec<u8>, way: &[f64]| {
        bytes.extend(way.iter().flat_map(|along| nearest_f32(*along).to_le_bytes()));
    };
    let mut done = 0;
    for some in joined.firsts.chunks(AT_ONCE) {
        let mut bytes = Vec::new();
        for corner in some {
            let corner = *corner as usize;
            let point = if model.is_cloud() {
                small(corner)
            } else {
                model.triangles[corner]
            };
            let place = place_of(&model.points, point);
            if is_far {
                let far = place.iter().zip(model.origin).map(|(along, origin)| along + origin);
                bytes.extend(far.flat_map(f64::to_le_bytes));
            } else {
                floats(&mut bytes, &place);
            }
            if let Some(normals) = normals {
                floats(&mut bytes, &way_of(normals[corner]));
            }
            if let Some(colors) = &colors {
                bytes.extend(colors[corner].to_le_bytes());
            }
        }
        sink.add(&bytes)?;
        done += some.len();
        pause(nearest_f64(done), all)?;
    }
    for first in (0..count).step_by(AT_ONCE) {
        let mut bytes = Vec::new();
        for triangle in first..count.min(first + AT_ONCE) {
            bytes.push(3);
            bytes.extend(
                three(&joined.numbers, triangle * 3)
                    .into_iter()
                    .flat_map(u32::to_le_bytes),
            );
            let Some(uvs) = uvs else { continue };
            bytes.push(6);
            for uv in uvs[triangle * 6..triangle * 6 + 6].as_chunks::<2>().0 {
                // Here a picture begins at its lower edge.
                floats(&mut bytes, &[f64::from(uv[0]), 1.0 - f64::from(uv[1])]);
            }
        }
        sink.add(&bytes)?;
        pause(nearest_f64(points + count.min(first + AT_ONCE)), all)?;
    }
    Ok(())
}
