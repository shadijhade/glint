//! The materials of a glTF, with their pictures.

use super::beside::Missing;
use super::gltf_file::{
    Entries, GltfFile, at, data_in, entry_at, list_at, number_at, numbers_at, place_of, text_at, within,
};
use super::text::decoded;
use crate::draw::light::{brightness, shown_as};
use crate::memory::push;
use crate::model::colors::color_of;
use crate::model::{Beyond, Material, Shade, Texture, white};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::{math, say};
use serde_json::Value as Json;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

/// A material, and which of the places that a corner has on pictures is meant for its own.
pub struct Look {
    /// How it looks.
    pub material: Arc<Material>,
    /// What these places are called in the file.
    pub places: String,
    /// How a place is moved, turned and scaled before it is looked up on the picture. Mostly it isn't.
    pub moves: Option<Moves>,
}

/// How a place on a picture is moved.
#[derive(Debug, Clone, Copy)]
pub struct Moves {
    offset: [f64; 2],
    scale: [f64; 2],
    sine: f64,
    cosine: f64,
}

impl Moves {
    fn of(moves: &Json) -> Self {
        let pair = |key: &str, plain: f64| {
            let pair = numbers_at(moves, key);
            [0, 1].map(|at| {
                pair.as_ref()
                    .map_or(plain, |pair| pair.get(at).copied().unwrap_or(f64::NAN))
            })
        };
        let rotation = number_at(moves, "rotation").unwrap_or(0.0);
        Self {
            offset: pair("offset", 0.0),
            scale: pair("scale", 1.0),
            sine: math::sin(rotation),
            cosine: math::cos(rotation),
        }
    }

    /// Where the place is then that is so far across and down.
    #[must_use]
    pub fn moved(&self, across: f64, down: f64) -> [f64; 2] {
        let (x, y) = (across * self.scale[0], down * self.scale[1]);
        [
            self.cosine * x + self.sine * y + self.offset[0],
            self.cosine * y - self.sine * x + self.offset[1],
        ]
    }
}

/// The looks of a file, each of which is read once.
pub struct Looks<'a> {
    file: &'a GltfFile<'a>,
    known: HashMap<Option<usize>, Rc<Look>>,
    pictures: HashMap<usize, Option<Arc<Texture>>>,
    missing: Missing,
    has_packed: bool,
}

impl<'a> Looks<'a> {
    /// Those of a `file`.
    #[must_use]
    pub fn of(file: &'a GltfFile<'a>) -> Self {
        Self {
            file,
            known: HashMap::new(),
            pictures: HashMap::new(),
            missing: Missing::default(),
            has_packed: false,
        }
    }

    /// The look with this `number`. Without one it is white.
    pub fn look(&mut self, number: Option<usize>) -> Done<Rc<Look>> {
        if let Some(look) = self.known.get(&number) {
            return Ok(Rc::clone(look));
        }
        let look = match number {
            Some(number) => self.read(number)?,
            None => Look {
                material: white(),
                places: String::new(),
                moves: None,
            },
        };
        let look = Rc::new(look);
        self.known.insert(number, Rc::clone(&look));
        Ok(look)
    }

    fn read(&mut self, number: usize) -> Done<Look> {
        let material = entry_at(list_at(&self.file.json, "materials"), number)?;
        let surface = at(material, "pbrMetallicRoughness").unwrap_or(&Json::Null);
        let old = within(material, &["extensions", "KHR_materials_pbrSpecularGlossiness"]);
        let color = old.and_then(|old| numbers_at(old, "diffuseFactor"));
        let color = color
            .or_else(|| numbers_at(surface, "baseColorFactor"))
            .unwrap_or_else(|| vec![1.0; 4]);
        let [red, green, blue, solid] = [0, 1, 2, 3].map(|part| color.get(part).copied().unwrap_or(f64::NAN));
        let used = old
            .and_then(|old| at(old, "diffuseTexture"))
            .or_else(|| at(surface, "baseColorTexture"));
        // Where a picture says what is metal, most of it isn't.
        let is_mixed = at(surface, "metallicRoughnessTexture").is_some() || old.is_some();
        let alpha = text_at(material, "alphaMode").unwrap_or_default();
        let is_clear = alpha == "BLEND";
        let picture = used.map(|used| self.picture(at(used, "index").map_or(usize::MAX, place_of)));
        let of_surface = |mixed: f64, key: &str| {
            if is_mixed {
                mixed
            } else {
                number_at(surface, key).unwrap_or(1.0)
            }
        };
        let own = Material {
            name: text_at(material, "name").unwrap_or_default(),
            color: Shade::Of([shown_as(red), shown_as(green), shown_as(blue)]),
            solid: if is_clear { solid } else { 1.0 },
            picture: picture.transpose()?.flatten(),
            cut: (alpha == "MASK").then(|| number_at(material, "alphaCutoff").unwrap_or(0.5)),
            is_clear,
            rough: of_surface(0.6, "roughnessFactor"),
            metal: of_surface(0.0, "metallicFactor"),
            is_lit: within(material, &["extensions", "KHR_materials_unlit"]).is_some(),
        };
        let moves = used.and_then(|used| within(used, &["extensions", "KHR_texture_transform"]));
        let own_places = moves.and_then(|moves| at(moves, "texCoord"));
        let places = own_places.or_else(|| used.and_then(|used| at(used, "texCoord")));
        Ok(Look {
            material: Arc::new(own),
            places: format!("TEXCOORD_{}", places.map_or(0, place_of)),
            moves: moves.map(Moves::of),
        })
    }

    fn picture(&mut self, number: usize) -> Done<Option<Arc<Texture>>> {
        if let Some(picture) = self.pictures.get(&number) {
            return Ok(picture.clone());
        }
        let picture = self.read_picture(number)?;
        self.pictures.insert(number, picture.clone());
        Ok(picture)
    }

    fn read_picture(&mut self, number: usize) -> Done<Option<Arc<Texture>>> {
        let json = &self.file.json;
        let texture = entry_at(list_at(json, "textures"), number)?;
        let webp = || within(texture, &["extensions", "EXT_texture_webp", "source"]);
        let Some(source) = at(texture, "source").or_else(webp) else {
            self.has_packed = true;
            return Ok(None);
        };
        let image = entry_at(list_at(json, "images"), place_of(source))?;
        let sampler = at(texture, "sampler").map(|sampler| entry_at(list_at(json, "samplers"), place_of(sampler)));
        let sampler = sampler.transpose()?.unwrap_or(&Json::Null);
        let beyond = ["wrapS", "wrapT"].map(|key| match at(sampler, key).map(place_of) {
            Some(33071) => Beyond::Edge,
            Some(33648) => Beyond::Mirrored,
            _ => Beyond::Again,
        });
        let bytes = match text_at(image, "uri") {
            None => {
                let view = at(image, "bufferView").map_or(usize::MAX, place_of);
                self.file.view(view)?.as_slice().into()
            }
            Some(uri) => match data_in(&uri)? {
                Some(bytes) => bytes.into(),
                None => return self.file.source.picture(&decoded(&uri), beyond, &mut self.missing),
            },
        };
        Ok(Some(Arc::new(Texture {
            name: text_at(image, "name").unwrap_or_default(),
            beside: None,
            bytes,
            beyond,
        })))
    }

    /// Which pictures aren't shown, in words for the person.
    #[must_use]
    pub fn notes(&self) -> Vec<String> {
        let mut notes = self.missing.notes();
        if self.has_packed {
            notes.push(say!("Its pictures are packed as KTX2, which can't be shown here"));
        }
        notes
    }
}

/// The colors of points on their `material`. In the file they are brightnesses.
pub fn colors_on(material: &Material, entries: &Entries) -> Done<Vec<u32>> {
    let of_material = material.color.parts().map(brightness);
    let has_solid = material.is_clear && entries.size == 4;
    let mut colors = Vec::new();
    // Many points have the same color as the one before.
    let (mut last, mut color) = ([-1.0_f64; 4], 0);
    for point in 0..entries.count() {
        let own = [0, 1, 2, 3].map(|part| {
            if part < entries.size {
                entries.part(point, part)
            } else {
                f64::NAN
            }
        });
        if own.iter().zip(last).any(|(own, last)| own.to_bits() != last.to_bits()) {
            let [red, green, blue] = [0, 1, 2].map(|part| shown_as(of_material[part] * own[part]));
            // How solid a point is counts only where the material says that one can see through it.
            let solid = if has_solid {
                material.solid * own[3]
            } else {
                material.solid
            };
            (last, color) = (own, color_of(red, green, blue, solid));
        }
        push(&mut colors, color)?;
    }
    Ok(colors)
}

/// How far a step is that does so much `of` all.
#[must_use]
pub fn share(done: usize, of: usize) -> f64 {
    nearest_f64(done) / nearest_f64(of)
}
