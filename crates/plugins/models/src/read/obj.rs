//! OBJ: points, polygons between them, and the names of materials, line by line.

use super::Source;
use super::beside::{Missing, more_pictures};
use super::made_with::program_in;
use super::mtl::{self, ObjMaterial};
use super::text::{Lines, Words, text_of};
use crate::memory::{extend, push, resize};
use crate::model::builder::{Builder, threes};
use crate::model::cloud::Cloud;
use crate::model::colors::{color_of, made_solid};
use crate::model::normals::packed;
use crate::model::points::NOWHERE;
use crate::model::polygon::Cutter;
use crate::model::{About, Material, Model, Shade, Up, small};
use glint_num::nearest_f32;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{js, letters, say};
use std::collections::{HashMap, HashSet};

const LINE_END: u8 = b'\n';

/// A color without any light in it.
const BLACK: u32 = 0xff00_0000;

/// The units that can stand in a comment, in millimeters.
pub const UNITS: [(&str, f64); 5] = [
    ("millimeters", 1.0),
    ("centimeters", 10.0),
    ("meters", 1000.0),
    ("inches", 25.4),
    ("feet", 304.8),
];

/// Reads an OBJ, and what it names that lies beside it.
pub fn read(source: &Source<'_>) -> Done<Model> {
    let head = source.bytes(0, 1 << 12)?;
    // Compilers call the parts of a program so too, and those have bytes in them that no text has.
    if head.contains(&0) {
        return Err(Fault::said(say!(
            "It comes from a compiler and has a part of a program in it, not a 3D model"
        )));
    }
    let mut reader = Reader::of(source);
    let mut lines = Lines::of(source, 0)?;
    while lines.read()? {
        reader.read(&mut Words::of(lines.part()))?;
    }
    reader.finish(&text_of(&head))
}

/// A corner of a polygon: the numbers that the file has for its point, its place on the picture and its normal. They begin
/// at 0, and where there is none it is [`NOWHERE`].
#[derive(Debug, Clone, Copy)]
struct Corner {
    point: u32,
    uv: u32,
    normal: u32,
}

struct Reader<'a> {
    source: Source<'a>,
    builder: Builder,
    cutter: Cutter,
    /// For each point of the file its number in the model, as the file can have the same one several times.
    points: Vec<u32>,
    colors: Option<Vec<u32>>,
    /// What the brightest color has of red, green and blue. Most files count to 1, and some to 255.
    full_color: f64,
    uvs: Vec<f32>,
    normals: Vec<u32>,
    /// The polygon that is read, and the numbers that its points have in the model.
    corners: Vec<Corner>,
    ring: Vec<u32>,
    /// The names of the files with materials that have been read. Some programs name theirs again for each object.
    libraries: HashSet<String>,
    /// The first of them that isn't there, and all pictures that aren't.
    missing_library: Option<String>,
    missing: Missing,
    materials: HashMap<String, ObjMaterial>,
    material: Option<ObjMaterial>,
    has_objects: bool,
}

impl<'a> Reader<'a> {
    fn of(source: &Source<'a>) -> Self {
        Self {
            source: *source,
            builder: Builder::default(),
            cutter: Cutter::default(),
            points: Vec::new(),
            colors: None,
            full_color: 1.0,
            uvs: Vec::new(),
            normals: Vec::new(),
            corners: Vec::new(),
            ring: Vec::new(),
            libraries: HashSet::new(),
            missing_library: None,
            missing: Missing::default(),
            materials: HashMap::new(),
            material: None,
            has_objects: false,
        }
    }

    fn read(&mut self, words: &mut Words<'_>) -> Done {
        while !words.is_at_end() {
            let first = words.next();
            let second = words.ahead(1);
            let is_alone = matches!(second, b' ' | b'\t');
            match first {
                b'v' if is_alone => self.add_point(words.after(1))?,
                b'v' if second == b't' => self.add_uv(words.after(2))?,
                b'v' if second == b'n' => {
                    let way = words.after(2).three();
                    push(&mut self.normals, packed(way))?;
                }
                b'f' if is_alone => self.add_polygon(words.after(1))?,
                b'o' if is_alone => self.begin_part(&words.after(1).rest(), true),
                b'g' if is_alone => self.begin_part(&words.after(1).rest(), false),
                b'u' if words.word() == b"usemtl" => self.use_material(words.rest()),
                b'm' if words.word() == b"mtllib" => self.read_library(&words.rest())?,
                _ => {}
            }
            words.next_line();
        }
        Ok(())
    }

    fn add_point(&mut self, words: &mut Words<'_>) -> Done {
        let at = self.points.len();
        push(&mut self.points, self.builder.point(words.three())?)?;
        if words.is_at_line_end() {
            return Ok(());
        }
        let color = words.three();
        if color[2].is_nan() {
            return Ok(());
        }
        let brightest = color.into_iter().fold(f64::NEG_INFINITY, js::larger);
        if self.full_color < 2.0 && brightest >= 2.0 {
            self.full_color = 255.0;
            // None of the points before had more than 1 of anything, so they are as good as black.
            for color in self.colors.iter_mut().flatten().filter(|color| **color != 0) {
                *color = BLACK;
            }
        }
        let [red, green, blue] = color.map(|part| part / self.full_color);
        let colors = self.colors.get_or_insert_default();
        resize(colors, at + 1, 0)?;
        colors[at] = color_of(red, green, blue, 1.0);
        Ok(())
    }

    fn add_uv(&mut self, words: &mut Words<'_>) -> Done {
        // The second number can be left out.
        let uv = [words.number(), words.number()].map(|along| if along.is_nan() { 0.0 } else { nearest_f32(along) });
        extend(&mut self.uvs, &uv)
    }

    /// Reads a polygon: corners such as 5, 5/2, 5/2/7 or 5//7. One can also end with a slash.
    fn add_polygon(&mut self, words: &mut Words<'_>) -> Done {
        let known = [self.points.len(), self.uvs.len() / 2, self.normals.len()];
        self.corners.clear();
        while !matches!(words.next(), LINE_END | b'#') {
            let mut numbers = [NOWHERE; 3];
            numbers[0] = index_of(words.number(), known[0]);
            for (number, known) in numbers.iter_mut().zip(known).skip(1) {
                if words.ahead(0) != b'/' {
                    break;
                }
                words.after(1);
                if words.ahead(0) > b' ' && words.ahead(0) != b'/' {
                    *number = index_of(words.number(), known);
                }
            }
            let [point, uv, normal] = numbers;
            push(&mut self.corners, Corner { point, uv, normal })?;
        }
        self.ring.clear();
        let known = self.builder.points.count();
        for corner in &self.corners {
            let point = self.points.get(corner.point as usize).copied().unwrap_or(NOWHERE);
            push(&mut self.ring, point)?;
        }
        if self.ring.len() < 3 || self.ring.iter().any(|point| *point as usize >= known) {
            self.builder.broken += 1;
            return Ok(());
        }
        let mut cutter = std::mem::take(&mut self.cutter);
        for three in threes(cutter.cut(&self.ring, &self.builder.points.places)?) {
            self.add_triangle(three)?;
        }
        self.cutter = cutter;
        Ok(())
    }

    /// Adds the triangle between three corners of the polygon.
    fn add_triangle(&mut self, three: [usize; 3]) -> Done {
        let corners = three.map(|at| self.corners[at]);
        self.builder.add(three.map(|at| self.ring[at]))?;
        if corners.iter().any(|corner| corner.normal != NOWHERE) {
            let normal = |corner: Corner| self.normals.get(corner.normal as usize).copied().unwrap_or(0);
            self.builder.normal(corners.map(normal))?;
        }
        let on_picture = self
            .material
            .as_ref()
            .filter(|material| material.look.picture.is_some() && corners.iter().all(|corner| corner.uv != NOWHERE));
        // The points of a scan have the colors of its picture too, and both together would be too dark.
        if let Some(material) = on_picture {
            for (corner, from) in corners.into_iter().enumerate() {
                let along = |axis: usize| {
                    let own = self.uvs[from.uv as usize * 2 + axis];
                    f64::from(own) * material.scale[axis] + material.moved[axis]
                };
                // In an OBJ a picture begins at its lower edge.
                self.builder.uv(corner, [along(0), 1.0 - along(1)])?;
            }
        } else if let Some(colors) = &self.colors {
            // How solid it is there, only the material says.
            let solid = self.material.as_ref().map_or(1.0, |material| material.look.solid);
            let color = |corner: Corner| colors.get(corner.point as usize).copied().unwrap_or(0);
            self.builder
                .color(corners.map(|corner| made_solid(color(corner), solid)))?;
        }
        Ok(())
    }

    /// Groups are parts too, as long as there are no objects.
    fn begin_part(&mut self, name: &str, is_object: bool) {
        if self.has_objects && !is_object {
            return;
        }
        self.builder.begin_part(name);
        if is_object {
            // Two objects stay two where they touch.
            self.builder.points.begin_part();
            self.has_objects = true;
        }
    }

    fn use_material(&mut self, name: String) {
        let material = self.materials.entry(name).or_insert_with_key(|name| {
            ObjMaterial::of(Material {
                name: name.clone(),
                ..Material::of(Shade::Plain)
            })
        });
        self.builder.use_material(&material.look);
        self.material = Some(material.clone());
    }

    /// Reads the materials that are named here. A name can have blanks in it, and there can be several names.
    fn read_library(&mut self, name: &str) -> Done {
        if !self.libraries.insert(name.to_owned()) {
            return Ok(());
        }
        let mut files = Vec::new();
        if let Some(whole) = self.source.beside(name)? {
            files.push(whole);
        } else {
            for name in name.split(letters::is_space) {
                files.extend(self.source.beside(name)?);
            }
        }
        for file in &files {
            for material in mtl::read(file, &self.source, &mut self.missing)? {
                self.materials.insert(material.look.name.clone(), material);
            }
        }
        if files.is_empty() {
            self.missing_library.get_or_insert_with(|| name.to_owned());
        }
        Ok(())
    }

    fn finish(self, head: &str) -> Done<Model> {
        let has_more = self.materials.values().any(|material| material.has_more);
        let about = About {
            made_with: program_in(lines_in(head).filter_map(comment_in)),
            unit: unit_in(head),
            up: up_in(head),
            unread: if has_more { vec![more_pictures()] } else { Vec::new() },
            ..About::default()
        };
        if !self.points.is_empty() && self.builder.count == 0 {
            let mut cloud = Cloud::new(self.points.len());
            for (at, point) in self.points.iter().enumerate() {
                let color = self.colors.as_ref().and_then(|colors| colors.get(at));
                cloud.add(self.builder.place_of(*point), color.copied().unwrap_or(0), 0)?;
            }
            return cloud.finish(about);
        }
        let library = self
            .missing_library
            .map(|name| say!("Its colors aren't there, as “{name}” is missing", name = name));
        let notes = library.into_iter().chain(self.missing.notes()).collect();
        self.builder.finish(About { notes, ..about })
    }
}

/// The lines of a text, whichever way they end.
fn lines_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}'])
}

/// What a line says behind the signs of a comment, if it is one.
fn comment_in(line: &str) -> Option<&str> {
    line.starts_with('#').then(|| line.trim_start_matches('#'))
}

/// Which way is up, if a comment says so. Only this plugin writes one, where it isn't z.
fn up_in(head: &str) -> Option<Up> {
    lines_in(head)
        .filter_map(|line| line.strip_prefix("# Up axis: Y"))
        .any(|rest| !rest.chars().next().is_some_and(letters::is_word))
        .then_some(Up::Y)
}

/// How many millimeters the unit has that a comment names. Only `SketchUp` and Maya write one, and this plugin.
fn unit_in(head: &str) -> Option<f64> {
    let named = lines_in(head).find_map(|line| {
        let comment = line.strip_prefix('#')?;
        let comment = comment.strip_prefix(' ').unwrap_or(comment);
        let named = ["File units = ", "This file uses "]
            .iter()
            .find_map(|begin| comment.strip_prefix(begin))?;
        named
            .split(|letter| !letters::is_word(letter))
            .next()
            .filter(|unit| !unit.is_empty())
    });
    let (_, size) = UNITS.iter().find(|(unit, _)| Some(*unit) == named)?;
    Some(*size)
}

/// Where a number of a face leads. It counts from 1 on, or backwards from the last one.
fn index_of(number: f64, count: usize) -> u32 {
    let count = f64::from(small(count));
    let index = if number > 0.0 && number <= count {
        number - 1.0
    } else if number < 0.0 && number >= -count {
        count + number
    } else {
        return NOWHERE;
    };
    // There is nothing between two numbers.
    if index.fract().abs() > 0.0 {
        NOWHERE
    } else {
        glint_num::saturating_u32(index)
    }
}
