//! What a model is once it is read, whatever file it comes from: points, triangles between them, and how those look.

pub mod builder;
pub mod cloud;
pub mod colors;
pub mod joined;
pub mod leaders;
pub mod matrix;
pub mod measure;
pub mod normals;
pub mod parts;
pub mod placed;
pub mod points;
pub mod polygon;
pub mod sorted;
pub mod used;

use std::sync::{Arc, LazyLock};

/// A point, or a way in space: x, y and z.
pub type Vector = [f64; 3];

/// Which way is up in a file: along its y as in glTF, or along its z as for printers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Up {
    /// Along y.
    Y,
    /// Along z.
    Z,
}

/// A model.
#[derive(Debug, Clone)]
pub struct Model {
    /// Three numbers for each point: its way from the `origin`. No two of a part are equal, and all have triangles.
    pub points: Arc<Vec<f32>>,
    /// Where the points begin to count. That is zero, but for a model that is far from there.
    pub origin: Vector,
    /// Three points for each triangle, by their numbers. A cloud of points has no triangles.
    pub triangles: Arc<Vec<u32>>,
    /// Its parts, one after another.
    pub parts: Vec<Part>,
    /// Its materials, of which there is at least one.
    pub materials: Vec<Arc<Material>>,
    /// The material of each triangle, by its number. Without this all have the first.
    pub material_of: Option<Arc<Vec<u32>>>,
    /// What the corners of its triangles have.
    pub corners: Corners,
    /// What its file says of itself.
    pub about: About,
}

/// What each corner of the triangles has, three for each triangle. In a cloud it is what each point has.
#[derive(Debug, Clone, Default)]
pub struct Corners {
    /// Their colors, packed as [`colors::packed`] does it. 0 is where there is none but that of the material.
    pub colors: Option<Arc<Vec<u32>>>,
    /// Where they are on the picture of their material: across and down, from 0 to 1.
    pub uvs: Option<Arc<Vec<f32>>>,
    /// Which way the surface faces there, packed as [`normals::packed`] does it. 0 is where nobody says.
    pub normals: Option<Arc<Vec<u32>>>,
}

/// Triangles that belong together: those from `from` on up to `to`, which isn't one of them. No part is empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// What it is called.
    pub name: String,
    /// Its first triangle.
    pub from: usize,
    /// The one behind its last.
    pub to: usize,
}

/// How a triangle looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    /// What it is called.
    pub name: String,
    /// What it is like where nothing else says it.
    pub color: Shade,
    /// How solid it is: 0 is clear, and 1 lets nothing through.
    pub solid: f64,
    /// What lies on it.
    pub picture: Option<Arc<Texture>>,
    /// From this on, a place on the picture is solid, and else there is nothing: for leaves and fences.
    pub cut: Option<f64>,
    /// Whether its picture lets something through where that isn't solid.
    pub is_clear: bool,
    /// From 0 for a mirror to 1 for chalk.
    pub rough: f64,
    /// From 0 to 1 for metal.
    pub metal: f64,
    /// Whether its colors have their light in them already, as those of a scan.
    pub is_lit: bool,
}

/// The color of a material. Whether its file says it makes a difference for what is written.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shade {
    /// Nobody says it.
    Plain,
    /// White, as something else has the colors: a picture, or the corners of the triangles.
    White,
    /// Red, green and blue from 0 to 1, as a screen shows them.
    Of(Vector),
}

impl Shade {
    /// Red, green and blue from 0 to 1.
    #[must_use]
    pub const fn parts(self) -> Vector {
        match self {
            Self::Plain => [0.68, 0.76, 0.87],
            Self::White => [1.0; 3],
            Self::Of(parts) => parts,
        }
    }
}

/// A picture that lies on triangles.
#[derive(Debug, Clone, PartialEq)]
pub struct Texture {
    /// What it is called.
    pub name: String,
    /// Where its file lies beside the model, if it isn't in that: "textures\wood.png".
    pub beside: Option<String>,
    /// The bytes of its file, a PNG or a JPEG.
    pub bytes: Arc<[u8]>,
    /// What is beyond its edges, across and down.
    pub beyond: [Beyond; 2],
}

/// What is beyond the edge of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Beyond {
    /// The picture once more.
    Again,
    /// The same as in a mirror.
    Mirrored,
    /// What is at its edge.
    Edge,
}

/// What a file says of itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    /// How many millimeters its unit has. Many formats don't say.
    pub unit: Option<f64>,
    /// Which way is up.
    pub up: Option<Up>,
    /// The program that has made it.
    pub made_with: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// Who has made it.
    pub author: Option<String>,
    /// How many triangles were left out: those with points that don't exist, or lie nowhere.
    pub broken: usize,
    /// What isn't shown or converted, in words for the person.
    pub notes: Vec<String>,
    /// What else a new file won't have, as nothing here reads it.
    pub unread: Vec<String>,
}

impl Material {
    /// What a material in this color is before its file says more.
    #[must_use]
    pub const fn of(color: Shade) -> Self {
        Self {
            name: String::new(),
            color,
            solid: 1.0,
            picture: None,
            cut: None,
            is_clear: false,
            rough: 0.4,
            metal: 0.0,
            is_lit: false,
        }
    }
}

/// What a model looks like whose file doesn't say it. It is always the same one.
#[must_use]
pub fn plain() -> Arc<Material> {
    static PLAIN: LazyLock<Arc<Material>> = LazyLock::new(|| Arc::new(Material::of(Shade::Plain)));
    Arc::clone(&PLAIN)
}

/// What a cloud of points has, and faces whose points have the colors. It is always the same one.
#[must_use]
pub fn white() -> Arc<Material> {
    static WHITE: LazyLock<Arc<Material>> = LazyLock::new(|| Arc::new(Material::of(Shade::White)));
    Arc::clone(&WHITE)
}

impl Model {
    /// How many triangles it has. A cloud of points has none.
    #[must_use]
    pub fn count(&self) -> usize {
        self.triangles.len() / 3
    }

    /// Whether it has only points.
    #[must_use]
    pub fn is_cloud(&self) -> bool {
        self.triangles.is_empty()
    }

    /// The material of a `triangle`, by its number.
    #[must_use]
    pub fn material_at(&self, triangle: usize) -> &Arc<Material> {
        let number = self.material_of.as_ref().map_or(0, |of| of[triangle] as usize);
        &self.materials[number]
    }
}

/// A `number` of something as the lists have it. There is never more of anything than has room in these.
#[must_use]
pub fn small(number: usize) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

/// The three that stand from `at` on in `list`.
#[must_use]
pub fn three<T: Copy>(list: &[T], at: usize) -> [T; 3] {
    [list[at], list[at + 1], list[at + 2]]
}

/// Where the point with this `number` is, with all that it has.
#[must_use]
pub fn place_of(points: &[f32], number: u32) -> Vector {
    three(points, number as usize * 3).map(f64::from)
}

/// The way from `from` to `to`.
#[must_use]
pub fn way(from: Vector, to: Vector) -> Vector {
    [to[0] - from[0], to[1] - from[1], to[2] - from[2]]
}

/// How long a way is, as it is mostly reckoned: [`glint_plugin::math::hypot`] can end one bit beside it.
#[must_use]
pub fn length(way: Vector) -> f64 {
    dot(way, way).sqrt()
}

/// How far two ways go together.
#[must_use]
pub fn dot(one: Vector, other: Vector) -> f64 {
    one[0] * other[0] + one[1] * other[1] + one[2] * other[2]
}

/// The way that stands on both, as long as the parallelogram between them is large.
#[must_use]
pub fn cross(one: Vector, other: Vector) -> Vector {
    [
        one[1] * other[2] - one[2] * other[1],
        one[2] * other[0] - one[0] * other[2],
        one[0] * other[1] - one[1] * other[0],
    ]
}
