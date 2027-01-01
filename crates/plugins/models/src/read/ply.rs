//! PLY: points with colors and more, and faces between them. Scanners write it, often without any faces.

use super::beside::Missing;
use super::made_with::program_in;
use super::ply_head::{Element, Head, head_of};
use super::ply_rows::{Row, Rows};
use super::{Source, broken};
use crate::memory::filled;
use crate::model::builder::{Builder, Dress, nothing, threes};
use crate::model::cloud::Cloud;
use crate::model::colors::color_of;
use crate::model::normals::packed;
use crate::model::points::NOWHERE;
use crate::model::polygon::Cutter;
use crate::model::{About, Beyond, Material, Model, Shade, plain, white};
use glint_num::{nearest_f32, nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::{letters, math, say};
use std::sync::Arc;

/// Reads a PLY, and the pictures that it names.
pub fn read(source: &Source<'_>) -> Done<Model> {
    let head = head_of(source)?;
    let mut rows = Rows::of(source, &head)?;
    let Some(points) = head.elements.iter().find(|element| element.name == "vertex") else {
        return Err(nothing());
    };
    let has_faces = |element: &Element| element.count > 0 && matches!(&*element.name, "face" | "tristrips");
    let about = About {
        made_with: program_in(head.comments.iter().map(String::as_str)),
        ..About::default()
    };
    if !head.elements.iter().any(has_faces) {
        return read_cloud(&head, points, &mut rows, about);
    }
    let mut missing = Missing::default();
    let materials = materials_of(source, &head, &mut missing)?;
    let mut mesh = Mesh::of(points, materials)?;
    let mut is_whole = true;
    for element in &head.elements {
        is_whole = is_whole && mesh.take(element, &mut rows)?;
    }
    let mut notes = missing.notes();
    if !is_whole {
        notes.push(say!("The file ends too early, so something is missing"));
    }
    mesh.builder.finish(About { notes, ..about })
}

fn read_cloud(head: &Head, points: &Element, rows: &mut Rows<'_>, about: About) -> Done<Model> {
    let mut cloud = Cloud::new(points.count);
    let places = points.columns(["x", "y", "z"]);
    let normals = points.columns(["nx", "ny", "nz"]);
    let colors = Colors::of(points);
    for element in &head.elements {
        if !std::ptr::eq(element, points) {
            if !rows.each(element, |_| Ok(()))? {
                break;
            }
            continue;
        }
        rows.each(element, |row| {
            let along = |columns: [Option<usize>; 3]| columns.map(|column| row.value(column));
            let normal = packed(along(normals));
            cloud.add(
                along(places),
                colors.as_ref().map_or(0, |colors| colors.in_row(row)),
                normal,
            )
        })?;
        break;
    }
    cloud.finish(about)
}

/// The model that points and faces make.
struct Mesh {
    builder: Builder,
    cutter: Cutter,
    /// The number that each point of the file has in the model, and what it has beside its place.
    points: Vec<u32>,
    colors: Option<Vec<u32>>,
    uvs: Option<Vec<f32>>,
    materials: Vec<Arc<Material>>,
    /// How many points have been read.
    count: usize,
}

/// What a face says itself: where its corners lie on a picture, or a color.
#[derive(Clone, Copy, Default)]
struct Own<'a> {
    uvs: Option<&'a [f64]>,
    color: Option<u32>,
}

impl Mesh {
    fn of(points: &Element, materials: Vec<Arc<Material>>) -> Done<Self> {
        let has_uvs = materials.iter().any(|material| material.picture.is_some()) && uvs_in(points).is_some();
        let mut builder = Builder::default();
        if let Some(first) = materials.first() {
            builder.use_material(first);
        }
        Ok(Self {
            builder,
            cutter: Cutter::default(),
            points: filled(points.count, NOWHERE)?,
            colors: Colors::of(points).map(|_| filled(points.count, 0)).transpose()?,
            uvs: has_uvs.then(|| filled(points.count * 2, 0.0)).transpose()?,
            materials,
            count: 0,
        })
    }

    /// Reads all rows of an `element`, and says whether they were there.
    fn take(&mut self, element: &Element, rows: &mut Rows<'_>) -> Done<bool> {
        match &*element.name {
            "vertex" => self.take_points(element, rows),
            "face" => self.take_faces(element, rows),
            "tristrips" => rows.each(element, |row| self.add_strips(row.list(Some(0)).unwrap_or_default())),
            _ => rows.each(element, |_| Ok(())),
        }
    }

    fn take_points(&mut self, element: &Element, rows: &mut Rows<'_>) -> Done<bool> {
        let places = element.columns(["x", "y", "z"]);
        let uvs_at = uvs_in(element);
        let colors_at = Colors::of(element);
        rows.each(element, |row| {
            let at = self.count;
            let number = self.builder.point(places.map(|column| row.value(column)))?;
            if let Some(point) = self.points.get_mut(at) {
                *point = number;
            }
            if let (Some(colors), Some(of)) = (&mut self.colors, &colors_at)
                && let Some(color) = colors.get_mut(at)
            {
                *color = of.in_row(row);
            }
            if let Some(uvs) = &mut self.uvs {
                let place = uvs.get_mut(at * 2..at * 2 + 2).ok_or_else(broken)?;
                let [across, up] = uvs_at.map_or([f64::NAN; 2], |pair| pair.map(|column| row.value(Some(column))));
                place.copy_from_slice(&[across, 1.0 - up].map(nearest_f32));
            }
            self.count += 1;
            Ok(())
        })
    }

    fn take_faces(&mut self, element: &Element, rows: &mut Rows<'_>) -> Done<bool> {
        let [corners, others] = element.columns(["vertex_indices", "vertex_index"]);
        let [uvs, picture] = element.columns(["texcoord", "texnumber"]);
        let colors = Colors::of(element);
        rows.each(element, |row| {
            let ring = row.list(corners.or(others)).unwrap_or_default();
            let number = row.value(picture);
            let own = (number >= 0.0 && number.fract() <= 0.0).then(|| self.materials.get(saturating_usize(number)));
            let Some(material) = own.flatten().or_else(|| self.materials.first()).cloned() else {
                return Ok(());
            };
            self.builder.use_material(&material);
            // The points of a scan have the colors of its picture too, and both together would be too dark.
            if material.picture.is_some() && (uvs.is_some() || self.uvs.is_some()) {
                let own = Own {
                    uvs: row.list(uvs),
                    color: None,
                };
                self.add_polygon(ring, own, false)
            } else {
                let own = Own {
                    uvs: None,
                    color: colors.as_ref().map(|colors| colors.in_row(row)),
                };
                self.add_polygon(ring, own, true)
            }
        })
    }

    /// Adds a polygon between the points with the numbers in `corners`. These have what the points have, with their colors
    /// only if it `is_colored`, and what the face says itself.
    fn add_polygon(&mut self, corners: &[f64], own: Own<'_>, is_colored: bool) -> Done {
        let corners: Vec<u32> = corners.iter().map(|corner| self.number_of(*corner)).collect();
        let ring: Vec<u32> = corners
            .iter()
            .map(|corner| self.points.get(*corner as usize).copied().unwrap_or(NOWHERE))
            .collect();
        if ring.len() < 3 || ring.contains(&NOWHERE) {
            self.builder.broken += 1;
            return Ok(());
        }
        let dress = Dress {
            colors: self.colors.as_deref().filter(|_| is_colored),
            normals: None,
            uvs: self.uvs.as_deref(),
        };
        let uvs = own.uvs.filter(|uvs| uvs.len() >= corners.len() * 2);
        for three in threes(self.cutter.cut(&ring, &self.builder.points.places)?) {
            self.builder.add(three.map(|at| ring[at]))?;
            self.builder.dress(dress, three.map(|at| corners[at]))?;
            if let Some(color) = own.color {
                self.builder.color([color; 3])?;
            }
            for (corner, from) in three.into_iter().enumerate().filter(|_| uvs.is_some()) {
                let place = uvs.map_or([0.0; 2], |uvs| [uvs[from * 2], 1.0 - uvs[from * 2 + 1]]);
                self.builder.uv(corner, place)?;
            }
        }
        Ok(())
    }

    /// The point of the file that a face calls `number`.
    fn number_of(&self, number: f64) -> u32 {
        if number >= 0.0 && number < nearest_f64(self.points.len()) && number.fract() <= 0.0 {
            glint_num::saturating_u32(number)
        } else {
            NOWHERE
        }
    }

    /// Triangles that each have two points of the one before. A -1 ends a strip, and every other goes backwards.
    fn add_strips(&mut self, strips: &[f64]) -> Done {
        let mut begin = 0;
        for (at, number) in strips.iter().enumerate() {
            if *number < 0.0 {
                begin = at + 1;
            }
            if at < begin + 2 {
                continue;
            }
            let (first, second) = if (at - begin) % 2 == 1 {
                (at - 1, at - 2)
            } else {
                (at - 2, at - 1)
            };
            let corners = [strips[first], strips[second], *number].map(|number| self.number_of(number));
            let point = |corner: u32| self.points.get(corner as usize).copied().unwrap_or(NOWHERE);
            if self.builder.add(corners.map(point))? {
                let dress = Dress {
                    colors: self.colors.as_deref(),
                    normals: None,
                    uvs: self.uvs.as_deref(),
                };
                self.builder.dress(dress, corners)?;
            }
        }
        Ok(())
    }
}

/// Where a row says where it is on the picture: across and up. Each program has names of its own for that.
fn uvs_in(element: &Element) -> Option<[usize; 2]> {
    [["s", "t"], ["u", "v"], ["texture_u", "texture_v"]]
        .into_iter()
        .find_map(|names| match element.columns(names) {
            [Some(across), Some(up)] => Some([across, up]),
            _ => None,
        })
}

/// Where the rows of an element have a color.
enum Colors {
    /// Red, green, blue and how solid, each with the number that stands for all of it.
    Parts([(Option<usize>, f64); 4]),
    /// The points of a Gaussian splat have the mean color of what is seen of them from all sides.
    Splat([Option<usize>; 4]),
}

impl Colors {
    /// Those of an `element`, if it has any.
    fn of(element: &Element) -> Option<Self> {
        let columns = element.columns(["red", "green", "blue", "alpha"]);
        if columns.iter().take(3).all(Option::is_some) {
            // Some files have bytes for the colors, and a number from 0 to 1 for how solid they are.
            return Some(Self::Parts(columns.map(|column| {
                (
                    column,
                    column.map_or(1.0, |column| element.properties[column].kind.full()),
                )
            })));
        }
        let splat = element.columns(["f_dc_0", "f_dc_1", "f_dc_2", "opacity"]);
        splat.iter().all(Option::is_some).then_some(Self::Splat(splat))
    }

    /// The color of a `row`.
    fn in_row(&self, row: &Row) -> u32 {
        match self {
            Self::Parts(parts) => {
                let [red, green, blue, solid] = parts.map(|(column, full)| {
                    if column.is_some() {
                        row.value(column) / full
                    } else {
                        1.0
                    }
                });
                color_of(red, green, blue, solid)
            }
            Self::Splat(columns) => {
                let [red, green, blue, opacity] = columns.map(|column| row.value(column));
                let shown = |part: f64| 0.5 + 0.282_094_8 * part;
                color_of(shown(red), shown(green), shown(blue), 1.0 / (1.0 + math::exp(-opacity)))
            }
        }
    }
}

/// The materials of the faces: one for each picture that a comment names, or one for the colors of the points.
fn materials_of(source: &Source<'_>, head: &Head, missing: &mut Missing) -> Done<Vec<Arc<Material>>> {
    let is_colored = head.elements.iter().any(|element| Colors::of(element).is_some());
    let other = if is_colored { white() } else { plain() };
    let mut materials = Vec::new();
    for name in head.comments.iter().filter_map(|comment| picture_in(comment)) {
        let picture = source.picture(name, [Beyond::Again; 2], missing)?;
        materials.push(match picture {
            Some(picture) => Arc::new(Material {
                picture: Some(picture),
                ..Material::of(Shade::White)
            }),
            None => Arc::clone(&other),
        });
    }
    if materials.is_empty() {
        materials.push(other);
    }
    Ok(materials)
}

/// The picture that a `comment` names: "`TextureFile` wood.png".
fn picture_in(comment: &str) -> Option<&str> {
    let (key, rest) = comment.split_at_checked("TextureFile".len())?;
    let name = letters::trimmed(rest);
    let is_one = key.eq_ignore_ascii_case("TextureFile") && rest.starts_with(letters::is_space) && !name.is_empty();
    is_one.then_some(name)
}
