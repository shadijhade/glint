//! What slicers keep in a 3MF beside the model: the filament of each part, and which parts aren't printed but only say where
//! to print in another way. Bambu Studio, `OrcaSlicer` and `PrusaSlicer` do it nearly alike.

use super::threemf_looks::Id;
use super::xml::{Tags, Xml};
use super::zip::Zip;
use crate::memory::{MOST_OBJECTS, too_large};
use crate::ordered::Ordered;
use glint_plugin::fault::Done;
use glint_plugin::{js, letters};

/// What a slicer says of a model.
#[derive(Debug, Default)]
pub struct Slicer {
    /// The colors of the filaments, such as "#FF8000". The first one has the number 1.
    pub filaments: Vec<String>,
    /// The parts of the objects on the plate, by the object.
    pub objects: Ordered<Id, Vec<SlicerPart>>,
}

/// A part of an object.
#[derive(Debug, Clone)]
pub struct SlicerPart {
    /// The object that it is in the files of Bambu Studio.
    pub id: f64,
    /// The triangles that it has in those of `PrusaSlicer`, where an object is all in one piece.
    pub from: f64,
    /// The one behind the last of them.
    pub to: f64,
    /// What it is called.
    pub name: String,
    /// The number of its filament. Without one it is 0.
    pub filament: f64,
    /// Whether it is printed.
    pub is_printed: bool,
}

/// Where they keep it: the parts, and the filaments.
const PARTS: [&str; 2] = ["metadata/model_settings.config", "metadata/slic3r_pe_model.config"];
const FILAMENTS: [&str; 2] = ["metadata/project_settings.config", "metadata/slic3r_pe.config"];

/// Reads what a slicer has left in the package, if one has.
pub fn read(zip: &Zip<'_>) -> Done<Slicer> {
    let first = |names: [&str; 2]| names.iter().find_map(|name| zip.entry(name));
    let mut reader = Reader::default();
    if let Some(parts) = first(PARTS) {
        let mut xml = Xml::default();
        zip.each_part(parts, None, |part| xml.go_on(part, |tags| reader.take(tags)))?;
    }
    let settings = match first(FILAMENTS) {
        Some(filaments) => String::from_utf8_lossy(&zip.unpacked(filaments)?).into_owned(),
        None => String::new(),
    };
    Ok(Slicer {
        filaments: colors_in(&settings),
        objects: reader.objects,
    })
}

/// The parts that are read.
struct Reader {
    objects: Ordered<Id, Vec<SlicerPart>>,
    object: Option<Id>,
    /// The filament of an object, for the parts that don't have one of their own.
    filament: f64,
    /// How many objects and parts there are so far.
    count: usize,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            objects: Ordered::default(),
            object: None,
            filament: 1.0,
            count: 0,
        }
    }
}

impl Reader {
    fn take(&mut self, tags: &Tags<'_>) -> Done {
        if tags.is_end {
            return Ok(());
        }
        let (is_object, is_part) = (tags.is("object"), tags.is("part") || tags.is("volume"));
        if is_object || is_part {
            self.count += 1;
        }
        if self.count > MOST_OBJECTS {
            return Err(too_large());
        }
        if is_object {
            let id = Id::of(tags.number("id"));
            self.filament = 1.0;
            self.objects.insert(id, Vec::new());
            self.object = Some(id);
        } else if is_part {
            let kind = tags.text("subtype");
            let part = SlicerPart {
                id: tags.number("id"),
                from: tags.number("firstid"),
                to: tags.number("lastid") + 1.0,
                name: String::new(),
                filament: self.filament,
                is_printed: kind.is_none_or(|kind| kind == "normal_part"),
            };
            if let Some(parts) = self.parts() {
                parts.push(part);
            }
        } else if tags.is("metadata")
            && let Some(key) = tags.text("key")
        {
            self.change(&key, tags.text("value").unwrap_or_default());
        }
        Ok(())
    }

    /// The parts of the object that is read. What stands before the first one belongs to none.
    fn parts(&mut self) -> Option<&mut Vec<SlicerPart>> {
        self.objects.get_mut(&self.object?)
    }

    fn change(&mut self, key: &str, value: String) {
        // A part with 0 has the filament of its object.
        let filament = if key == "extruder" { js::number(&value) } else { 0.0 };
        let Some(part) = self.parts().and_then(|parts| parts.last_mut()) else {
            if filament > 0.0 {
                self.filament = filament;
            }
            return;
        };
        if filament > 0.0 {
            part.filament = filament;
        }
        match key {
            "volume_type" => part.is_printed = value == "ModelPart",
            "name" => part.name = value,
            _ => {}
        }
    }
}

/// The most letters of a list of colors that are looked at. A thousand filaments have fewer.
const MOST_LETTERS: usize = 1 << 16;

/// The colors of the filaments in the settings, which are JSON from one slicer and lines from the other. The colors that new
/// filaments get can stand before them, under a longer name.
fn colors_in(settings: &str) -> Vec<String> {
    let list = settings.match_indices("filament_colo").find_map(|(at, begin)| {
        let before = settings.get(..at)?.chars().next_back();
        if before.is_some_and(|letter| letter.is_ascii_lowercase() || letter == '_') {
            return None;
        }
        let rest = settings.get(at + begin.len()..)?;
        let rest = rest.strip_prefix('u').unwrap_or(rest).strip_prefix('r')?;
        let rest = rest
            .strip_prefix('"')
            .unwrap_or(rest)
            .trim_start_matches(letters::is_space);
        let rest = rest.strip_prefix([':', '='])?.trim_start_matches(letters::is_space);
        // A list ends with its bracket, and else the line does.
        let end: &[char] = if rest.starts_with('[') {
            &[']']
        } else {
            &['\n', '\r', '\u{2028}', '\u{2029}']
        };
        rest.split(end).next()
    });
    let list = js::first(list.unwrap_or_default(), MOST_LETTERS);
    list.split('#')
        .skip(1)
        .filter_map(|color| color.get(..6))
        .filter(|color| color.bytes().all(|digit| digit.is_ascii_hexdigit()))
        .map(|color| format!("#{color}"))
        .collect()
}

/// The filament that most of a triangle is painted with, or 0. From its end on, each digit of the `code` is a triangle that
/// is all of one color, or one that is cut into up to four others, which come next.
#[must_use]
pub fn painted_with(code: &str) -> u32 {
    /// What a sign stands for that is no digit.
    const NONE: u32 = u32::MAX;
    let mut signs = code.chars().rev();
    let mut digit = || signs.next().map_or(Some(0), |sign| sign.to_digit(16));
    let mut shares: Vec<(u32, f64)> = Vec::new();
    // The shares of the triangles that are still to be read.
    let mut left = vec![1.0];
    while let Some(share) = left.pop() {
        let triangle = digit().unwrap_or(0);
        let cuts = triangle & 3;
        if cuts > 0 {
            let part = share / f64::from(cuts + 1);
            left.extend((0..=cuts).map(|_| part));
            continue;
        }
        let filament = if triangle == 12 {
            digit().map_or(NONE, |more| more + 3)
        } else {
            triangle >> 2
        };
        match shares.iter_mut().find(|(own, _)| *own == filament) {
            Some((_, sum)) => *sum += share,
            None => shares.push((filament, share)),
        }
    }
    let most = shares.iter().fold(
        (0, f64::NEG_INFINITY),
        |most, share| if share.1 > most.1 { *share } else { most },
    );
    if most.0 == NONE { 0 } else { most.0 }
}
