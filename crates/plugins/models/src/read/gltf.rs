//! glTF, as a text with its data beside it or as a GLB with all in one: a tree of nodes, some of which have a mesh.

use super::Source;
use super::gltf_cloud::{self, has_only_points};
use super::gltf_file::{
    Entries, GltfFile, Values, about_of, at, entry_at, list_at, place_of, text_at, weights_of, within as at_way,
};
use super::gltf_looks::{Look, Looks, colors_on, share};
use super::gltf_nodes::{from_columns, matrix_by, places_in};
use crate::memory::{filled, push};
use crate::model::builder::{Builder, Dress};
use crate::model::matrix::{AS_IT_IS, Matrix, both, facing, is_mirrored, mixed, moved};
use crate::model::normals::packed;
use crate::model::points::NOWHERE;
use crate::model::{About, Model};
use crate::ordered::Ordered;
use crate::pause::{EVERY, Pause, within};
use glint_num::{nearest_f32, nearest_f64, saturating_u32};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::rc::Rc;

/// Triangles are made of each three points. Kinds with a lower number are points and lines.
pub const TRIANGLES: usize = 4;
/// Each has the last two points of the one before.
const STRIP: usize = 5;
/// All have the first point.
const FAN: usize = 6;

/// Reads a glTF of either kind.
pub fn read(source: &Source<'_>) -> Done<Model> {
    let file = GltfFile::open(source)?;
    // What packs the shapes themselves, so that they can't be read without it.
    let packed = list_at(&file.json, "extensionsRequired")
        .iter()
        .find_map(|name| match name.as_str()? {
            "KHR_draco_mesh_compression" => Some("Draco"),
            "EXT_meshopt_compression" | "KHR_meshopt_compression" => Some("Meshopt"),
            _ => None,
        });
    if let Some(packed) = packed {
        return Err(Fault::said(say!(
            "It is packed with {packed}, which can't be read here",
            packed = packed
        )));
    }
    if has_only_points(&file.json) {
        return gltf_cloud::read(&file);
    }
    let reader = Reader {
        looks: Looks::of(&file),
        builder: Builder::default(),
        places: places_in(&file.json)?,
        has_others: false,
        file: &file,
    };
    reader.read(source.pause)
}

/// Where the points of a mesh are.
enum Stands {
    /// All in one place.
    At(Matrix),
    /// Each in the mean of up to four places, where the bones are that it hangs on.
    On {
        places: Vec<Matrix>,
        bones: Entries,
        weights: Entries,
    },
}

impl Stands {
    fn of(&self, point: usize) -> Matrix {
        let (places, bones, weights) = match self {
            Self::At(matrix) => return *matrix,
            Self::On { places, bones, weights } => (places, bones, weights),
        };
        mixed(&[0, 1, 2, 3].map(|at| {
            let own = |entries: &Entries| entries.values.get(point * 4 + at);
            let bone = own(bones).filter(|bone| bone.fract() <= 0.0);
            let place = bone.and_then(|bone| places.get(saturating_u32(bone) as usize));
            (place.copied().unwrap_or(AS_IT_IS), own(weights).unwrap_or(f64::NAN))
        }))
    }
}

/// The points that primitives have, by the numbers that these know them by.
struct Points {
    /// Their numbers in the model.
    numbers: Vec<u32>,
    normals: Option<Vec<u32>>,
    colors: Option<Entries>,
    /// Whether they are seen in a mirror, so that all triangles go around the other way.
    is_turned: bool,
}

struct Reader<'a> {
    file: &'a GltfFile<'a>,
    looks: Looks<'a>,
    builder: Builder,
    places: Ordered<usize, Matrix>,
    has_others: bool,
}

impl Reader<'_> {
    fn read(mut self, pause: Pause<'_>) -> Done<Model> {
        let all: Vec<(usize, Matrix)> = self.places.iter().copied().collect();
        for (done, (number, matrix)) in all.iter().enumerate() {
            let of_node = within(pause, share(done, all.len()), share(done + 1, all.len()));
            let node = entry_at(list_at(&self.file.json, "nodes"), *number)?;
            let places = self.places_of(node, *matrix)?;
            for (at, place) in places.iter().enumerate() {
                let step = within(&of_node, share(at, places.len()), share(at + 1, places.len()));
                self.add_node(node, *place, &step)?;
            }
        }
        let mut notes = self.looks.notes();
        if self.has_others {
            notes.push(say!("The points and lines in it aren't shown"));
        }
        let about = about_of(&self.file.json);
        self.builder.finish(About { notes, ..about })
    }

    /// Where the mesh of a node is that stands at `matrix`: there, or in many places from there.
    fn places_of(&self, node: &Json, matrix: Matrix) -> Done<Vec<Matrix>> {
        let Some(attributes) = at_way(node, &["extensions", "EXT_mesh_gpu_instancing", "attributes"]) else {
            return Ok(vec![matrix]);
        };
        let moves = self.entries_of(attributes, "TRANSLATION")?;
        let turns = self.entries_of(attributes, "ROTATION")?;
        let scales = self.entries_of(attributes, "SCALE")?;
        let count = moves
            .as_ref()
            .or(turns.as_ref())
            .or(scales.as_ref())
            .map_or(0, Entries::count);
        let mut places = Vec::new();
        for at in 0..count {
            let own = |all: &Option<Entries>| {
                let all = all.as_ref()?;
                Some((0..all.size).map(|part| all.part(at, part)).collect::<Vec<f64>>())
            };
            let [moves, turns, scales] = [own(&moves), own(&turns), own(&scales)];
            let place = matrix_by(moves.as_deref(), turns.as_deref(), scales.as_deref());
            push(&mut places, both(&place, &matrix))?;
        }
        Ok(places)
    }

    fn add_node(&mut self, node: &Json, matrix: Matrix, pause: Pause<'_>) -> Done {
        let Some(mesh) = at(node, "mesh") else { return Ok(()) };
        let mesh = entry_at(list_at(&self.file.json, "meshes"), place_of(mesh))?;
        let name = text_at(node, "name").or_else(|| text_at(mesh, "name"));
        self.builder.begin_part(&name.unwrap_or_default());
        self.builder.points.begin_part();
        // Often all primitives of a mesh share their points, and each has a material of its own.
        let mut known: HashMap<String, Rc<Points>> = HashMap::new();
        let primitives = list_at(mesh, "primitives");
        for (number, primitive) in primitives.iter().enumerate() {
            let mode = at(primitive, "mode").map_or(TRIANGLES, place_of);
            if mode < TRIANGLES {
                self.has_others = true;
                continue;
            }
            let attributes = at(primitive, "attributes").unwrap_or(&Json::Null);
            if at(attributes, "POSITION").is_none() {
                continue;
            }
            let count = primitives.len();
            let step = within(pause, share(number, count), share(number + 1, count));
            let targets = list_at(primitive, "targets");
            let key = format!(
                "{attributes}{}",
                targets.iter().map(Json::to_string).collect::<String>()
            );
            let points = if let Some(points) = known.get(&key) {
                Rc::clone(points)
            } else {
                let points = self.points_of(attributes, targets, node, matrix, &within(&step, 0.0, 0.5))?;
                let points = Rc::new(points);
                known.insert(key, Rc::clone(&points));
                points
            };
            self.add_primitive(primitive, mode, &points, &within(&step, 0.5, 1.0))?;
        }
        Ok(())
    }

    fn points_of(
        &mut self,
        attributes: &Json,
        targets: &[Json],
        node: &Json,
        matrix: Matrix,
        pause: Pause<'_>,
    ) -> Done<Points> {
        let skin = at(node, "skin")
            .map(|skin| self.bones_of(place_of(skin), attributes))
            .transpose()?;
        let stands = skin.flatten().unwrap_or(Stands::At(matrix));
        let mut places = self
            .file
            .entries(at(attributes, "POSITION").map_or(usize::MAX, place_of))?;
        let mut normals = self.entries_of(attributes, "NORMAL")?;
        for (number, weight) in weights_of(&self.file.json, node)?.into_iter().enumerate() {
            let Some(target) = targets.get(number).filter(|_| weight != 0.0) else {
                continue;
            };
            if let Some(target) = self.entries_of(target, "POSITION")? {
                places.add(&target, weight);
            }
            if let Some(normals) = &mut normals
                && let Some(target) = self.entries_of(target, "NORMAL")?
            {
                normals.add(&target, weight);
            }
        }
        let mut numbers = filled(places.count(), NOWHERE)?;
        let count = nearest_f64(numbers.len());
        for (point, number) in numbers.iter_mut().enumerate() {
            if point.is_multiple_of(EVERY) {
                pause(nearest_f64(point), count)?;
            }
            *number = self.builder.point(moved(places.place(point), &stands.of(point)))?;
        }
        Ok(Points {
            numbers,
            normals: normals.map(|normals| normals_by(&stands, &normals)).transpose()?,
            colors: self.entries_of(attributes, "COLOR_0")?,
            is_turned: is_mirrored(&stands.of(0)),
        })
    }

    fn entries_of(&self, attributes: &Json, name: &str) -> Done<Option<Entries>> {
        at(attributes, name)
            .map(|number| self.file.entries(place_of(number)))
            .transpose()
    }

    /// Where each point is by the bones that it hangs on.
    fn bones_of(&self, number: usize, attributes: &Json) -> Done<Option<Stands>> {
        let skin = entry_at(list_at(&self.file.json, "skins"), number)?;
        let bones = self.entries_of(attributes, "JOINTS_0")?;
        let weights = self.entries_of(attributes, "WEIGHTS_0")?;
        let (Some(bones), Some(weights)) = (bones, weights) else {
            return Ok(None);
        };
        let back = self.entries_of(skin, "inverseBindMatrices")?;
        let places = list_at(skin, "joints").iter().enumerate().map(|(at, joint)| {
            let place = self.places.get(&place_of(joint)).copied().unwrap_or(AS_IT_IS);
            match &back {
                Some(back) => both(&from_columns(|column| back.values.get(at * 16 + column)), &place),
                None => place,
            }
        });
        Ok(Some(Stands::On {
            places: places.collect(),
            bones,
            weights,
        }))
    }

    fn add_primitive(&mut self, primitive: &Json, mode: usize, points: &Points, pause: Pause<'_>) -> Done {
        let look = self.looks.look(at(primitive, "material").map(place_of))?;
        let attributes = at(primitive, "attributes").unwrap_or(&Json::Null);
        let uvs = match &look.material.picture {
            Some(_) => self.entries_of(attributes, &look.places)?,
            None => None,
        };
        let uvs = uvs.map(|uvs| uvs_by(&look, &uvs)).transpose()?;
        let colors = points
            .colors
            .as_ref()
            .map(|colors| colors_on(&look.material, colors))
            .transpose()?;
        let dress = Dress {
            colors: colors.as_deref(),
            normals: points.normals.as_deref(),
            uvs: uvs.as_deref(),
        };
        let order = at(primitive, "indices")
            .map(|number| self.file.entries(place_of(number)))
            .transpose()?;
        let order = order.map(|order| order.values);
        let count = order.as_ref().map_or(points.numbers.len(), Values::len);
        self.builder.use_material(&look.material);
        let mut at = 0;
        while at + 2 < count {
            if at.is_multiple_of(EVERY) {
                pause(nearest_f64(at), nearest_f64(count))?;
            }
            let first = if mode == FAN { 0 } else { at };
            // Every other triangle of a strip goes around the other way.
            let is_swapped = points.is_turned != (mode == STRIP && at % 2 == 1);
            let three = if is_swapped {
                [first, at + 2, at + 1]
            } else {
                [first, at + 1, at + 2]
            };
            let three = three.map(|at| match &order {
                Some(Values::Wholes(order)) => order[at],
                Some(Values::Floats(order)) => saturating_u32(order[at]),
                None => u32::try_from(at).unwrap_or(NOWHERE),
            });
            let corners = three.map(|point| points.numbers.get(point as usize).copied().unwrap_or(NOWHERE));
            if self.builder.add(corners)? {
                self.builder.dress(dress, three)?;
            }
            at += if mode == TRIANGLES { 3 } else { 1 };
        }
        Ok(())
    }
}

/// Which way the surface faces at the points, once they are where they belong.
fn normals_by(stands: &Stands, normals: &Entries) -> Done<Vec<u32>> {
    let mut ways = filled(normals.count(), 0_u32)?;
    let one = match stands {
        Stands::At(matrix) => Some(facing(matrix)),
        Stands::On { .. } => None,
    };
    for (point, way) in ways.iter_mut().enumerate() {
        let matrix = one.unwrap_or_else(|| facing(&stands.of(point)));
        *way = packed(moved(normals.place(point), &matrix));
    }
    Ok(ways)
}

/// Where points are on the picture of a `look`.
fn uvs_by(look: &Look, places: &Entries) -> Done<Vec<f32>> {
    let mut uvs = filled(places.values.len(), 0.0_f32)?;
    for (at, uv) in uvs.iter_mut().enumerate() {
        *uv = nearest_f32(places.values.get(at).unwrap_or(0.0));
    }
    if let Some(moves) = &look.moves {
        for uv in uvs.as_chunks_mut::<2>().0 {
            *uv = moves.moved(f64::from(uv[0]), f64::from(uv[1])).map(nearest_f32);
        }
    }
    Ok(uvs)
}
