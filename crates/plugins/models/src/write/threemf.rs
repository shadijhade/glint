//! Writes 3MF: a ZIP with a model as XML in it, and the pictures on that.

use super::Sink;
use super::pictures::Pictures;
use super::text::{Lines, Numbers, in_xml, most_of, write_number};
use super::threemf_looks::{Looks, path_of};
use super::zip::Zip;
use crate::memory::{filled, push};
use crate::model::leaders::{join, leader_of, leaders_of};
use crate::model::measure::Bounds;
use crate::model::{Model, place_of, small, three};
use crate::pause::Pause;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const MATERIALS: &str = "http://schemas.microsoft.com/3dmanufacturing/material/2015/02";
const KINDS: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01";
const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006";

const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";

/// What the files in the package are, by what their names end in.
fn types() -> String {
    format!(
        "{HEAD}<Types xmlns=\"{PACKAGE}/content-types\">
<Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>
<Default Extension=\"model\" ContentType=\"application/vnd.ms-package.3dmanufacturing-3dmodel+xml\"/>
<Default Extension=\"png\" ContentType=\"image/png\"/>
<Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>
</Types>
"
    )
}

/// Says which files of the package something needs.
fn relations_to(kind: &str, paths: &[String]) -> String {
    let paths = paths.iter().enumerate();
    let lines = paths.map(|(number, path)| {
        format!("<Relationship Target=\"/{path}\" Id=\"rel{number}\" Type=\"{KINDS}/{kind}\"/>\n")
    });
    let lines: String = lines.collect();
    format!("{HEAD}<Relationships xmlns=\"{PACKAGE}/relationships\">\n{lines}</Relationships>\n")
}

/// Writes a `model` whose unit is the millimeter, and whose z goes up.
pub fn write(model: &Model, pictures: &Pictures, sink: &mut dyn Sink, pause: Pause<'_>) -> Done {
    let objects = objects_in(model)?;
    let looks = Looks::of(model, pictures)?;
    let mut zip = Zip::of(sink);
    zip.add("[Content_Types].xml", |file| file.add(types().as_bytes()))?;
    let main = ["3D/3dmodel.model".to_owned()];
    zip.add("_rels/.rels", |file| {
        file.add(relations_to("3dmodel", &main).as_bytes())
    })?;
    zip.add(&main[0], |file| {
        let mut lines = Lines::of(file, (model.points.len() + model.triangles.len()) / 3, pause);
        let mut writing = Writing {
            model,
            looks: looks.as_ref(),
            numbers: filled(model.points.len() / 3, 0)?,
            texts: Numbers::up_to(most_of(&model.points)),
        };
        writing.write(&objects, &mut lines)?;
        lines.finish()
    })?;
    if !pictures.0.is_empty() {
        let paths: Vec<String> = pictures
            .0
            .iter()
            .enumerate()
            .map(|(number, picture)| path_of(number, picture.kind()))
            .collect();
        zip.add("3D/_rels/3dmodel.model.rels", |file| {
            file.add(relations_to("3dtexture", &paths).as_bytes())
        })?;
        for (path, picture) in paths.iter().zip(&pictures.0) {
            zip.add(path, |file| file.add(&picture.bytes))?;
        }
    }
    zip.finish()
}

/// What becomes an object: a name, and the numbers of its triangles.
struct NewObject<'a> {
    name: &'a str,
    whole: Vec<u32>,
}

/// An object has to be closed by itself. So parts of one surface, which share points, become one.
fn objects_in(model: &Model) -> Done<Vec<NewObject<'_>>> {
    let triangles = &model.triangles;
    // For each point the number of the object that has it, and 1.
    let mut owners = filled(model.points.len() / 3, 0_u32)?;
    let mut leaders = leaders_of(model.parts.len())?;
    for (number, part) in model.parts.iter().enumerate() {
        let own = small(number + 1);
        for point in &triangles[part.from * 3..part.to * 3] {
            let owner = &mut owners[*point as usize];
            if *owner == 0 {
                *owner = own;
            } else if *owner != own {
                join(&mut leaders, *owner - 1, own - 1);
            }
        }
    }
    let objects = model.parts.iter().map(|part| NewObject {
        name: &part.name,
        whole: Vec::new(),
    });
    let mut objects: Vec<NewObject<'_>> = objects.collect();
    for (number, part) in model.parts.iter().enumerate() {
        let whole = &mut objects[leader_of(&mut leaders, small(number)) as usize].whole;
        for triangle in part.from..part.to {
            let [a, b, c] = three(triangles, triangle * 3);
            // The format has no room for a triangle that has a point twice.
            if a != b && b != c && a != c {
                push(whole, small(triangle))?;
            }
        }
    }
    objects.retain(|object| !object.whole.is_empty());
    if objects.is_empty() {
        return Err(Fault::said(say!(
            "None of its triangles has an area, and 3MF has no room for those"
        )));
    }
    Ok(objects)
}

/// What all objects need while they are written.
struct Writing<'a> {
    model: &'a Model,
    looks: Option<&'a Looks<'a>>,
    /// The number that each point has in the object that is written, and 1. 0 is none.
    numbers: Vec<u32>,
    texts: Numbers,
}

impl Writing<'_> {
    fn write(&mut self, objects: &[NewObject<'_>], lines: &mut Lines<'_>) -> Done {
        let about = &self.model.about;
        let spaces = format!("xmlns=\"{CORE}\" xmlns:m=\"{MATERIALS}\"");
        lines.say(&format!(
            "{HEAD}<model unit=\"millimeter\" xml:lang=\"en-US\" {spaces}>\n"
        ))?;
        lines.say("<metadata name=\"Application\">Models for Glint</metadata>\n")?;
        for (name, text) in [("Title", &about.title), ("Designer", &about.author)] {
            if let Some(text) = text.as_ref().filter(|text| !text.is_empty()) {
                lines.say(&format!("<metadata name=\"{name}\">{}</metadata>\n", in_xml(text)))?;
            }
        }
        lines.say("<resources>\n")?;
        if let Some(looks) = self.looks {
            looks.write_groups(lines)?;
        }
        let first = self.looks.map_or(1, Looks::next);
        for (number, object) in objects.iter().enumerate() {
            self.write_object(object, first + number, lines)?;
        }
        let mut last = first + objects.len() - 1;
        if objects.len() > 1 {
            // Together they are one thing, so that nothing moves them against each other.
            let name = name_in(about.title.as_deref().unwrap_or_default());
            lines.say(&format!(
                "<object id=\"{}\" type=\"model\"{name}><components>\n",
                last + 1
            ))?;
            for id in first..=last {
                lines.say(&format!("<component objectid=\"{id}\"/>\n"))?;
            }
            lines.say("</components></object>\n")?;
            last += 1;
        }
        lines.say("</resources>\n")?;
        // It is moved to stand on the plate, at its left front corner.
        let places = Bounds::of(self.model).low.map(|along| {
            let mut text = String::new();
            self.texts.write(&mut text, -along);
            text
        });
        let transform = format!("1 0 0 0 1 0 0 0 1 {}", places.join(" "));
        lines.say(&format!(
            "<build><item objectid=\"{last}\" transform=\"{transform}\"/></build>\n"
        ))?;
        lines.say("</model>\n")
    }

    fn write_object(&mut self, object: &NewObject<'_>, id: usize, lines: &mut Lines<'_>) -> Done {
        let triangles = &self.model.triangles;
        let first = object.whole.first().map_or(0, |first| *first as usize);
        let mut used: Vec<u32> = Vec::new();
        for number in &object.whole {
            for point in three(triangles, *number as usize * 3) {
                let own = &mut self.numbers[point as usize];
                if *own == 0 {
                    push(&mut used, point)?;
                    *own = small(used.len());
                }
            }
        }
        let head = format!("<object id=\"{id}\" type=\"model\"{}", name_in(object.name));
        lines.add(|line| {
            line.push_str(&head);
            if let Some(looks) = self.looks {
                looks.write_object(line, first);
            }
            line.push_str("><mesh>\n<vertices>\n");
        })?;
        for point in &used {
            let place = place_of(&self.model.points, *point);
            lines.add(|line| {
                for (name, along) in ["<vertex x=\"", "\" y=\"", "\" z=\""].into_iter().zip(place) {
                    line.push_str(name);
                    self.texts.write(line, along);
                }
                line.push_str("\"/>\n");
            })?;
        }
        lines.say("</vertices>\n<triangles>\n")?;
        for number in &object.whole {
            let number = *number as usize;
            let corners = three(triangles, number * 3).map(|point| self.numbers[point as usize] - 1);
            lines.add(|line| {
                for (name, corner) in ["<triangle v1=\"", "\" v2=\"", "\" v3=\""].into_iter().zip(corners) {
                    line.push_str(name);
                    write_number(line, corner);
                }
                line.push('"');
                if let Some(looks) = self.looks {
                    looks.write_triangle(line, number, first);
                }
                line.push_str("/>\n");
            })?;
        }
        lines.say("</triangles>\n</mesh></object>\n")?;
        for point in used {
            self.numbers[point as usize] = 0;
        }
        Ok(())
    }
}

fn name_in(name: &str) -> String {
    if name.is_empty() {
        String::new()
    } else {
        format!(" name=\"{}\"", in_xml(name))
    }
}
