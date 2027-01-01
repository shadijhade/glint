//! Says what color a triangle has at a place of a picture: its material's, in the light that falls on it there.

use super::camera::Camera;
use super::coats::{Coat, Surface};
use super::light::{BRIGHT, FAR, FILL, KEY};
use super::paint::Shades;
use super::textures::{SOLID, Texels};
use super::{Shape, corners_of};
use crate::model::colors::is_colored;
use crate::model::normals::parts_of;
use crate::model::{Vector, dot, length, three};
use glint_num::nearest_f64;
use glint_plugin::math;

/// What a picture of a model is drawn from.
pub struct Scene<'a> {
    /// What is drawn.
    pub shape: &'a Shape,
    /// Which way the surface faces at each corner of the model's triangles, packed.
    pub normals: &'a [u32],
    /// What the model wears.
    pub coat: &'a Coat,
    /// From where it is looked at.
    pub camera: &'a Camera,
    /// Where the points of the shape are in the picture.
    pub places: &'a [f32],
    /// So many times this many places are looked at for each pixel.
    pub samples: f64,
    /// Whether the edges of the triangles are drawn too.
    pub has_edges: bool,
}

/// How dark the edges of triangles are, and how many pixels wide. Triangles that are smaller than this have none.
const EDGE_DARK: f64 = 0.7;
const EDGE_WIDE: f64 = 1.2;
const EDGE_FROM: f64 = 2.5;

/// How much darker and how much brighter a surface is where it is seen from the side.
const RIM_DARK: f64 = 0.4;
const RIM_BRIGHT: f64 = 0.09;

/// How round the edge of the shadow is: it begins that much before a surface faces away from the lamp.
const ROUND: f64 = 0.3;

/// What is known of a place.
struct Place {
    /// How much each corner of the triangle counts there.
    shares: Vector,
    /// Twice how large the triangle is, in samples. Less than nothing is for one that is seen from behind.
    size: f64,
    /// Where it is, in radiuses from the middle: to the right, up, and towards the viewer.
    at: Vector,
}

/// How much light falls on a surface, by how far it faces the lamp: from 1 for right to it down to -1.
fn fallen(facing: f64) -> f64 {
    if facing >= ROUND {
        facing
    } else if facing <= -ROUND {
        0.0
    } else {
        (facing + ROUND) * (facing + ROUND) / (4.0 * ROUND)
    }
}

/// Shades the triangles of a scene.
pub struct Shader<'a> {
    scene: &'a Scene<'a>,
    /// Which way is to the right, up, and towards the viewer in the model, each 1 long.
    ways: [Vector; 3],
    bright: &'static [f32; 256],
    solid: &'static [f32; 256],
    key: Vector,
    fill: Vector,
}

impl<'a> Shader<'a> {
    /// One for this `scene`.
    #[must_use]
    pub fn of(scene: &'a Scene<'a>) -> Self {
        let Camera { right, up, near, .. } = scene.camera;
        let size = math::hypot(&right[..3]);
        Self {
            scene,
            ways: [right, up, near].map(|way| three(way, 0).map(|along| along / size)),
            bright: &BRIGHT,
            solid: &SOLID,
            key: *KEY,
            fill: *FILL,
        }
    }

    /// The number that a triangle of the shape has in the model.
    fn own(&self, number: usize) -> usize {
        let numbers = self.scene.shape.numbers.as_ref();
        numbers.map_or(number, |numbers| numbers[number] as usize)
    }

    /// Whether there is something of a triangle at a place, for one whose picture has holes.
    #[must_use]
    pub fn is_there(&self, number: usize, x: usize, y: usize) -> bool {
        let coat = self.scene.coat;
        let own = self.own(number);
        let surface = coat.surface_at(own);
        let (Some(texels), Some(uvs)) = (&surface.texels, &coat.uvs) else {
            return true;
        };
        let corners = corners_of(&self.scene.shape.triangles, number);
        let place = self.locate(corners, self.weigh(corners, x, y), x, y);
        self.cover(texels, uvs, own * 6, &place)[3] >= surface.cut
    }

    /// How much the `corners` count at a sample, as far as the picture alone says that, and how large the triangle is.
    fn weigh(&self, [a, b, c]: [usize; 3], column: usize, row: usize) -> (Vector, f64) {
        let places = self.scene.places;
        let at = |place: usize| f64::from(places[place]);
        let from = [at(a), at(a + 1)];
        let to = |place: usize| [at(place) - from[0], at(place + 1) - from[1]];
        let here = [nearest_f64(column) + 0.5 - from[0], nearest_f64(row) + 0.5 - from[1]];
        let (to_b, to_c) = (to(b), to(c));
        let size = to_b[0] * to_c[1] - to_c[0] * to_b[1];
        let second = ((here[0] * to_c[1] - to_c[0] * here[1]) / size).clamp(0.0, 1.0);
        let third = ((to_b[0] * here[1] - here[0] * to_b[1]) / size)
            .max(0.0)
            .min(1.0 - second);
        // Down is more in a picture, so what goes around to the left there has less than nothing before this.
        ([1.0 - second - third, second, third], -size)
    }

    /// Finds where the place is in the model. The nearer a corner is, the less of what is around it is on a pixel.
    fn locate(&self, corners: [usize; 3], (shares, size): (Vector, f64), column: usize, row: usize) -> Place {
        let Camera {
            middle,
            focus,
            distance,
            ..
        } = self.scene.camera;
        let places = self.scene.places;
        let nears: Vector = std::array::from_fn(|corner| shares[corner] * f64::from(places[corners[corner] + 2]));
        let near = nears[0] + nears[1] + nears[2];
        Place {
            shares: nears.map(|own| own / near),
            size,
            at: [
                (nearest_f64(column) + 0.5 - middle[0]) / (focus * near),
                (middle[1] - nearest_f64(row) - 0.5) / (focus * near),
                distance - 1.0 / near,
            ],
        }
    }

    /// How dark the edge is that is next to a place, by how much the corner across from it counts, and by how long the edges
    /// are.
    fn edge(&self, [a, b, c]: [usize; 3], (shares, size): (Vector, f64)) -> f64 {
        let places = self.scene.places;
        let across = |from: usize, to: usize| {
            let along = |axis: usize| f64::from(places[to + axis]) - f64::from(places[from + axis]);
            length([along(0), along(1), 0.0])
        };
        let across = [across(b, c), across(c, a), across(a, b)];
        let size = size.abs() / self.scene.samples;
        let to: Vector = std::array::from_fn(|corner| (shares[corner] * size) / across[corner]);
        let shown = (size / across[0].max(across[1]).max(across[2]) - EDGE_FROM) / (EDGE_FROM * 2.0);
        let dark = shown.clamp(0.0, 1.0) * (EDGE_WIDE - to[0].min(to[1]).min(to[2])).clamp(0.0, 1.0);
        EDGE_DARK * dark
    }

    /// Which way the surface faces there, 1 long, by the packed normals from `at` on. What is seen always faces the viewer.
    fn face(&self, at: usize, shares: Vector) -> Vector {
        let mut way = [0.0; 3];
        for (normal, share) in three(self.scene.normals, at).into_iter().zip(shares) {
            for (way, part) in way.iter_mut().zip(parts_of(normal)) {
                *way += share * f64::from(part);
            }
        }
        let size = length(way);
        let [right, up, near] = self.ways.map(|own| dot(way, own));
        let scale = (if near < 0.0 { -1.0 } else { 1.0 }) / if size == 0.0 { 1.0 } else { size };
        [right * scale, up * scale, near * scale]
    }

    /// The packed colors of the corners, from `at` on, in place of the material's. One without any keeps that.
    fn mix(&self, colors: &[u32], at: usize, shares: Vector, own: [f64; 4]) -> [f64; 4] {
        let corners = three(colors, at);
        std::array::from_fn(|part| {
            let steps = if part == 3 { self.solid } else { self.bright };
            let of = |corner: usize| {
                let color = corners[corner];
                let bright = || f64::from(steps[usize::from(color.to_le_bytes()[part])]);
                shares[corner] * if color == 0 { own[part] } else { bright() }
            };
            of(0) + of(1) + of(2)
        })
    }

    /// What the picture has there, where the corners say in `uvs` from `at` on.
    fn cover(&self, texels: &Texels, uvs: &[f32], at: usize, place: &Place) -> [f64; 4] {
        let [width, height] = texels.size();
        let uv = |number: usize| f64::from(uvs[at + number]);
        let (b_x, b_y) = (uv(2) - uv(0), uv(3) - uv(1));
        let (c_x, c_y) = (uv(4) - uv(0), uv(5) - uv(1));
        let covered = (((b_x * c_y - c_x * b_y) / place.size).abs() * width * height).sqrt();
        let [_, second, third] = place.shares;
        let there = [uv(0) + second * b_x + third * c_x, uv(1) + second * b_y + third * c_y];
        texels.at(there, covered * self.scene.samples)
    }

    /// A `color` in the light that falls on a surface that is there and faces this `way`.
    fn light(&self, color: [f64; 4], surface: &Surface, place: &Place, way: Vector) -> [f64; 4] {
        let Camera { sky, distance, .. } = self.scene.camera;
        let [x, y, z] = way;
        let at = place.at;
        // From here to the lamp, to the viewer, and halfway between them: what faces there shines.
        let to_lamp: Vector = std::array::from_fn(|axis| self.key[axis] * FAR - at[axis]);
        let lamp = 1.0 / length(to_lamp);
        let eye_z = distance - at[2];
        let eye = 1.0 / length([at[0], at[1], eye_z]);
        let halfway = [
            to_lamp[0] * lamp - at[0] * eye,
            to_lamp[1] * lamp - at[1] * eye,
            to_lamp[2] * lamp + eye_z * eye,
        ];
        let half = dot(way, halfway) / length(halfway);
        let highlight = if half > 0.4 {
            surface.shine * math::pow(half, surface.power)
        } else {
            0.0
        };
        let key = fallen(dot(way, to_lamp) * lamp) * lamp * FAR;
        let fill = dot(way, self.fill).max(0.0);
        let above = 0.5 + (y * sky[1]).midpoint(z * sky[2]);
        let soft = 0.1 + 0.74 * key + 0.1 * fill + 0.16 * above;
        // What faces to the side is darker if it is bright, and brighter if it is dark: so it stands out on any ground.
        let side = 1.0 - (z * eye_z - x * at[0] - y * at[1]).max(0.0) * eye;
        let rim = side * side * side;
        // Metal has no color of its own. It shows what is around it: the sky, and the ground.
        let mirrored = 0.5 + (2.0 * z * y * sky[1]).midpoint((2.0 * z * z - 1.0) * sky[2]);
        let of_metal = 0.12 + 0.6 * mirrored * mirrored + 0.25 * key + highlight;
        let metal = surface.metal;
        let own = (metal * of_metal + (1.0 - metal) * soft) * (1.0 - RIM_DARK * rim);
        let white = (1.0 - metal) * highlight + RIM_BRIGHT * rim;
        let [red, green, blue, solid] = color;
        let [red, green, blue] = [red, green, blue].map(|part| part * own + white);
        [red, green, blue, solid]
    }
}

impl Shades for Shader<'_> {
    fn shade(&mut self, number: usize, x: usize, y: usize) -> [f64; 4] {
        let coat = self.scene.coat;
        let own = self.own(number);
        let corners = corners_of(&self.scene.shape.triangles, number);
        let weight = self.weigh(corners, x, y);
        let edge = if self.scene.has_edges {
            self.edge(corners, weight)
        } else {
            0.0
        };
        let place = self.locate(corners, weight, x, y);
        let back = coat.back.as_ref().filter(|_| place.size < 0.0);
        let surface = back.unwrap_or_else(|| coat.surface_at(own));
        let [red, green, blue] = surface.color;
        let mut color = [red, green, blue, surface.solid];
        if let Some(colors) = coat.colors.as_ref().filter(|colors| is_colored(colors, own * 3)) {
            color = self.mix(colors, own * 3, place.shares, color);
        }
        if let (Some(uvs), Some(texels)) = (&coat.uvs, &surface.texels) {
            let found = self.cover(texels, uvs, own * 6, &place);
            for (color, found) in color.iter_mut().zip(found) {
                *color *= found;
            }
        }
        if !surface.is_lit {
            let way = self.face(own * 3, place.shares);
            color = self.light(color, surface, &place, way);
        }
        if self.scene.has_edges {
            for color in color.iter_mut().take(3) {
                *color *= 1.0 - edge;
            }
        }
        color
    }
}
