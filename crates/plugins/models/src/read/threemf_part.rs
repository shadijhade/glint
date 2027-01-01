//! Reads one .model of a 3MF: its objects, how they look, and where they stand.

use super::threemf_looks::{Id, Looks, numbers_in};
use super::threemf_slicers::painted_with;
use super::xml::{Tags, Xml};
use super::zip::{Entry, Zip};
use crate::memory::{MOST_OBJECTS, extend, push, resize, too_large};
use crate::model::matrix::{AS_IT_IS, Matrix};
use crate::model::points::NOWHERE;
use crate::ordered::Ordered;
use crate::pause::Pause;
use glint_num::{nearest_f32, nearest_f64, saturating_u32};
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::collections::HashMap;
use std::ops::Range;

/// What is in a .model.
#[derive(Debug)]
pub struct ModelPart {
    /// How many millimeters its unit has.
    pub unit: f64,
    /// The points of all objects, one object after another.
    pub points: Vec<f32>,
    /// The triangles in the same way. Each object counts its own points.
    pub triangles: Vec<u32>,
    /// For each triangle a group of looks, and which one of it each of its corners has. The last ones can be missing.
    pub looks_of: Vec<[u32; 4]>,
    /// For each triangle the filament that a slicer has painted it with, or 0. The last ones can be missing.
    pub filaments: Vec<u32>,
    /// The objects.
    pub objects: Ordered<Id, ModelObject>,
    /// What stands on the plate.
    pub plate: Vec<Use>,
    /// How triangles can look.
    pub looks: Looks,
    /// What it says of itself, such as its Title.
    pub about: HashMap<String, String>,
}

/// An object has either triangles or other objects in it.
#[derive(Debug, Clone, Default)]
pub struct ModelObject {
    /// What it is called.
    pub name: String,
    /// Which of all points are its own.
    pub points: Range<usize>,
    /// Which of all triangles are.
    pub triangles: Range<usize>,
    /// The objects in it.
    pub parts: Vec<Use>,
}

/// An object that is used, and where it stands. It can be in another .model, at `path`.
#[derive(Debug, Clone)]
pub struct Use {
    /// The number of the object.
    pub id: f64,
    /// Where the .model is that has it, if that is another one.
    pub path: Option<String>,
    /// Where it stands.
    pub matrix: Matrix,
}

const UNITS: [(&str, f64); 6] = [
    ("micron", 0.001),
    ("millimeter", 1.0),
    ("centimeter", 10.0),
    ("inch", 25.4),
    ("foot", 304.8),
    ("meter", 1000.0),
];

/// Reads the .model that an `entry` of the package is.
pub fn read(zip: &Zip<'_>, entry: &Entry, pause: Pause<'_>) -> Done<ModelPart> {
    let mut reader = Reader {
        made: ModelPart {
            unit: 1.0,
            points: Vec::new(),
            triangles: Vec::new(),
            looks_of: Vec::new(),
            filaments: Vec::new(),
            objects: Ordered::default(),
            plate: Vec::new(),
            looks: Looks::default(),
            about: HashMap::new(),
        },
        count: 0,
        object: NewObject::default(),
        topic: String::new(),
    };
    let mut xml = Xml::default();
    zip.each_part(entry, Some(pause), |part| xml.go_on(part, |tags| reader.take(tags)))?;
    Ok(reader.made)
}

/// An object while it is read, with the group of looks and the look that its triangles have unless they say another.
#[derive(Default)]
struct NewObject {
    id: f64,
    name: String,
    /// Its first point and its first triangle.
    points: usize,
    triangles: usize,
    parts: Vec<Use>,
    group: f64,
    look: f64,
}

struct Reader {
    made: ModelPart,
    /// How many objects there are so far, counted again where one is used.
    count: usize,
    object: NewObject,
    /// What the text says that comes now.
    topic: String,
}

impl Reader {
    fn take(&mut self, tags: &Tags<'_>) -> Done {
        if tags.is("triangle") {
            self.add_triangle(tags)
        } else if tags.is("vertex") {
            let place = ["x", "y", "z"].map(|axis| nearest_f32(tags.number(axis)));
            extend(&mut self.made.points, &place)
        } else if tags.is_end {
            self.leave(tags);
            Ok(())
        } else {
            self.enter(tags)
        }
    }

    fn add_triangle(&mut self, tags: &Tags<'_>) -> Done {
        let made = &mut self.made;
        let number = made.triangles.len() / 3;
        let (group, look) = (self.object.group, self.object.look);
        extend(
            &mut made.triangles,
            &["v1", "v2", "v3"].map(|name| {
                // Among whole numbers, what is no number would be the first point.
                let point = tags.number(name);
                if point >= 0.0 && point < f64::from(NOWHERE) {
                    saturating_u32(point)
                } else {
                    NOWHERE
                }
            }),
        )?;
        let own = tags.number("p1");
        if group != 0.0 || !own.is_nan() {
            let first = or_else(own, look);
            let looks = [
                or_else(tags.number("pid"), group),
                first,
                or_else(tags.number("p2"), first),
                or_else(tags.number("p3"), first),
            ];
            resize(&mut made.looks_of, number, [0; 4])?;
            push(&mut made.looks_of, looks.map(js::to_uint32))?;
        }
        if let Some(painted) = tags.text("paint_color").or_else(|| tags.text("mmu_segmentation")) {
            resize(&mut made.filaments, number, 0)?;
            push(&mut made.filaments, painted_with(&painted))?;
        }
        Ok(())
    }

    fn enter(&mut self, tags: &Tags<'_>) -> Done {
        if tags.is("object") || tags.is("component") || tags.is("item") {
            self.count += 1;
        }
        let made = &mut self.made;
        let objects = nearest_f64(self.count + made.about.len()) + made.looks.count();
        if objects > nearest_f64(MOST_OBJECTS) {
            return Err(too_large());
        }
        if tags.is("model") {
            let unit = tags.text("unit");
            let known = UNITS.iter().find(|(name, _)| unit.as_deref() == Some(name));
            made.unit = known.map_or(1.0, |(_, size)| *size);
        } else if tags.is("item") {
            made.plate.push(used_in(tags));
        } else if tags.is("component") {
            self.object.parts.push(used_in(tags));
        } else if tags.is("metadata") {
            self.topic = tags.text("name").unwrap_or_default();
        } else if tags.is("object") {
            self.object = NewObject {
                id: tags.number("id"),
                name: tags.text("name").unwrap_or_default(),
                points: made.points.len() / 3,
                triangles: made.triangles.len() / 3,
                parts: Vec::new(),
                group: or_else(tags.number("pid"), 0.0),
                look: or_else(tags.number("pindex"), 0.0),
            };
        } else {
            made.looks.take(tags)?;
        }
        Ok(())
    }

    fn leave(&mut self, tags: &Tags<'_>) {
        let made = &mut self.made;
        if tags.is("metadata") {
            made.about.insert(self.topic.clone(), tags.text_before());
        }
        if tags.is("object") {
            let object = &mut self.object;
            made.objects.insert(
                Id::of(object.id),
                ModelObject {
                    name: object.name.clone(),
                    points: object.points..made.points.len() / 3,
                    triangles: object.triangles..made.triangles.len() / 3,
                    parts: std::mem::take(&mut object.parts),
                },
            );
        }
    }
}

fn or_else(number: f64, other: f64) -> f64 {
    if number.is_nan() { other } else { number }
}

fn used_in(tags: &Tags<'_>) -> Use {
    let numbers = numbers_in(tags, "transform");
    let matrix = numbers
        .first_chunk()
        .copied()
        .filter(|matrix: &Matrix| numbers.len() == matrix.len() && matrix.iter().all(|number| number.is_finite()));
    Use {
        id: tags.number("objectid"),
        path: tags.text("path").filter(|path| !path.is_empty()),
        matrix: matrix.unwrap_or(AS_IT_IS),
    }
}
