//! Writes OBJ: lists of points, of places on pictures and of normals, and triangles that name them. The materials are in an
//! MTL beside it.

use super::Sink;
use super::files::Names;
use super::text::{Lines, Numbers, in_one_word, most_of, rounded, write_number};
use crate::memory::filled;
use crate::model::joined::{Columns, Joined, join_rows};
use crate::model::normals::{normals_for, way_of};
use crate::model::{Beyond, Material, Model, Up, place_of, small};
use crate::pause::Pause;
use crate::read::obj::UNITS;
use glint_plugin::fault::Done;
use glint_plugin::{js, math};
use std::collections::HashSet;
use std::sync::Arc;

/// A material as an MTL has it.
#[derive(Debug, Clone)]
pub struct NamedMaterial {
    material: Arc<Material>,
    /// What the OBJ calls it.
    name: String,
    /// The name of its picture's file.
    picture: Option<String>,
}

/// The `materials` of a model, with names that are different from each other, and those that their pictures have.
#[must_use]
pub fn named_materials(materials: &[Arc<Material>], pictures: &Names) -> Vec<NamedMaterial> {
    let mut taken = HashSet::new();
    let mut named = Vec::with_capacity(materials.len());
    for (at, material) in materials.iter().enumerate() {
        let mut own = in_one_word(&material.name);
        if own.is_empty() {
            own = format!("material_{}", at + 1);
        }
        let mut name = own.clone();
        let mut number = 2;
        while !taken.insert(name.clone()) {
            name = format!("{own}_{number}");
            number += 1;
        }
        named.push(NamedMaterial {
            picture: pictures.of_material(material).map(str::to_owned),
            material: Arc::clone(material),
            name,
        });
    }
    named
}

/// The text of the MTL for the `materials` of a `model`.
#[must_use]
pub fn mtl_of(model: &Model, materials: &[NamedMaterial]) -> String {
    let clamped = clamped_in(model);
    let mut lines = vec!["# Written by Models for Glint".to_owned()];
    for (number, named) in materials.iter().enumerate() {
        let Material {
            color,
            solid,
            rough,
            metal,
            cut,
            is_clear,
            ..
        } = &*named.material;
        let shine = (2.0 / math::pow(rough.max(0.2), 4.0) - 2.0).min(1_000.0);
        lines.extend([
            String::new(),
            format!("newmtl {}", named.name),
            format!("Kd {}", color.parts().map(|part| rounded(part, 6)).join(" ")),
            format!("Ns {}", rounded(shine, 3)),
            format!("d {}", rounded(*solid, 4)),
            format!("Pr {}", rounded(*rough, 4)),
            format!("Pm {}", rounded(*metal, 4)),
            "illum 2".to_owned(),
        ]);
        let Some(picture) = &named.picture else { continue };
        let clamp = if clamped.contains(&number) { "-clamp on " } else { "" };
        lines.push(format!("map_Kd {clamp}{picture}"));
        if cut.is_some() || *is_clear {
            lines.push(format!("map_d {clamp}{picture}"));
        }
    }
    lines.push(String::new());
    lines.join("\n")
}

/// The materials whose picture ends at its edges while triangles go on beyond them. Not every program can read that.
fn clamped_in(model: &Model) -> HashSet<usize> {
    let mut clamped = HashSet::new();
    let uvs = model.corners.uvs.as_ref().map_or(&[][..], |uvs| uvs);
    for (at, uv) in uvs.iter().enumerate() {
        if (f64::from(*uv) - 0.5).abs() < 0.501 {
            continue;
        }
        let number = model.material_of.as_ref().map_or(0, |of| of[at / 6] as usize);
        let picture = model.materials[number].picture.as_ref();
        if picture.is_some_and(|picture| picture.beyond == [Beyond::Edge; 2]) {
            clamped.insert(number);
        }
    }
    clamped
}

/// What the corners of an OBJ name: points, places on pictures, and normals.
struct Parts {
    points: Joined,
    uvs: Option<Joined>,
    normals: Option<Joined>,
}

/// Writes the text of an OBJ. Its materials are in the file called `library`, if there is one.
pub fn write(
    model: &Model,
    materials: &[NamedMaterial],
    library: Option<&str>,
    sink: &mut dyn Sink,
    pause: Pause<'_>,
) -> Done {
    let (count, points) = (model.triangles.len(), model.points.len() / 3);
    let mut lines = Lines::of(sink, points + model.count(), pause);
    write_head(model, &mut lines)?;
    if let Some(library) = library {
        lines.say(&format!("mtllib {library}\n"))?;
    }
    if model.is_cloud() {
        let mut all = filled(points, 0_u32)?;
        for (point, own) in all.iter_mut().enumerate() {
            *own = small(point);
        }
        write_points(model, &all, &mut lines)?;
        return lines.finish();
    }
    let colors = model.corners.colors.as_ref().map(|colors| Columns::Of(colors));
    let of_points: Vec<Columns<'_>> = std::iter::once(Columns::Of(&model.triangles)).chain(colors).collect();
    let uvs = model.corners.uvs.as_ref();
    // Where only some corners have a normal of their own, the others have that of their surface.
    let ways = model.corners.normals.as_ref().map(|_| normals_for(model)).transpose()?;
    let parts = Parts {
        points: join_rows(&of_points, count)?,
        uvs: uvs.map(|uvs| join_rows(&[Columns::Pairs(uvs)], count)).transpose()?,
        normals: ways
            .as_ref()
            .map(|ways| join_rows(&[Columns::Of(ways)], count))
            .transpose()?,
    };
    write_points(model, &parts.points.firsts, &mut lines)?;
    if let (Some(uvs), Some(joined)) = (uvs, &parts.uvs) {
        let numbers = Numbers::up_to(1.0);
        for corner in &joined.firsts {
            let at = *corner as usize * 2;
            lines.add(|line| {
                line.push_str("vt ");
                numbers.write(line, f64::from(uvs[at]));
                line.push(' ');
                // Here a picture begins at its lower edge.
                numbers.write(line, 1.0 - f64::from(uvs[at + 1]));
                line.push('\n');
            })?;
        }
    }
    if let (Some(ways), Some(joined)) = (&ways, &parts.normals) {
        for corner in &joined.firsts {
            let way = way_of(ways[*corner as usize]).map(|along| js::fixed(along, 4));
            lines.say(&format!("vn {}\n", way.join(" ")))?;
        }
    }
    let mut used = None;
    for (number, part) in model.parts.iter().enumerate() {
        let name = Some(in_one_word(&part.name)).filter(|name| !name.is_empty());
        lines.say(&format!(
            "o {}\n",
            name.unwrap_or_else(|| format!("part_{}", number + 1))
        ))?;
        for triangle in part.from..part.to {
            let material = model.material_of.as_ref().map_or(0, |of| of[triangle] as usize);
            if library.is_some() && used != Some(material) {
                lines.say(&format!("usemtl {}\n", materials[material].name))?;
            }
            used = Some(material);
            lines.add(|line| {
                line.push('f');
                for corner in triangle * 3..triangle * 3 + 3 {
                    line.push(' ');
                    write_corner(line, corner, &parts);
                }
                line.push('\n');
            })?;
        }
    }
    lines.finish()
}

/// Says who has written it, and what its numbers mean unless they are millimeters with z up.
fn write_head(model: &Model, lines: &mut Lines<'_>) -> Done {
    lines.say("# Written by Models for Glint\n")?;
    let unit = model.about.unit.filter(|unit| (unit - 1.0).abs() > 0.0);
    let name = unit.and_then(|unit| UNITS.iter().find(|(_, size)| (size - unit).abs() <= 0.0));
    if let Some((name, _)) = name {
        lines.say(&format!("# File units = {name}\n"))?;
    }
    if model.about.up == Some(Up::Y) {
        lines.say("# Up axis: Y\n")?;
    }
    Ok(())
}

/// The points that these `corners` of triangles have, or those with these numbers in a cloud, with their colors behind them.
fn write_points(model: &Model, corners: &[u32], lines: &mut Lines<'_>) -> Done {
    let numbers = Numbers::up_to(most_of(&model.points));
    for corner in corners {
        let corner = *corner as usize;
        let point = if model.is_cloud() {
            small(corner)
        } else {
            model.triangles[corner]
        };
        let place = place_of(&model.points, point);
        let color = model.corners.colors.as_ref().map(|colors| colors[corner].to_le_bytes());
        lines.add(|line| {
            line.push('v');
            for (along, origin) in place.into_iter().zip(model.origin) {
                line.push(' ');
                numbers.write(line, along + origin);
            }
            for part in color.iter().flat_map(|color| &color[..3]) {
                line.push(' ');
                line.push_str(&js::fixed(f64::from(*part) / 255.0, 4));
            }
            line.push('\n');
        })?;
    }
    Ok(())
}

/// A corner with the numbers of its point, its place on the picture and its normal, such as 5/2/7. They begin at 1.
fn write_corner(line: &mut String, corner: usize, parts: &Parts) {
    write_number(line, parts.points.numbers[corner] + 1);
    if parts.uvs.is_none() && parts.normals.is_none() {
        return;
    }
    line.push('/');
    if let Some(uvs) = &parts.uvs {
        write_number(line, uvs.numbers[corner] + 1);
    }
    if let Some(normals) = &parts.normals {
        line.push('/');
        write_number(line, normals.numbers[corner] + 1);
    }
}
