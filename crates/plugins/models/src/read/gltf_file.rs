//! What stands in a glTF or a GLB: its JSON, as far as it is about shapes and colors, and the numbers it leads to.

use super::beside::more_pictures;
use super::kinds::{Kind, u32_at};
use super::text::decoded;
use super::{Source, broken};
use crate::memory::{filled, too_large};
use crate::model::{About, Up, Vector};
use glint_num::{nearest_f32, nearest_f64, saturating_u64, saturating_usize, usize_from_u64};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, text_of};
use glint_plugin::{js, say};
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// The most bytes of JSON that are read. As a text and as objects they take several times that much memory.
const MOST_JSON: u64 = 100 << 20;

/// "glTF", "JSON" and "BIN" as numbers.
pub const MAGIC: u32 = 0x4654_6c67;
/// The chunk of a GLB that is a text.
pub const JSON_CHUNK: u32 = 0x4e4f_534a;
/// The one with the data.
pub const BINARY_CHUNK: u32 = 0x004e_4942;

/// The number that stands for ordinary numbers. The other kinds are whole ones.
pub const FLOATS: usize = 5126;

/// What something has at a `key`, if it has that.
#[must_use]
pub fn at<'a>(value: &'a Json, key: &str) -> Option<&'a Json> {
    value.get(key).filter(|value| !value.is_null())
}

/// What is at the end of a way of `keys`.
#[must_use]
pub fn within<'a>(value: &'a Json, keys: &[&str]) -> Option<&'a Json> {
    keys.iter().try_fold(value, |value, key| at(value, key))
}

/// The list at a `key`. Where there is none, it is empty.
#[must_use]
pub fn list_at<'a>(value: &'a Json, key: &str) -> &'a [Json] {
    at(value, key).and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

/// The number at a `key`.
#[must_use]
pub fn number_at(value: &Json, key: &str) -> Option<f64> {
    at(value, key).and_then(Json::as_f64)
}

/// The numbers in the list at a `key`.
#[must_use]
pub fn numbers_at(value: &Json, key: &str) -> Option<Vec<f64>> {
    let numbers = at(value, key)?.as_array()?;
    Some(
        numbers
            .iter()
            .map(|number| number.as_f64().unwrap_or(f64::NAN))
            .collect(),
    )
}

/// The text at a `key`.
#[must_use]
pub fn text_at(value: &Json, key: &str) -> Option<String> {
    at(value, key).and_then(Json::as_str).map(str::to_owned)
}

/// Where a `number` leads in a list, or beyond its end when it is none that could.
#[must_use]
pub fn place_of(number: &Json) -> usize {
    let whole = number.as_f64().filter(|number| *number >= 0.0 && number.fract() <= 0.0);
    whole.map_or(usize::MAX, saturating_usize)
}

/// The entry that another one names by its `number`.
pub fn entry_at(list: &[Json], number: usize) -> Done<&Json> {
    list.get(number).ok_or_else(missing)
}

fn missing() -> Fault {
    Fault::said(say!("It is broken, as a part is missing that another one needs"))
}

/// What a node has: triangles, and also lines or points.
pub fn primitives_of<'a>(json: &'a Json, node: &Json) -> Done<&'a [Json]> {
    let Some(mesh) = at(node, "mesh") else { return Ok(&[]) };
    Ok(list_at(
        entry_at(list_at(json, "meshes"), place_of(mesh))?,
        "primitives",
    ))
}

/// How much each target changes the mesh of a node.
pub fn weights_of(json: &Json, node: &Json) -> Done<Vec<f64>> {
    if let Some(weights) = numbers_at(node, "weights") {
        return Ok(weights);
    }
    let Some(mesh) = at(node, "mesh") else {
        return Ok(Vec::new());
    };
    let mesh = entry_at(list_at(json, "meshes"), place_of(mesh))?;
    Ok(numbers_at(mesh, "weights").unwrap_or_default())
}

/// The numbers of an accessor.
#[derive(Debug, Clone)]
pub struct Entries {
    /// All of them.
    pub values: Values,
    /// So many of them belong to each entry.
    pub size: usize,
}

/// Numbers as a list has room for them.
#[derive(Debug, Clone)]
pub enum Values {
    /// Any numbers.
    Floats(Vec<f32>),
    /// Whole ones, which can be too large for the others.
    Wholes(Vec<u32>),
}

impl Values {
    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Floats(values) => values.len(),
            Self::Wholes(values) => values.len(),
        }
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The one that stands at `at`. Beyond the end there is none.
    #[must_use]
    pub fn get(&self, at: usize) -> Option<f64> {
        match self {
            Self::Floats(values) => values.get(at).map(|value| f64::from(*value)),
            Self::Wholes(values) => values.get(at).map(|value| f64::from(*value)),
        }
    }

    /// Puts a `value` there. Beyond the end it goes nowhere.
    fn set(&mut self, at: usize, value: f64) {
        match self {
            Self::Floats(values) => {
                if let Some(place) = values.get_mut(at) {
                    *place = nearest_f32(value);
                }
            }
            Self::Wholes(values) => {
                if let Some(place) = values.get_mut(at) {
                    *place = js::to_uint32(value);
                }
            }
        }
    }
}

impl Entries {
    /// How many entries there are.
    #[must_use]
    pub fn count(&self) -> usize {
        self.values.len() / self.size
    }

    /// The `part` of an entry. Beyond the end it is no number.
    #[must_use]
    pub fn part(&self, entry: usize, part: usize) -> f64 {
        self.values.get(entry * self.size + part).unwrap_or(f64::NAN)
    }

    /// The first three numbers of an entry.
    #[must_use]
    pub fn place(&self, entry: usize) -> Vector {
        [0, 1, 2].map(|part| self.part(entry, part))
    }

    /// Adds so much of what a target has for each entry.
    pub fn add(&mut self, target: &Self, weight: f64) {
        for at in 0..target.values.len().min(self.values.len()) {
            if let (Some(own), Some(more)) = (self.values.get(at), target.values.get(at)) {
                self.values.set(at, own + more * weight);
            }
        }
    }
}

/// Where the bytes of a buffer are.
#[derive(Clone)]
enum Buffer {
    /// In the file itself, from here on.
    Inside(u64),
    /// In another one.
    Beside(Item),
    /// In the text.
    Here(Arc<Vec<u8>>),
}

/// A glTF, whose data are read once they are asked for.
pub struct GltfFile<'a> {
    /// The file.
    pub source: &'a Source<'a>,
    /// What its text says.
    pub json: Json,
    /// Where the buffer begins that is in the file itself. That is the first one of a GLB.
    inside: Option<u64>,
    buffers: RefCell<HashMap<usize, Buffer>>,
    views: RefCell<HashMap<usize, Arc<Vec<u8>>>>,
}

impl<'a> GltfFile<'a> {
    /// Opens a file of either kind.
    pub fn open(source: &'a Source<'a>) -> Done<Self> {
        let head = source.bytes(0, 20)?;
        let number = |at: usize| u32_at(&head, at).unwrap_or(0);
        let is_binary = head.len() == 20 && number(0) == MAGIC;
        let size = if is_binary {
            u64::from(number(12))
        } else {
            source.size()
        };
        if size.min(source.size()) > MOST_JSON {
            return Err(too_large());
        }
        if !is_binary {
            let text = text_of(&source.home.bytes(source.item, 0, None)?);
            return Self::of(source, &text, None);
        }
        if number(4) != 2 || number(16) != JSON_CHUNK {
            return Err(Fault::said(say!(
                "It is of an old version of glTF, which can't be read here"
            )));
        }
        let text = source.bytes(20, size)?;
        let text = text.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&text);
        let next = source.bytes(20 + size, 8)?;
        // Where the file ends there, its data are cut off, and that is found out once they are read.
        let has_data = next.len() < 8 || u32_at(&next, 4) == Some(BINARY_CHUNK);
        Self::of(source, &String::from_utf8_lossy(text), has_data.then_some(28 + size))
    }

    fn of(source: &'a Source<'a>, text: &str, inside: Option<u64>) -> Done<Self> {
        let json: Option<Json> = serde_json::from_str(text).ok();
        let Some(json) = json.filter(|json| at(json, "asset").is_some()) else {
            return Err(Fault::said(say!("It isn't a 3D model")));
        };
        Ok(Self {
            source,
            json,
            inside,
            buffers: RefCell::default(),
            views: RefCell::default(),
        })
    }

    /// The bytes of a part of the data.
    pub fn view(&self, number: usize) -> Done<Arc<Vec<u8>>> {
        if let Some(known) = self.views.borrow().get(&number) {
            return Ok(Arc::clone(known));
        }
        let view = entry_at(list_at(&self.json, "bufferViews"), number)?;
        let buffer = self.buffer(at(view, "buffer").map_or(usize::MAX, place_of))?;
        let from = saturating_u64(number_at(view, "byteOffset").unwrap_or(0.0));
        let length = number_at(view, "byteLength").map(saturating_u64);
        let home = self.source.home;
        let bytes = match &buffer {
            Buffer::Inside(begin) => home.bytes(self.source.item, begin.saturating_add(from), length)?,
            Buffer::Beside(file) => home.bytes(file, from, length)?,
            Buffer::Here(bytes) => {
                let rest = bytes.get(usize_from_u64(from)..).unwrap_or_default();
                let length = length.map_or(rest.len(), usize_from_u64);
                rest.get(..length).unwrap_or(rest).to_vec()
            }
        };
        let bytes = Arc::new(bytes);
        self.views.borrow_mut().insert(number, Arc::clone(&bytes));
        Ok(bytes)
    }

    fn buffer(&self, number: usize) -> Done<Buffer> {
        if let Some(known) = self.buffers.borrow().get(&number) {
            return Ok(known.clone());
        }
        let about = entry_at(list_at(&self.json, "buffers"), number)?;
        let buffer = if let Some(uri) = text_at(about, "uri") {
            if let Some(bytes) = data_in(&uri)? {
                Buffer::Here(Arc::new(bytes))
            } else {
                let name = decoded(&uri);
                let missing = || Fault::said(say!("“{name}” is missing, which has the shape of it", name = &name));
                Buffer::Beside(self.source.beside(&name)?.ok_or_else(missing)?)
            }
        } else {
            Buffer::Inside(self.inside.filter(|_| number == 0).ok_or_else(missing)?)
        };
        self.buffers.borrow_mut().insert(number, buffer.clone());
        Ok(buffer)
    }

    /// All numbers of an accessor.
    pub fn entries(&self, number: usize) -> Done<Entries> {
        let accessor = entry_at(list_at(&self.json, "accessors"), number)?;
        let kind = kind_of(at(accessor, "componentType"))?;
        let size = match text_at(accessor, "type").as_deref() {
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => 1,
        };
        let is_part = at(accessor, "normalized").and_then(Json::as_bool) == Some(true);
        let full = is_part.then(|| kind.full());
        let count = number_at(accessor, "count").filter(|count| *count >= 0.0 && count.fract() <= 0.0);
        let count = count.ok_or_else(broken)?;
        let (from, view) = (
            number_at(accessor, "byteOffset").unwrap_or(0.0),
            at(accessor, "bufferView"),
        );
        let step = nearest_f64(kind.size() * size);
        let length = saturating_usize(count).checked_mul(size).ok_or_else(too_large)?;
        let mut values = match kind {
            Kind::Uint => Values::Wholes(filled(length, 0)?),
            _ => Values::Floats(filled(length, 0.0)?),
        };
        if let Some(view) = view.map(place_of) {
            let bytes = self.view(view)?;
            let about = entry_at(list_at(&self.json, "bufferViews"), view)?;
            let stride = number_at(about, "byteStride").unwrap_or(step);
            if from + (count - 1.0) * stride + step > nearest_f64(bytes.len()) {
                return Err(Fault::said(say!("It is cut off")));
            }
            let (from, stride) = (saturating_usize(from), saturating_usize(stride));
            for entry in 0..length / size {
                read_entry(
                    &mut values,
                    entry * size,
                    size,
                    &bytes,
                    from + entry * stride,
                    kind,
                    full,
                )?;
            }
        }
        if let Some(sparse) = at(accessor, "sparse") {
            self.read_sparse(sparse, &mut values, size, kind, full)?;
        }
        Ok(Entries { values, size })
    }

    /// Only some entries stand there, with their numbers. The others are 0, or as before.
    fn read_sparse(&self, sparse: &Json, values: &mut Values, size: usize, kind: Kind, full: Option<f64>) -> Done {
        let part = |name: &str| {
            let part = at(sparse, name).ok_or_else(broken)?;
            let from = saturating_usize(number_at(part, "byteOffset").unwrap_or(0.0));
            let view = self.view(at(part, "bufferView").map_or(usize::MAX, place_of))?;
            Ok::<_, Fault>((view, from, at(part, "componentType")))
        };
        let (numbers, first, number_kind) = part("indices")?;
        let (changed, from, _) = part("values")?;
        let number_kind = kind_of(number_kind)?;
        for change in 0..saturating_usize(number_at(sparse, "count").unwrap_or(0.0)) {
            let entry = number_kind.read(&numbers, first + change * number_kind.size(), true);
            let entry = saturating_usize(entry.ok_or_else(broken)?);
            let from = from + change * kind.size() * size;
            read_entry(values, entry.saturating_mul(size), size, &changed, from, kind, full)?;
        }
        Ok(())
    }
}

/// Reads the numbers of an entry. Where they are parts of a whole, `full` is the one that stands for 1.
fn read_entry(
    values: &mut Values,
    at: usize,
    size: usize,
    bytes: &[u8],
    from: usize,
    kind: Kind,
    full: Option<f64>,
) -> Done {
    for part in 0..size {
        let number = kind.read(bytes, from + part * kind.size(), true).ok_or_else(broken)?;
        // The lowest number of a kind is a little less than -1, and means that.
        let number = full.map_or(number, |full| js::larger(number / full, -1.0));
        values.set(at.saturating_add(part), number);
    }
    Ok(())
}

fn kind_of(number: Option<&Json>) -> Done<Kind> {
    Ok(match number.map(place_of) {
        Some(5120) => Kind::Char,
        Some(5121) => Kind::Uchar,
        Some(5122) => Kind::Short,
        Some(5123) => Kind::Ushort,
        Some(5125) => Kind::Uint,
        Some(FLOATS) => Kind::Float,
        _ => return Err(Fault::said(say!("It has numbers of a kind that glTF doesn't have"))),
    })
}

/// What a file says of itself. In a glTF the unit is always the meter, and y goes up.
#[must_use]
pub fn about_of(json: &Json) -> About {
    let others = ["normalTexture", "occlusionTexture", "emissiveTexture"];
    let has_more = list_at(json, "materials").iter().any(|material| {
        others.iter().any(|key| at(material, key).is_some())
            || within(material, &["pbrMetallicRoughness", "metallicRoughnessTexture"]).is_some()
    });
    let mut unread = Vec::new();
    if !list_at(json, "animations").is_empty() {
        unread.push(say!("Its animations stay behind"));
    }
    if has_more {
        unread.push(more_pictures());
    }
    let asset = at(json, "asset").unwrap_or(&Json::Null);
    let extras = at(asset, "extras").unwrap_or(&Json::Null);
    About {
        unit: Some(1000.0),
        up: Some(Up::Y),
        made_with: text_at(asset, "generator"),
        title: text_at(extras, "title"),
        author: text_at(extras, "author"),
        unread,
        ..About::default()
    }
}

/// The bytes that stand in an address such as "data:application/octet-stream;base64,AAAA", or nothing.
pub fn data_in(uri: &str) -> Done<Option<Vec<u8>>> {
    let Some((head, data)) = uri.strip_prefix("data:").and_then(|rest| rest.split_once(',')) else {
        return Ok(None);
    };
    let data = decoded(data);
    if !head.ends_with(";base64") {
        return Ok(Some(data.into_bytes()));
    }
    js::from_base64(&data).ok_or_else(broken).map(Some)
}
