//! The materials of a GLB, and which of its pictures lie on them.

use super::pictures::Pictures;
use crate::draw::light::brightness;
use crate::model::{Beyond, Material};
use glint_plugin::js;
use serde_json::{Map, Value as Json, json};
use std::sync::Arc;

/// What stands in the JSON about how a model looks, each with its key. The bytes of the first picture are in the view
/// `first_view`.
#[must_use]
pub fn looks_of(materials: &[Arc<Material>], pictures: &Pictures, first_view: usize) -> Vec<(&'static str, Json)> {
    let looks = materials
        .iter()
        .map(|material| look_of(material, pictures.place_of(material)));
    let mut all = vec![("materials", looks.collect())];
    if materials.iter().any(|material| material.is_lit) {
        all.push(("extensionsUsed", json!(["KHR_materials_unlit"])));
    }
    if pictures.0.is_empty() {
        return all;
    }
    let textures = (0..pictures.0.len()).map(|source| json!({ "source": source, "sampler": source }));
    all.push(("textures", textures.collect()));
    let samplers = pictures.0.iter().map(|picture| {
        let [across, down] = picture.texture.beyond.map(number_of);
        json!({ "wrapS": across, "wrapT": down })
    });
    all.push(("samplers", samplers.collect()));
    let images = pictures.0.iter().enumerate().map(|(number, picture)| {
        js::object([
            ("name", named(&picture.texture.name)),
            ("mimeType", Some(json!(picture.media_type()))),
            ("bufferView", Some(json!(first_view + number))),
        ])
    });
    all.push(("images", images.map(Json::Object).collect()));
    all
}

/// A `name`, if there is one.
#[must_use]
pub fn named(name: &str) -> Option<Json> {
    (!name.is_empty()).then(|| json!(name))
}

fn number_of(beyond: Beyond) -> u32 {
    match beyond {
        Beyond::Again => 10_497,
        Beyond::Mirrored => 33_648,
        Beyond::Edge => 33_071,
    }
}

fn look_of(material: &Material, texture: Option<usize>) -> Json {
    let [red, green, blue] = material.color.parts().map(brightness);
    let surface: Map<String, Json> = js::object([
        (
            "baseColorFactor",
            Some([red, green, blue, material.solid].map(js::num).into_iter().collect()),
        ),
        ("baseColorTexture", texture.map(|texture| json!({ "index": texture }))),
        ("metallicFactor", Some(js::num(material.metal))),
        ("roughnessFactor", Some(js::num(material.rough))),
    ]);
    let mode = if material.cut.is_some() {
        Some("MASK")
    } else if material.is_clear || material.solid < 1.0 {
        Some("BLEND")
    } else {
        None
    };
    Json::Object(js::object([
        ("name", named(&material.name)),
        ("pbrMetallicRoughness", Some(Json::Object(surface))),
        ("alphaMode", mode.map(|mode| json!(mode))),
        ("alphaCutoff", material.cut.map(js::num)),
        // Whether all triangles face outwards isn't sure for most models.
        ("doubleSided", Some(json!(true))),
        (
            "extensions",
            material.is_lit.then(|| json!({ "KHR_materials_unlit": {} })),
        ),
    ]))
}
