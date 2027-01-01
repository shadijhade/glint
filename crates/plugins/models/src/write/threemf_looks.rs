//! How the triangles of a 3MF look: each names a group, and what its corners have of that. It is a material, a color or a place
//! on a picture.

use super::colors::{colors_of_corners, is_plain};
use super::pictures::Pictures;
use super::text::{Lines, Numbers, in_xml, write_number};
use crate::memory::{filled, push};
use crate::model::colors::{color_of_material, is_colored};
use crate::model::joined::{Columns, join_rows};
use crate::model::{Beyond, Model, small, three};
use glint_plugin::fault::Done;
use std::fmt::Write as _;

/// The numbers of the groups. Each picture has two from the last one on: its own, and that of the places on it.
const MATERIALS: usize = 1;
const COLORS: usize = 2;
const PICTURES: usize = 3;

/// The looks of a model. A plain one has none.
pub struct Looks<'a> {
    model: &'a Model,
    pictures: &'a Pictures,
    /// Which picture each material has.
    picture_of: Vec<Option<usize>>,
    /// The colors, and which of them each corner has.
    colors: Option<(Vec<u32>, Vec<u32>)>,
    places: Option<Places>,
}

/// The places on pictures: for each picture the corners that have them, and for each corner the number of its own.
struct Places {
    on: Vec<Vec<u32>>,
    numbers: Vec<u32>,
}

/// Where a picture is in the package.
#[must_use]
pub fn path_of(number: usize, kind: &str) -> String {
    format!("3D/Textures/{}.{kind}", number + 1)
}

impl<'a> Looks<'a> {
    /// Those of a `model` with these `pictures`.
    pub fn of(model: &'a Model, pictures: &'a Pictures) -> Done<Option<Self>> {
        if is_plain(model) {
            return Ok(None);
        }
        let picture_of: Vec<Option<usize>> = model
            .materials
            .iter()
            .map(|material| pictures.place_of(material))
            .collect();
        let own = if model.corners.colors.is_some() {
            colors_of_corners(model)?
        } else {
            None
        };
        let colors = own.map(|own| {
            let joined = join_rows(&[Columns::Of(&own)], model.triangles.len())?;
            let colors = joined.firsts.iter().map(|corner| own[*corner as usize]).collect();
            Done::Ok((colors, joined.numbers))
        });
        let mut looks = Self {
            model,
            pictures,
            picture_of,
            colors: colors.transpose()?,
            places: None,
        };
        if let Some(uvs) = &model.corners.uvs {
            looks.places = Some(looks.places_on(uvs)?);
        }
        Ok(Some(looks))
    }

    /// The first number that nothing has.
    #[must_use]
    pub fn next(&self) -> usize {
        PICTURES + self.pictures.0.len() * 2
    }

    fn material_of(&self, triangle: usize) -> usize {
        self.model.material_of.as_ref().map_or(0, |of| of[triangle] as usize)
    }

    fn places_on(&self, uvs: &[f32]) -> Done<Places> {
        let mut pictures = filled(uvs.len() / 2, 0_u32)?;
        for (corner, picture) in pictures.iter_mut().enumerate() {
            *picture = self.picture_of[self.material_of(corner / 3)].map_or(0, |number| small(number + 1));
        }
        let joined = join_rows(&[Columns::Of(&pictures), Columns::Pairs(uvs)], pictures.len())?;
        // Each group counts its own places. The first one is for the corners that have no picture, and isn't written.
        let mut on = vec![Vec::new(); self.pictures.0.len() + 1];
        let mut own = Vec::new();
        for corner in &joined.firsts {
            let places = &mut on[pictures[*corner as usize] as usize];
            push(&mut own, small(places.len()))?;
            push(places, *corner)?;
        }
        let mut numbers = joined.numbers;
        for number in &mut numbers {
            *number = own[*number as usize];
        }
        Ok(Places {
            on: on.split_off(1),
            numbers,
        })
    }

    /// What stands in an object about all triangles in it that say nothing else: they look as the one named `first`.
    pub fn write_object(&self, line: &mut String, first: usize) {
        let material = self.material_of(first);
        // A text takes all of it.
        let _ = write!(line, " pid=\"{MATERIALS}\" pindex=\"{material}\"");
    }

    /// What a triangle says of itself, in an object whose first one is `first`.
    pub fn write_triangle(&self, line: &mut String, number: usize, first: usize) {
        let material = self.material_of(number);
        let own = match (&self.places, self.picture_of[material], &self.colors) {
            (Some(places), Some(picture), _) => Some((PICTURES + 1 + picture * 2, &places.numbers)),
            (_, _, Some((_, numbers))) => {
                let colors = self.model.corners.colors.as_ref();
                let has_color = colors.is_some_and(|colors| is_colored(colors, number * 3));
                has_color.then_some((COLORS, numbers))
            }
            _ => None,
        };
        let own = own.map(|(group, numbers)| (group, three(numbers, number * 3)));
        if let Some((group, corners)) = own {
            let _ = write!(line, " pid=\"{group}\"");
            for (name, corner) in [" p1=\"", " p2=\"", " p3=\""].into_iter().zip(corners) {
                line.push_str(name);
                write_number(line, corner);
                line.push('"');
            }
        } else if material != self.material_of(first) {
            let _ = write!(line, " pid=\"{MATERIALS}\" p1=\"{material}\"");
        }
    }

    /// The groups, as lines of XML.
    pub fn write_groups(&self, lines: &mut Lines<'_>) -> Done {
        lines.say(&format!("<basematerials id=\"{MATERIALS}\">\n"))?;
        for (number, material) in self.model.materials.iter().enumerate() {
            let name = Some(in_xml(&material.name)).filter(|name| !name.is_empty());
            let name = name.unwrap_or_else(|| (number + 1).to_string());
            let color = hex_of(color_of_material(material));
            lines.say(&format!("<base name=\"{name}\" displaycolor=\"{color}\"/>\n"))?;
        }
        lines.say("</basematerials>\n")?;
        if let Some((colors, _)) = &self.colors {
            lines.say(&format!("<m:colorgroup id=\"{COLORS}\">\n"))?;
            for color in colors {
                lines.say(&format!("<m:color color=\"{}\"/>\n", hex_of(*color)))?;
            }
            lines.say("</m:colorgroup>\n")?;
        }
        let (Some(places), Some(uvs)) = (&self.places, &self.model.corners.uvs) else {
            return Ok(());
        };
        let numbers = Numbers::up_to(1.0);
        for (number, (picture, corners)) in self.pictures.0.iter().zip(&places.on).enumerate() {
            let id = PICTURES + number * 2;
            let [across, up] = picture.texture.beyond.map(style_of);
            let (path, kind) = (path_of(number, picture.kind()), picture.media_type());
            let styles = format!("tilestyleu=\"{across}\" tilestylev=\"{up}\"");
            lines.say(&format!(
                "<m:texture2d id=\"{id}\" path=\"/{path}\" contenttype=\"{kind}\" {styles}/>\n"
            ))?;
            lines.say(&format!("<m:texture2dgroup id=\"{}\" texid=\"{id}\">\n", id + 1))?;
            for corner in corners {
                let at = *corner as usize * 2;
                lines.add(|line| {
                    line.push_str("<m:tex2coord u=\"");
                    numbers.write(line, f64::from(uvs[at]));
                    line.push_str("\" v=\"");
                    // Here a picture begins at its lower edge.
                    numbers.write(line, 1.0 - f64::from(uvs[at + 1]));
                    line.push_str("\"/>\n");
                })?;
            }
            lines.say("</m:texture2dgroup>\n")?;
        }
        Ok(())
    }
}

fn style_of(beyond: Beyond) -> &'static str {
    match beyond {
        Beyond::Again => "wrap",
        Beyond::Mirrored => "mirror",
        Beyond::Edge => "clamp",
    }
}

fn hex_of(color: u32) -> String {
    let [red, green, blue, solid] = color.to_le_bytes();
    format!("#{red:02X}{green:02X}{blue:02X}{solid:02X}")
}
