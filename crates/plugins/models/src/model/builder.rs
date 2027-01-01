//! Puts a model together while its file is read.

use super::colors::has_colors;
use super::points::{NOWHERE, Points};
use super::used::keep_used;
use super::{About, Corners, Material, Model, Part, Vector, place_of, plain, small, three};
use crate::memory::{extend, resize, too_large};
use glint_num::nearest_f32;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{js, say};
use std::collections::HashMap;
use std::sync::Arc;

/// How far from zero a model can lie before 32 bits are too few to say where its points are.
const FAR: f64 = 8192.0;

/// A model that isn't finished.
#[derive(Debug, Default)]
pub struct Builder {
    /// Its points.
    pub points: Points,
    /// How many triangles there are.
    pub count: usize,
    /// How many were left out, as one of their points is nowhere.
    pub broken: usize,
    /// The materials, the number of each by where it is in the memory, and the one that is used now.
    materials: Vec<Arc<Material>>,
    numbers: HashMap<usize, u32>,
    material: u32,
    triangles: Vec<u32>,
    parts: Vec<Part>,
    /// The name of the part that goes on, and its first triangle.
    part: (String, usize),
    origin: Vector,
    material_of: Option<Vec<u32>>,
    colors: Option<Vec<u32>>,
    normals: Option<Vec<u32>>,
    uvs: Option<Vec<f32>>,
}

/// What points have beside their places, for the corners of triangles that lie at them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Dress<'a> {
    /// A packed color for each.
    pub colors: Option<&'a [u32]>,
    /// A packed normal for each.
    pub normals: Option<&'a [u32]>,
    /// Two numbers for each: where it is on the picture.
    pub uvs: Option<&'a [f32]>,
}

impl Builder {
    /// One with room for as many triangles as its file says that there are.
    pub fn with_room(expected: usize) -> Done<Self> {
        let mut triangles = Vec::new();
        triangles.try_reserve_exact(expected * 3).map_err(|_| too_large())?;
        Ok(Self {
            triangles,
            ..Self::default()
        })
    }

    /// The number of the point that is there in the file.
    pub fn point(&mut self, place: Vector) -> Done<u32> {
        if self.points.places.is_empty() {
            self.origin = place.map(origin_of);
        }
        let [x, y, z] = self.origin;
        self.points.add([place[0] - x, place[1] - y, place[2] - z])
    }

    /// Where the point with this `number` is in the file. One that is nowhere has no numbers there.
    #[must_use]
    pub fn place_of(&self, number: u32) -> Vector {
        if number as usize >= self.points.count() {
            return [f64::NAN; 3];
        }
        let place = place_of(&self.points.places, number);
        std::array::from_fn(|axis| place[axis] + self.origin[axis])
    }

    /// Adds the triangle between three points, unless one of them is nowhere. It says whether it has.
    pub fn add(&mut self, corners: [u32; 3]) -> Done<bool> {
        let known = self.points.count();
        if corners.iter().any(|corner| *corner as usize >= known) {
            self.broken += 1;
            return Ok(false);
        }
        extend(&mut self.triangles, &corners)?;
        if self.material != 0 {
            let material_of = self.material_of.get_or_insert_default();
            resize(material_of, self.count + 1, 0)?;
            material_of[self.count] = self.material;
        }
        self.count += 1;
        Ok(true)
    }

    /// The triangles from here on have this `material`.
    pub fn use_material(&mut self, material: &Arc<Material>) {
        let used = self.materials.get(self.material as usize);
        if used.is_some_and(|used| Arc::ptr_eq(used, material)) {
            return;
        }
        // Those before the first one have none.
        if self.count > 0 && self.materials.is_empty() {
            self.number_of(&plain());
        }
        self.material = self.number_of(material);
    }

    fn number_of(&mut self, material: &Arc<Material>) -> u32 {
        let next = small(self.materials.len());
        let number = *self.numbers.entry(Arc::as_ptr(material).addr()).or_insert(next);
        if number == next {
            self.materials.push(Arc::clone(material));
        }
        number
    }

    /// Gives colors to the corners of the triangle that was added last.
    pub fn color(&mut self, colors: [u32; 3]) -> Done {
        dress_last(self.colors.get_or_insert_default(), self.count, colors)
    }

    /// Gives the triangle that was added last the packed normals of its corners.
    pub fn normal(&mut self, normals: [u32; 3]) -> Done {
        dress_last(self.normals.get_or_insert_default(), self.count, normals)
    }

    /// Says for a corner (0, 1 or 2) of the triangle that was added last where it is on the picture: across and down.
    pub fn uv(&mut self, corner: usize, place: [f64; 2]) -> Done {
        let at = self.count * 6 - 6;
        let uvs = self.uvs.get_or_insert_default();
        resize(uvs, at + 6, 0.0)?;
        // A broken file can have no number for it, or none that has room. Then it is at the edge.
        let place = place.map(|along| Some(nearest_f32(along)).filter(|along| along.is_finite()));
        for (to, along) in uvs[at + corner * 2..].iter_mut().zip(place) {
            *to = along.unwrap_or(0.0);
        }
        Ok(())
    }

    /// Gives the corners of the triangle that was added last what the points with the numbers `from` have.
    pub fn dress(&mut self, dress: Dress<'_>, from: [u32; 3]) -> Done {
        let each = |of: &[u32]| from.map(|point| of.get(point as usize).copied().unwrap_or(0));
        if let Some(colors) = dress.colors {
            self.color(each(colors))?;
        }
        if let Some(normals) = dress.normals {
            self.normal(each(normals))?;
        }
        let Some(uvs) = dress.uvs else { return Ok(()) };
        for (corner, point) in from.into_iter().enumerate() {
            let along = |at: usize| uvs.get(at).map_or(0.0, |along| f64::from(*along));
            let at = point as usize * 2;
            self.uv(corner, [along(at), along(at + 1)])?;
        }
        Ok(())
    }

    /// What is added from here on belongs to a part called `name`.
    pub fn begin_part(&mut self, name: &str) {
        self.end_part();
        self.part = (name.to_owned(), self.count);
    }

    fn end_part(&mut self) {
        let (name, from) = std::mem::take(&mut self.part);
        if self.count > from {
            self.parts.push(Part {
                name,
                from,
                to: self.count,
            });
        }
    }

    /// The model, and what its file says `about` it.
    pub fn finish(mut self, about: About) -> Done<Model> {
        if self.count == 0 {
            return Err(nothing());
        }
        self.end_part();
        let corners = self.count * 3;
        let mut points = self.points.places;
        keep_used(&mut points, &mut self.triangles)?;
        let whole = |list: Option<Vec<u32>>, length| {
            list.map(|mut list| {
                resize(&mut list, length, 0)?;
                Ok::<_, Fault>(Arc::new(list))
            })
            .transpose()
        };
        if self.materials.is_empty() {
            self.materials.push(plain());
        }
        let uvs = self.uvs.map(|mut uvs| {
            resize(&mut uvs, corners * 2, 0.0)?;
            Ok::<_, Fault>(Arc::new(uvs))
        });
        Ok(Model {
            points: Arc::new(points),
            origin: self.origin,
            triangles: Arc::new(self.triangles),
            parts: self.parts,
            materials: self.materials,
            material_of: whole(self.material_of, self.count)?,
            corners: Corners {
                colors: whole(self.colors.filter(|colors| has_colors(colors)), corners)?,
                normals: whole(self.normals, corners)?,
                uvs: uvs.transpose()?,
            },
            about: About {
                broken: self.broken,
                ..about
            },
        })
    }
}

/// Puts what its corners have at the end of a `list`, for the last one of `count` triangles.
fn dress_last(list: &mut Vec<u32>, count: usize, has: [u32; 3]) -> Done {
    let at = count * 3 - 3;
    resize(list, at + 3, 0)?;
    list[at..].copy_from_slice(&has);
    Ok(())
}

/// What is said of a file that could be a model, and has nothing in it.
#[must_use]
pub fn nothing() -> Fault {
    Fault::said(say!("There is no 3D model in it"))
}

/// Where a coordinate begins to count in a model with a point at `first`, unless that has no room in 32 bits.
#[must_use]
pub fn origin_of(first: f64) -> f64 {
    if first.abs() < FAR || !nearest_f32(first).is_finite() {
        0.0
    } else {
        js::round(first)
    }
}

/// Three of the `corners` of a polygon, by where they stand in it.
#[must_use]
pub fn of_ring(corners: &[u32], [a, b, c]: [usize; 3]) -> [u32; 3] {
    [a, b, c].map(|at| corners.get(at).copied().unwrap_or(NOWHERE))
}

/// The corners of the triangles that were cut from a polygon, three by three.
pub fn threes(cut: &[usize]) -> impl Iterator<Item = [usize; 3]> {
    (0..cut.len() / 3).map(|number| three(cut, number * 3))
}
