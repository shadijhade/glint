//! The colors, materials and pictures of a 3MF. They stand in groups, and triangles name a group and numbers in it.

use super::xml::Tags;
use crate::memory::push;
use crate::model::colors::color_of;
use crate::model::{Beyond, Material, Shade, Vector};
use crate::ordered::Ordered;
use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::Done;
use glint_plugin::{js, letters};
use std::sync::Arc;

/// What something in a 3MF is known by. It is a number, which a broken file can leave out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id(u64);

impl Id {
    /// The one that has this number.
    #[must_use]
    pub fn of(number: f64) -> Self {
        Self(if number.is_nan() {
            u64::MAX
        } else {
            (number + 0.0).to_bits()
        })
    }

    /// The number that it has.
    #[must_use]
    pub const fn number(self) -> f64 {
        f64::from_bits(self.0)
    }
}

/// A group of looks. A triangle has a material of it, colors, or a place on its picture.
#[derive(Debug, Default)]
pub struct Group {
    /// With a picture there is only one, which has that.
    pub materials: Vec<Arc<Material>>,
    /// Packed colors.
    pub colors: Vec<u32>,
    /// Places on the picture: across and up.
    pub uvs: Vec<[f64; 2]>,
    /// Its picture.
    pub picture: Option<Id>,
    /// For a group of looks that lie on each other, the group of the uppermost, and which one of it each has.
    pub upper: Option<(Id, Vec<u32>)>,
}

/// A picture in the package.
#[derive(Debug, Clone)]
pub struct PackedPicture {
    /// Where it is there.
    pub path: String,
    /// How it goes on beyond its edges, across and up.
    pub beyond: [Beyond; 2],
}

/// So many numbers in a list take as much memory as an object.
const NUMBERS: f64 = 30.0;

/// All looks of a part of the package.
#[derive(Debug, Default)]
pub struct Looks {
    /// The groups.
    pub groups: Ordered<Id, Group>,
    /// The pictures.
    pub pictures: Ordered<Id, PackedPicture>,
    /// The group that is read.
    group: Option<Id>,
    /// How many objects there are but for what is in the group.
    others: f64,
    /// What is mixed in a group of mixtures: the colors of these materials.
    mixed: Vec<Vector>,
}

impl Looks {
    /// How many objects all of this is, as far as memory goes. A file of a few kilobytes can have millions.
    #[must_use]
    pub fn count(&self) -> f64 {
        let Some(group) = self.group.and_then(|id| self.groups.get(&id)) else {
            return self.others;
        };
        let upper = group.upper.as_ref().map_or(0, |(_, numbers)| numbers.len());
        let numbers = group.colors.len() + group.uvs.len() * 2 + upper;
        self.others + nearest_f64(group.materials.len()) + nearest_f64(numbers) / NUMBERS
    }

    /// Looks at a tag of the resources, which can be about something else.
    pub fn take(&mut self, tags: &Tags<'_>) -> Done {
        if tags.is("texture2d") {
            let beyond = |name| beyond_by(tags.text(name).as_deref());
            let picture = PackedPicture {
                path: tags.text("path").unwrap_or_default(),
                beyond: [beyond("tilestyleu"), beyond("tilestylev")],
            };
            self.pictures.insert(Id::of(tags.number("id")), picture);
            self.others += 1.0;
            return Ok(());
        }
        let is_entry = ["base", "color", "tex2coord", "composite", "multi"]
            .iter()
            .any(|name| tags.is(name));
        if !is_entry {
            self.begin_group(tags);
            return Ok(());
        }
        // What stands before the first group belongs to none.
        let Some(group) = self.group.and_then(|id| self.groups.get_mut(&id)) else {
            return Ok(());
        };
        if tags.is("base") {
            push(&mut group.materials, Arc::new(material_in(tags)))
        } else if tags.is("color") {
            let (color, solid) = color_from(&tags.text("color").unwrap_or_default());
            push(&mut group.colors, packed(color, solid))
        } else if tags.is("tex2coord") {
            push(&mut group.uvs, [tags.number("u"), tags.number("v")])
        } else if tags.is("composite") {
            push(&mut group.colors, packed(mixture_of(tags, &self.mixed), 1.0))
        } else if let Some((_, numbers)) = &mut group.upper {
            let number = numbers_in(tags, "pindices").last().copied();
            push(numbers, number.map_or(0, whole))
        } else {
            Ok(())
        }
    }

    fn begin_group(&mut self, tags: &Tags<'_>) {
        let number = tags.number("id");
        if number.is_nan() {
            return;
        }
        let upper = if tags.is("multiproperties") {
            numbers_in(tags, "pids").last().copied()
        } else {
            None
        };
        self.others = self.count() + 1.0;
        let picture = tags.is("texture2dgroup").then(|| Id::of(tags.number("texid")));
        let id = Id::of(number);
        self.groups.insert(
            id,
            Group {
                picture,
                upper: upper.map(|group| (Id::of(group), Vec::new())),
                ..Group::default()
            },
        );
        self.group = Some(id);
        if tags.is("compositematerials") {
            let group = self.groups.get(&Id::of(tags.number("matid")));
            let materials = group.map_or(&[][..], |group| &group.materials);
            let numbers = numbers_in(tags, "matindices");
            let color = |number: &f64| {
                let material = materials.get(whole(*number) as usize);
                material.map_or(Shade::Plain, |material| material.color).parts()
            };
            self.mixed = numbers.iter().map(color).collect();
        }
    }
}

fn beyond_by(style: Option<&str>) -> Beyond {
    match style {
        Some("mirror") => Beyond::Mirrored,
        Some("clamp" | "none") => Beyond::Edge,
        _ => Beyond::Again,
    }
}

/// A `number` that leads to something in a list. One that is none leads nowhere.
#[must_use]
pub fn whole(number: f64) -> u32 {
    if number >= 0.0 && number.fract() <= 0.0 {
        saturating_u32(number)
    } else {
        u32::MAX
    }
}

/// The numbers in an attribute, which has blanks between them.
pub(super) fn numbers_in(tags: &Tags<'_>, name: &str) -> Vec<f64> {
    let text = tags.text(name).unwrap_or_default();
    let words = text.split(letters::is_space).filter(|word| !word.is_empty());
    words.map(js::number).collect()
}

fn packed([red, green, blue]: Vector, solid: f64) -> u32 {
    color_of(red, green, blue, solid)
}

fn material_in(tags: &Tags<'_>) -> Material {
    let (color, solid) = color_from(&tags.text("displaycolor").unwrap_or_default());
    Material {
        name: tags.text("name").unwrap_or_default(),
        solid,
        ..Material::of(Shade::Of(color))
    }
}

/// The parts of a color such as #FF8000 or #FF800080, from 0 to 1, and how solid it is.
#[must_use]
pub fn color_from(text: &str) -> (Vector, f64) {
    let digits = letters::trimmed(text).strip_prefix('#').unwrap_or_default();
    let digits: Option<Vec<u32>> = digits.chars().map(|digit| digit.to_digit(16)).collect();
    let digits = digits.filter(|digits| matches!(digits.len(), 6 | 8));
    let Some(digits) = digits else {
        return (Shade::Plain.parts(), 1.0);
    };
    let part = |number: usize| match digits.get(number * 2..number * 2 + 2) {
        Some([high, low]) => f64::from(high * 16 + low) / 255.0,
        _ => 1.0,
    };
    ([part(0), part(1), part(2)], part(3))
}

/// How a mixture looks: the mean of its materials, each by its share.
fn mixture_of(tags: &Tags<'_>, colors: &[Vector]) -> Vector {
    let shares = numbers_in(tags, "values");
    let all = shares.iter().fold(0.0, |sum, share| sum + share);
    let all = if all == 0.0 || all.is_nan() { 1.0 } else { all };
    [0, 1, 2].map(|part| {
        let sum = colors.iter().enumerate().fold(0.0, |sum, (number, color)| {
            sum + color[part] * shares.get(number).copied().unwrap_or(0.0)
        });
        sum / all
    })
}
