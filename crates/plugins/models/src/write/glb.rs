//! Writes GLB: a JSON that says what is in the file, and behind it the bytes of all points, triangles and pictures.

use super::Sink;
use super::colors::{is_plain, multiplied};
use super::glb_looks::{looks_of, named};
use super::glb_rows::{Attribute, FLOAT, Group, Rows, UINT, USHORT, groups_of, place_at};
use super::pictures::Pictures;
use crate::model::{Material, Model, Part, Shade, three};
use crate::pause::Pause;
use crate::read::gltf_file::{BINARY_CHUNK, JSON_CHUNK, MAGIC};
use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::Done;
use glint_plugin::js;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// What a view of the data is for: points, or the numbers of points that make triangles.
const FOR_POINTS: u32 = 34_962;
const FOR_TRIANGLES: u32 = 34_963;

/// The color of a model whose file doesn't say it. Without a material, viewers would take it for metal.
const GRAY: Shade = Shade::Of([0.8; 3]);

/// How many rows are written at once.
const AT_ONCE: usize = 1 << 16;

/// All that goes into the file. Its head says how large it is, so this has to be known first.
struct Plan<'a> {
    model: Model,
    /// A cloud has one part, though it has no triangles.
    parts: Vec<Part>,
    rows: Rows,
    order: Vec<u32>,
    groups: Vec<Group>,
    /// How many bytes the number of a row has: 2 are enough where no part has many.
    number_size: usize,
    pictures: &'a Pictures,
}

/// Writes a `model`, with its `pictures`.
pub fn write(model: &Model, pictures: &Pictures, sink: &mut dyn Sink, pause: Pause<'_>) -> Done {
    let plan = Plan::of(model, pictures)?;
    let (views, size) = plan.views();
    let mut document = plan.scene();
    let first_view = views.len() - pictures.0.len();
    for (key, value) in looks_of(&plan.model.materials, pictures, first_view) {
        document.insert(key.to_owned(), value);
    }
    document.insert("bufferViews".to_owned(), Json::Array(views));
    document.insert("buffers".to_owned(), json!([{ "byteLength": size }]));
    let mut text = js::stringify(&Json::Object(document)).into_bytes();
    // A chunk is filled up to a multiple of four bytes: with blanks here, and with zeros where it isn't a text.
    text.resize(padded(text.len()), b' ');
    let numbers = |numbers: &[usize]| -> Vec<u8> {
        let small = numbers.iter().map(|number| saturating_u32(nearest_f64(*number)));
        small.flat_map(u32::to_le_bytes).collect()
    };
    sink.add(&numbers(&[
        MAGIC as usize,
        2,
        28 + text.len() + size,
        text.len(),
        JSON_CHUNK as usize,
    ]))?;
    sink.add(&text)?;
    sink.add(&numbers(&[size, BINARY_CHUNK as usize]))?;
    plan.write_data(sink, pause)
}

/// So many bytes, filled up to a multiple of four.
const fn padded(size: usize) -> usize {
    size.next_multiple_of(4)
}

impl<'a> Plan<'a> {
    fn of(source: &Model, pictures: &'a Pictures) -> Done<Self> {
        let mut own = source.clone();
        if source.is_cloud() {
            // Nothing shines on a cloud, as its points face nowhere.
            own.materials = vec![Arc::new(Material {
                is_lit: true,
                ..Material::of(Shade::White)
            })];
        } else if is_plain(source) {
            for material in &mut own.materials {
                Arc::make_mut(material).color = GRAY;
            }
        }
        let model = multiplied(&own, false)?;
        let rows = Rows::of(&model)?;
        let most = rows.starts.windows(2).map(|pair| pair[1] - pair[0]).max().unwrap_or(0);
        let (order, groups) = groups_of(&model)?;
        let whole = Part {
            name: String::new(),
            from: 0,
            to: 0,
        };
        Ok(Self {
            parts: if model.is_cloud() {
                vec![whole]
            } else {
                model.parts.clone()
            },
            model,
            rows,
            order,
            groups,
            // The highest number isn't for a row, but for the beginning of a new strip.
            number_size: if most <= 0xffff { 2 } else { 4 },
            pictures,
        })
    }

    /// Where everything stands in the data: each thing that rows have, the triangles, and the pictures.
    fn views(&self) -> (Vec<Json>, usize) {
        let mut views = Vec::new();
        let mut size = 0;
        let mut add = |length: usize, more: [(&str, Option<Json>); 2]| {
            let mut view = js::object([
                ("buffer", Some(json!(0))),
                ("byteOffset", Some(json!(size))),
                ("byteLength", Some(json!(length))),
            ]);
            view.extend(js::object(more));
            views.push(Json::Object(view));
            size += padded(length);
        };
        for attribute in &self.rows.attributes {
            add(
                self.rows.firsts.len() * attribute.size(),
                [
                    ("byteStride", Some(json!(attribute.size()))),
                    ("target", Some(json!(FOR_POINTS))),
                ],
            );
        }
        if !self.order.is_empty() {
            add(
                self.order.len() * 3 * self.number_size,
                [("target", Some(json!(FOR_TRIANGLES))), ("", None)],
            );
        }
        for picture in &self.pictures.0 {
            add(picture.bytes.len(), [("", None), ("", None)]);
        }
        (views, size)
    }

    /// The nodes with their meshes, and where the numbers of these stand.
    fn scene(&self) -> Map<String, Json> {
        let Model { origin, about, .. } = &self.model;
        let Rows { attributes, starts, .. } = &self.rows;
        let is_moved = origin.iter().any(|along| *along != 0.0);
        let translation = is_moved.then(|| origin.map(js::num).into_iter().collect::<Json>());
        let mut accessors = Vec::new();
        for part in 0..self.parts.len() {
            for (view, attribute) in attributes.iter().enumerate() {
                let mut places = js::object([
                    ("bufferView", Some(json!(view))),
                    ("byteOffset", Some(json!(starts[part] * attribute.size()))),
                    ("componentType", Some(json!(attribute.kind()))),
                    ("normalized", (attribute.kind() != FLOAT).then(|| json!(true))),
                    ("count", Some(json!(starts[part + 1] - starts[part]))),
                    ("type", Some(json!(attribute.shape()))),
                ]);
                if matches!(attribute, Attribute::Place) {
                    places.extend(self.bounds(part));
                }
                accessors.push(Json::Object(places));
            }
        }
        for group in &self.groups {
            accessors.push(json!({
                "bufferView": attributes.len(),
                "byteOffset": group.from * 3 * self.number_size,
                "componentType": if self.number_size == 2 { USHORT } else { UINT },
                "count": (group.to - group.from) * 3,
                "type": "SCALAR",
            }));
        }
        let extras = js::object([
            ("title", about.title.as_ref().map(|title| json!(title))),
            ("author", about.author.as_ref().map(|author| json!(author))),
        ]);
        let nodes = self.parts.iter().enumerate().map(|(mesh, part)| {
            Json::Object(js::object([
                ("name", named(&part.name)),
                ("mesh", Some(json!(mesh))),
                ("translation", translation.clone()),
            ]))
        });
        let meshes = self.parts.iter().zip(self.primitives()).map(|(part, primitives)| {
            Json::Object(js::object([
                ("name", named(&part.name)),
                ("primitives", Some(Json::Array(primitives))),
            ]))
        });
        js::object([
            (
                "asset",
                Some(json!({ "version": "2.0", "generator": "Models for Glint", "extras": extras })),
            ),
            ("scene", Some(json!(0))),
            (
                "scenes",
                Some(json!([{ "nodes": (0..self.parts.len()).collect::<Vec<_>>() }])),
            ),
            ("nodes", Some(nodes.collect())),
            ("meshes", Some(meshes.collect())),
            ("accessors", Some(Json::Array(accessors))),
        ])
    }

    /// What the mesh of each part is made of: a primitive for each of its materials, with the rows that the part has.
    fn primitives(&self) -> Vec<Vec<Json>> {
        let attributes = &self.rows.attributes;
        let rows_of = |part: usize| {
            let rows = attributes.iter().enumerate();
            js::object(rows.map(|(at, one)| (one.name(), Some(json!(part * attributes.len() + at)))))
        };
        if self.model.is_cloud() {
            return vec![vec![json!({ "attributes": rows_of(0), "material": 0, "mode": 0 })]];
        }
        let mut primitives = vec![Vec::new(); self.parts.len()];
        for (number, group) in self.groups.iter().enumerate() {
            // The numbers of the triangles stand behind the rows of all parts.
            let indices = self.parts.len() * attributes.len() + number;
            primitives[group.part].push(json!({
                "attributes": rows_of(group.part),
                "indices": indices,
                "material": group.material,
            }));
        }
        primitives
    }

    /// The box around the points of a part. A reader needs it to know how large everything is before it reads that.
    fn bounds(&self, part: usize) -> Map<String, Json> {
        let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for first in &self.rows.firsts[self.rows.starts[part]..self.rows.starts[part + 1]] {
            for (axis, along) in place_at(&self.model, *first as usize).into_iter().enumerate() {
                low[axis] = if along < low[axis] { along } else { low[axis] };
                high[axis] = if along > high[axis] { along } else { high[axis] };
            }
        }
        js::object([
            ("min", Some(low.map(js::num).into_iter().collect())),
            ("max", Some(high.map(js::num).into_iter().collect())),
        ])
    }

    fn write_data(&self, sink: &mut dyn Sink, pause: Pause<'_>) -> Done {
        let Rows {
            attributes,
            numbers,
            firsts,
            starts,
        } = &self.rows;
        let all = nearest_f64(attributes.len() * firsts.len() + self.order.len());
        let mut done = 0;
        let mut bytes = Vec::new();
        for attribute in attributes {
            for some in firsts.chunks(AT_ONCE) {
                bytes.clear();
                for first in some {
                    attribute.write(&mut bytes, &self.model, *first as usize);
                }
                sink.add(&bytes)?;
                done += some.len();
                pause(nearest_f64(done), all)?;
            }
        }
        for group in &self.groups {
            for some in self.order[group.from..group.to].chunks(AT_ONCE) {
                bytes.clear();
                for triangle in some {
                    for number in three(numbers, *triangle as usize * 3) {
                        // Each part counts its own rows.
                        let number = number as usize - starts[group.part];
                        bytes.extend_from_slice(&number.to_le_bytes()[..self.number_size]);
                    }
                }
                sink.add(&bytes)?;
                done += some.len();
                pause(nearest_f64(done), all)?;
            }
        }
        let fill = |size: usize| vec![0; padded(size) - size];
        sink.add(&fill(self.order.len() * 3 * self.number_size))?;
        for picture in &self.pictures.0 {
            sink.add(&picture.bytes)?;
            sink.add(&fill(picture.bytes.len()))?;
        }
        Ok(())
    }
}
