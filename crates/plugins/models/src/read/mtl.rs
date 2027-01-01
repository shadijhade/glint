//! MTL: the materials of an OBJ, in a file of their own.

use super::Source;
use super::beside::Missing;
use super::text::text_of;
use crate::model::{Beyond, Material, Shade, Texture, Vector};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::{js, letters, math};
use std::collections::HashMap;
use std::sync::Arc;

/// A material of an OBJ, and how a place on it is moved before it is looked up on its picture.
#[derive(Debug, Clone)]
pub struct ObjMaterial {
    /// How it looks.
    pub look: Arc<Material>,
    /// How often its picture is there on what would be once: across and up.
    pub scale: [f64; 2],
    /// How far that is moved.
    pub moved: [f64; 2],
    /// Whether it has pictures of other things than its colors.
    pub has_more: bool,
}

impl ObjMaterial {
    /// One that looks like this, with its picture as it is.
    #[must_use]
    pub fn of(look: Material) -> Self {
        Self {
            look: Arc::new(look),
            scale: [1.0; 2],
            moved: [0.0; 2],
            has_more: false,
        }
    }
}

/// The pictures that nothing here reads.
const MORE: [&str; 10] = [
    "map_bump", "map_ke", "map_ks", "map_ns", "map_pm", "map_pr", "bump", "disp", "norm", "refl",
];

/// How rough something is that has no highlight.
const MATTE: f64 = 1.0;

/// The options of a map that have numbers behind them, and those with a word.
const WITH_NUMBERS: [&str; 4] = ["o", "s", "t", "mm"];
const WITH_WORD: [&str; 10] = [
    "blendu",
    "blendv",
    "boost",
    "texres",
    "clamp",
    "bm",
    "imfchan",
    "type",
    "cc",
    "colorspace",
];

/// Reads the materials in `file`, each with its name. Pictures that aren't there go into `missing`.
pub fn read(file: &Item, source: &Source<'_>, missing: &mut Missing) -> Done<Vec<ObjMaterial>> {
    let mut materials: Vec<ObjMaterial> = Vec::new();
    let mut pictures: HashMap<(bool, String), Option<Arc<Texture>>> = HashMap::new();
    let text = text_of(&source.home.bytes(file, 0, None)?);
    for (key, text) in text.split(['\r', '\n']).filter_map(statement_in) {
        if key == "newmtl" {
            materials.push(ObjMaterial::of(Material {
                name: text.to_owned(),
                ..Material::of(Shade::White)
            }));
            continue;
        }
        let Some(material) = materials.last_mut() else { continue };
        if key == "map_kd" {
            let map = Map::of(text);
            let used = (map.is_clamped, map.name.to_owned());
            let picture = if let Some(picture) = pictures.get(&used) {
                picture.clone()
            } else {
                let beyond = if map.is_clamped { Beyond::Edge } else { Beyond::Again };
                let picture = source.picture(map.name, [beyond; 2], missing)?;
                pictures.insert(used, picture.clone());
                picture
            };
            if picture.is_some() {
                let look = Arc::make_mut(&mut material.look);
                // Many files have a black color beside the picture, which isn't meant to go with it.
                look.color = Shade::White;
                look.picture = picture;
                (material.scale, material.moved) = (map.scale, map.moved);
            }
        } else if MORE.contains(&&*key) {
            material.has_more = true;
        } else {
            change(Arc::make_mut(&mut material.look), &key, text);
        }
    }
    Ok(materials)
}

/// The key in a line, in small letters, and what stands behind it.
fn statement_in(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start_matches(letters::is_space);
    let end = line.find(letters::is_space)?;
    let (key, rest) = line.split_at_checked(end)?;
    let rest = letters::trimmed(rest);
    let is_one = !key.starts_with('#') && !rest.contains(['\u{2028}', '\u{2029}']);
    is_one.then(|| (key.to_lowercase(), rest))
}

/// Changes a `material` as a statement with numbers says it.
fn change(material: &mut Material, key: &str, text: &str) {
    // What isn't there on the picture is cut out, such as what is between leaves.
    if key == "map_d" {
        material.cut = Some(0.5);
        return;
    }
    let numbers: Vec<f64> = text
        .split(letters::is_space)
        .filter(|word| !word.is_empty())
        .map(js::number)
        .collect();
    let first = numbers.first().copied().unwrap_or(0.0);
    if !first.is_finite() {
        return;
    }
    let part = first.clamp(0.0, 1.0);
    let is_matte = |rough: f64| rough >= MATTE;
    match key {
        "kd" if material.picture.is_none() => material.color = Shade::Of(color_of(&numbers)),
        "d" => material.solid = part,
        // MeshLab writes 1 for what is solid. For others that is something that nobody can see.
        "tr" => material.solid = if part >= 1.0 { 1.0 } else { 1.0 - part },
        "ns" if !is_matte(material.rough) => material.rough = math::pow(2.0 / (first.max(0.0) + 2.0), 0.25),
        "ks" if numbers.iter().all(|number| number.abs() <= 0.0) => material.rough = MATTE,
        // The first two ways of lighting have no highlights.
        "illum" if first < 2.0 => material.rough = MATTE,
        "pr" => material.rough = part,
        "pm" => material.metal = part,
        _ => {}
    }
}

/// A color of three numbers. One alone is a gray.
fn color_of(numbers: &[f64]) -> Vector {
    let red = numbers.first().copied().unwrap_or(0.0);
    [0, 1, 2].map(|at| numbers.get(at).copied().unwrap_or(red).clamp(0.0, 1.0))
}

/// What stands behind the key of a map: options, and the name of its picture.
struct Map<'a> {
    name: &'a str,
    scale: [f64; 2],
    moved: [f64; 2],
    is_clamped: bool,
}

impl<'a> Map<'a> {
    fn of(text: &'a str) -> Self {
        let mut map = Self {
            name: text,
            scale: [1.0; 2],
            moved: [0.0; 2],
            is_clamped: false,
        };
        while let Some(rest) = map.take() {
            map.name = rest;
        }
        map
    }

    /// Takes the option that the text begins with, and gives what stands behind it.
    fn take(&mut self) -> Option<&'a str> {
        let (key, mut rest) = word_in(self.name.strip_prefix('-')?)?;
        let key = key.to_ascii_lowercase();
        if WITH_NUMBERS.contains(&&*key) {
            let mut numbers = Vec::new();
            while let Some((word, behind)) = word_in(rest).filter(|(word, _)| numbers.len() < 3 && is_number(word)) {
                numbers.push(js::number(word));
                rest = behind;
            }
            let (across, up) = (*numbers.first()?, numbers.get(1).copied());
            // The number for up can be left out.
            match &*key {
                "s" => self.scale = [across, up.unwrap_or(1.0)],
                "o" => self.moved = [across, up.unwrap_or(0.0)],
                _ => {}
            }
            return Some(rest);
        }
        let (word, rest) = word_in(rest).filter(|_| WITH_WORD.contains(&&*key))?;
        if key == "clamp" {
            self.is_clamped = word.eq_ignore_ascii_case("on");
        }
        Some(rest)
    }
}

/// The first word of `text` and what stands behind the blanks behind it, of which there is at least one.
fn word_in(text: &str) -> Option<(&str, &str)> {
    let (word, rest) = text.split_at_checked(text.find(letters::is_space)?)?;
    (!word.is_empty()).then(|| (word, rest.trim_start_matches(letters::is_space)))
}

/// Whether a `word` is a number as an option has it: "-0.5", "1e-3".
fn is_number(word: &str) -> bool {
    let is_written = |text: &str, others: &str| {
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let is_one = |sign: char| sign.is_ascii_digit() || others.contains(sign);
        !unsigned.is_empty() && unsigned.chars().all(is_one)
    };
    match word.split_once(['e', 'E']) {
        Some((part, power)) => is_written(part, ".") && is_written(power, ""),
        None => is_written(word, "."),
    }
}
