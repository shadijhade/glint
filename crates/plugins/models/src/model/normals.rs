//! Which way the surface of a model faces at each corner of its triangles: smooth where it is round, and sharp at edges.

use super::{Model, Vector, cross, dot, length, place_of, small, three, way};
use crate::memory::filled;
use glint_num::{nearest_f32, saturating_i32};
use glint_plugin::fault::Done;
use glint_plugin::{js, math};
use std::sync::{Arc, LazyLock};

/// Triangles that meet at a greater angle than this have an edge between them: the cosine of 40 degrees.
static SMOOTH: LazyLock<f64> = LazyLock::new(|| math::cos(40.0 * std::f64::consts::PI / 180.0));

/// Around a point with more triangles than this, as in the middle of a disc, not each is compared with each.
const FEW: usize = 48;

/// The normal along this way in 30 bits. It is never 0, so that this can say that there is none.
#[must_use]
pub fn packed(along: Vector) -> u32 {
    let size = length(along);
    if size.is_nan() || size <= 0.0 {
        return 0;
    }
    if size.is_infinite() {
        // The squares of large numbers have no room, though the numbers themselves have.
        let most = along.into_iter().map(f64::abs).fold(0.0, js::larger);
        return packed(along.map(|part| part / most));
    }
    let scale = 511.0 / size;
    let [x, y, z] = along.map(|part| (saturating_i32(js::round(part * scale)) + 512).unsigned_abs());
    x | (y << 10) | (z << 20)
}

/// The three numbers in a packed `normal`, from -512 to 511.
#[must_use]
pub fn parts_of(normal: u32) -> [i32; 3] {
    [0, 10, 20].map(|from| i32::try_from((normal >> from) & 1023).unwrap_or(0) - 512)
}

/// The way that a packed `normal` has, 1 long. Where there is none, that is up.
#[must_use]
pub fn way_of(normal: u32) -> Vector {
    if normal == 0 {
        return [0.0, 0.0, 1.0];
    }
    let parts = parts_of(normal).map(f64::from);
    let size = math::hypot(&parts);
    parts.map(|part| part / size)
}

/// The normals of a model: those of its file, and where it says none, those that its shape has.
pub fn normals_for(model: &Model) -> Done<Arc<Vec<u32>>> {
    let own = model.corners.normals.as_ref();
    if let Some(own) = own.filter(|own| model.is_cloud() || !own.contains(&0)) {
        return Ok(Arc::clone(own));
    }
    let mut normals = normals_of(&model.points, &model.triangles)?;
    if let Some(own) = own {
        for (normal, own) in normals.iter_mut().zip(own.iter()) {
            if *own != 0 {
                *normal = *own;
            }
        }
    }
    Ok(Arc::new(normals))
}

/// The normals of all corners of a model by its shape, packed.
pub fn normals_of(points: &[f32], triangles: &[u32]) -> Done<Vec<u32>> {
    let faces = faces_of(points, triangles)?;
    let around = Around::each(points.len() / 3, triangles)?;
    let mut normals = filled(triangles.len(), 0_u32)?;
    for point in 0..points.len() / 3 {
        let corners = around.of(point);
        if corners.len() <= FEW {
            smooth_few(&faces, corners, &mut normals);
        } else {
            smooth_many(&faces, corners, &mut normals);
        }
    }
    Ok(normals)
}

/// Which way each triangle faces: three numbers, which are twice as long as it is large.
pub fn faces_of(points: &[f32], triangles: &[u32]) -> Done<Vec<f32>> {
    let mut faces = filled(triangles.len(), 0.0_f32)?;
    for (face, corners) in faces
        .as_chunks_mut::<3>()
        .0
        .iter_mut()
        .zip(triangles.as_chunks::<3>().0)
    {
        *face = face_of(points, *corners).map(nearest_f32);
    }
    Ok(faces)
}

/// Which way the triangle between three points faces.
#[must_use]
pub fn face_of(points: &[f32], corners: [u32; 3]) -> Vector {
    let [a, b, c] = corners.map(|corner| place_of(points, corner));
    cross(way(a, b), way(a, c))
}

/// The corners of triangles around each point.
#[derive(Debug)]
pub struct Around {
    starts: Vec<u32>,
    corners: Vec<u32>,
}

impl Around {
    /// Those around each of so many `points`.
    pub fn each(points: usize, triangles: &[u32]) -> Done<Self> {
        let mut starts = filled(points + 1, 0_u32)?;
        for point in triangles {
            starts[*point as usize] += 1;
        }
        let mut sum = 0;
        for start in &mut starts {
            sum += *start;
            *start = sum;
        }
        // Each was the end of its corners, and going backwards makes it the beginning.
        let mut corners = filled(triangles.len(), 0_u32)?;
        for (corner, point) in triangles.iter().enumerate().rev() {
            let start = &mut starts[*point as usize];
            *start -= 1;
            corners[*start as usize] = small(corner);
        }
        Ok(Self { starts, corners })
    }

    /// The corners around one `point`, from the first to the last.
    #[must_use]
    pub fn of(&self, point: usize) -> &[u32] {
        &self.corners[self.starts[point] as usize..self.starts[point + 1] as usize]
    }
}

/// The face of the triangle that a corner belongs to.
fn face_at(faces: &[f32], corner: u32) -> Vector {
    three(faces, corner as usize / 3 * 3).map(f64::from)
}

/// Gives each of the `corners` around a point the mean of all triangles there that lie nearly as its own.
fn smooth_few(faces: &[f32], corners: &[u32], normals: &mut [u32]) {
    let smooth = *SMOOTH;
    let mut around = [([0.0; 3], 0.0); FEW];
    for (around, corner) in around.iter_mut().zip(corners) {
        let face = face_at(faces, *corner);
        *around = (face, length(face));
    }
    let around = &around[..corners.len()];
    for (corner, (own, size)) in corners.iter().zip(around) {
        let size = size * smooth;
        let mut sum = [0.0; 3];
        for (other, other_size) in around {
            if dot(*own, *other) < size * other_size {
                continue;
            }
            for (sum, other) in sum.iter_mut().zip(other) {
                *sum += other;
            }
        }
        normals[*corner as usize] = packed(sum);
    }
}

/// Triangles around a point that lie nearly the same way: the sum of their faces, how long that is, and their corners.
struct Group {
    sum: Vector,
    size: f64,
    members: Vec<u32>,
}

/// The same for many triangles around one point: each joins the first group that lies nearly as it does.
fn smooth_many(faces: &[f32], corners: &[u32], normals: &mut [u32]) {
    let smooth = *SMOOTH;
    let mut groups: Vec<Group> = Vec::new();
    for corner in corners {
        let own = face_at(faces, *corner);
        let size = math::hypot(&own);
        let group = groups
            .iter_mut()
            .find(|group| dot(own, group.sum) >= smooth * size * group.size);
        let Some(group) = group else {
            groups.push(Group {
                sum: own,
                size,
                members: vec![*corner],
            });
            continue;
        };
        for (sum, own) in group.sum.iter_mut().zip(own) {
            *sum += own;
        }
        group.size = math::hypot(&group.sum);
        group.members.push(*corner);
    }
    for group in groups {
        let normal = packed(group.sum);
        for corner in group.members {
            normals[corner as usize] = normal;
        }
    }
}
