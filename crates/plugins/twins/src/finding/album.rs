//! Keeps what pictures look like for the next time, as it takes long to look at thousands of them.

use super::looks::Look;
use glint_num::saturating_usize;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::{js, run, store};
use serde_json::{Map, Value as Json, json};
use std::collections::HashMap;

/// How many pictures one value of the store has before the next one is begun, and how many values there are.
const TOGETHER: usize = 500;
const SHEETS: usize = 40;

/// The key of the number of the sheet that is being filled.
const CURRENT: &str = "sheet";

/// What is known of a picture without looking at it again.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// How wide it is, in pixels.
    pub width: f64,
    /// How high it is.
    pub height: f64,
    /// What it looks like.
    pub look: Look,
}

impl Known {
    fn read(kept: &Json) -> Option<Self> {
        let [width, height, look] = kept.as_array()?.as_slice() else {
            return None;
        };
        Some(Self {
            width: width.as_f64()?,
            height: height.as_f64()?,
            look: Look::read(look.as_str()?)?,
        })
    }

    fn written(&self) -> Json {
        json!([js::num(self.width), js::num(self.height), self.look.written()])
    }
}

/// All that is known. Once all sheets are full, the oldest one is filled anew. They never take more than 7 MB.
#[derive(Debug, Default)]
pub struct Album {
    /// What is known of each file, by what [`key_of`] has for it.
    all: HashMap<String, Json>,
    /// The same of the sheet that is being filled, its number, and whether the store has it as it is.
    sheet: Map<String, Json>,
    current: usize,
    is_changed: bool,
}

impl Album {
    /// All that was kept until now.
    pub async fn open() -> Done<Self> {
        let sheets = run::each((0..SHEETS).collect(), SHEETS, |_, number| async move {
            store::get(&name_of(number)).await
        });
        let sheets: Vec<Json> = sheets.await.into_iter().collect::<Done<_>>()?;
        let current = saturating_usize(store::get(CURRENT).await?.as_f64().unwrap_or(0.0));
        let mut album = Self {
            current: current % SHEETS,
            ..Self::default()
        };
        for (number, sheet) in sheets.into_iter().enumerate() {
            let Json::Object(sheet) = sheet else { continue };
            if number == album.current && sheet.len() < TOGETHER {
                album.sheet.clone_from(&sheet);
            }
            album.all.extend(sheet);
        }
        Ok(album)
    }

    /// What is known of this file.
    #[must_use]
    pub fn known_of(&self, file: &Item) -> Option<Known> {
        Known::read(self.all.get(&key_of(file))?)
    }

    /// This is known of the file from now on.
    pub fn note(&mut self, file: &Item, known: &Known) {
        let (key, known) = (key_of(file), known.written());
        self.all.insert(key.clone(), known.clone());
        self.sheet.insert(key, known);
        self.is_changed = true;
    }

    /// Gives the store what is new, and the number of the next sheet once this one is full.
    pub async fn save(&mut self) -> Done {
        if !self.is_changed {
            return Ok(());
        }
        store::set(&name_of(self.current), &Json::Object(self.sheet.clone())).await?;
        self.is_changed = false;
        if self.sheet.len() < TOGETHER {
            return Ok(());
        }
        self.current = (self.current + 1) % SHEETS;
        self.sheet = Map::new();
        store::set(CURRENT, &json!(self.current)).await
    }
}

fn name_of(sheet: usize) -> String {
    format!("sheet {sheet}")
}

/// What no other file has, and neither has this one once it is changed. Paths are long, so it has a hash (FNV-1a) of that.
fn key_of(file: &Item) -> String {
    let hash = file.path.encode_utf16().fold(0x811c_9dc5_u32, |hash, unit| {
        (hash ^ u32::from(unit)).wrapping_mul(0x0100_0193)
    });
    format!("{hash} {} {}", js::text(file.size), js::text(file.modified))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_the_key_that_the_script_had_for_it() {
        let file = |path: &str, size, modified| Item {
            path: path.into(),
            size,
            modified,
            ..Item::default()
        };
        let all = [
            (
                file(r"D:\Photos\Lake.jpg", 700.0, 1_767_225_600_000.0),
                "3655294130 700 1767225600000",
            ),
            (file(r"D:\ميناء\👍 é.jpg", 0.0, 0.0), "672519496 0 0"),
            (
                file(r"D:\a", 9_007_199_254_740_991.0, 1_767_225_600_123.0),
                "1331977084 9007199254740991 1767225600123",
            ),
        ];
        for (file, key) in all {
            assert_eq!(key_of(&file), key, "{}", file.path);
        }
    }
}
