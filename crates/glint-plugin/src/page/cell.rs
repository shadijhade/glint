//! What stands in a cell of a table, behind the name of a fact or on a bar, and the file or folder that a row is for.

use crate::fault::{Done, Fault};
use crate::files::Item;
use crate::js;
use serde_json::{Map, Value as Json};
use std::borrow::Cow;

/// What stands in a cell. A text, a number or a yes and no is what it is, and Glint writes a size or a date as the person's
/// region has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cell {
    /// The text, the number or the yes and no. Nothing where nothing stands there.
    value: Json,
    /// What that is, where Glint has a way of its own to show it: "size", "chip".
    kind: Option<&'static str>,
    tone: Option<Cow<'static, str>>,
    path: Option<String>,
    is_folder: Option<bool>,
}

/// The tones that Glint has.
const TONES: [&str; 4] = ["info", "good", "warn", "bad"];

impl Cell {
    fn of(kind: &'static str, value: Json) -> Self {
        Self {
            kind: Some(kind),
            ..Self::plain(value)
        }
    }

    fn plain(value: Json) -> Self {
        Self {
            value,
            ..Self::default()
        }
    }

    /// So many bytes: "1.5 KB".
    #[must_use]
    pub fn size(bytes: f64) -> Self {
        Self::of("size", js::num(bytes))
    }

    /// When something was, in milliseconds since 1970.
    #[must_use]
    pub fn date(milliseconds: f64) -> Self {
        Self::of("date", js::num(milliseconds))
    }

    /// So many seconds: "3:07".
    #[must_use]
    pub fn duration(seconds: f64) -> Self {
        Self::of("duration", js::num(seconds))
    }

    /// A number, for one with a [`tone`](Self::tone).
    #[must_use]
    pub fn number(number: f64) -> Self {
        Self::of("number", js::num(number))
    }

    /// Something that people copy, in the letters of code.
    #[must_use]
    pub fn code(code: impl Into<String>) -> Self {
        Self::of("code", Json::String(code.into()))
    }

    /// A text, for one with a [`tone`](Self::tone).
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self::of("text", Json::String(text.into()))
    }

    /// A word or two that stand out.
    #[must_use]
    pub fn chip(chip: impl Into<String>) -> Self {
        Self::of("chip", Json::String(chip.into()))
    }

    /// The name of a file, with the sign of its type.
    #[must_use]
    pub fn file(name: impl Into<String>) -> Self {
        Self::of("file", Json::String(name.into()))
    }

    /// The name of a folder, with the sign of one.
    #[must_use]
    pub fn folder(name: impl Into<String>) -> Self {
        Self {
            is_folder: Some(true),
            ..Self::file(name)
        }
    }

    /// In the colors of a tone: "info", "good", "warn" or "bad".
    #[must_use]
    pub fn tone(mut self, tone: &str) -> Self {
        let known = TONES.into_iter().find(|known| *known == tone);
        self.tone = Some(known.map_or_else(|| Cow::Owned(tone.to_owned()), Cow::Borrowed));
        self
    }

    /// The file or the folder is at this path, and can be opened from there.
    #[must_use]
    pub fn at(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Whether nothing stands in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.kind.is_none() && self.value.is_null()
    }

    /// The number that it is, or that is in it. None is 0.
    pub(crate) fn amount(&self) -> f64 {
        let is_amount = matches!(self.kind, None | Some("size" | "duration" | "number"));
        self.value.as_f64().filter(|_| is_amount).unwrap_or(0.0)
    }

    /// The path of the file in it, if there is one.
    pub(crate) fn path(&self) -> Option<&str> {
        self.path.as_deref().filter(|_| self.kind.is_some())
    }

    /// As Glint reads it.
    #[must_use]
    pub fn written(self) -> Json {
        let Some(kind) = self.kind else { return self.value };
        let mut cell = Map::new();
        cell.insert(kind.to_owned(), self.value);
        if let Some(is_folder) = self.is_folder {
            cell.insert("isFolder".into(), is_folder.into());
        }
        if let Some(path) = self.path {
            cell.insert("path".into(), path.into());
        }
        if let Some(tone) = self.tone {
            cell.insert("tone".into(), tone.into_owned().into());
        }
        Json::Object(cell)
    }

    /// Writes the same as a text, behind what is in `text`. A large table has tens of thousands of them.
    pub(crate) fn write(&self, text: &mut Vec<u8>) {
        let Some(kind) = self.kind else {
            return writes(text, &self.value);
        };
        text.extend_from_slice(b"{\"");
        text.extend_from_slice(kind.as_bytes());
        text.extend_from_slice(b"\":");
        writes(text, &self.value);
        if let Some(is_folder) = self.is_folder {
            text.extend_from_slice(b",\"isFolder\":");
            writes(text, &Json::Bool(is_folder));
        }
        if let Some(path) = &self.path {
            text.extend_from_slice(b",\"path\":");
            writes_text(text, path);
        }
        if let Some(tone) = &self.tone {
            text.extend_from_slice(b",\"tone\":");
            writes_text(text, tone);
        }
        text.push(b'}');
    }
}

/// Writes `value` as JSON behind what is in `text`.
pub(crate) fn writes(text: &mut Vec<u8>, value: &Json) {
    // Nothing can go wrong with that: JSON can be written, and there is room for it.
    let _ = serde_json::to_writer(text, value);
}

fn writes_text(text: &mut Vec<u8>, value: &str) {
    let _ = serde_json::to_writer(text, value);
}

impl From<&str> for Cell {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

impl From<String> for Cell {
    fn from(text: String) -> Self {
        Self::plain(Json::String(text))
    }
}

impl From<&String> for Cell {
    fn from(text: &String) -> Self {
        Self::from(text.clone())
    }
}

impl From<bool> for Cell {
    fn from(yes: bool) -> Self {
        Self::plain(Json::Bool(yes))
    }
}

impl From<f64> for Cell {
    fn from(number: f64) -> Self {
        Self::plain(js::num(number))
    }
}

macro_rules! cells_of_wholes {
    ($($kind:ty),+) => {$(
        impl From<$kind> for Cell {
            fn from(number: $kind) -> Self {
                Self::plain(Json::from(number))
            }
        }
    )+};
}
cells_of_wholes!(usize, u64, u32, u16, i64, i32);

impl From<&Item> for Cell {
    fn from(item: &Item) -> Self {
        Self {
            path: Some(item.path.clone()),
            is_folder: Some(item.is_folder),
            ..Self::file(&item.name)
        }
    }
}

impl<Of: Into<Self>> From<Option<Of>> for Cell {
    fn from(value: Option<Of>) -> Self {
        value.map(Into::into).unwrap_or_default()
    }
}

/// The file or the folder that a row or a tile is for: Glint draws its sign, drags it, and has its own menu for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stands {
    path: String,
    is_folder: bool,
}

impl Stands {
    /// For this item.
    #[must_use]
    pub fn of(item: &Item) -> Self {
        Self {
            path: item.path.clone(),
            is_folder: item.is_folder,
        }
    }

    /// For the file at this path.
    #[must_use]
    pub fn at(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            is_folder: false,
        }
    }

    /// For the folder at this path.
    #[must_use]
    pub fn folder(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            is_folder: true,
        }
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// Writes it as Glint reads it, behind what is in `text`.
    ///
    /// # Errors
    ///
    /// When its path isn't a whole one.
    pub(crate) fn write(&self, text: &mut Vec<u8>) -> Done {
        let whole = match self.path.as_bytes() {
            [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
            [b'\\', b'\\' | b'/', ..] => true,
            _ => false,
        };
        if !whole {
            return Err(Fault::broken(format!(
                "An item or its whole path was expected, and not \"{}\"",
                self.path
            )));
        }
        text.extend_from_slice(b"{\"path\":");
        writes_text(text, &self.path);
        text.extend_from_slice(if self.is_folder { b",\"isFolder\":true}" } else { b"}" });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_cell_is_written_as_glint_reads_it() {
        let item = Item {
            path: "C:\\a.txt".into(),
            name: "a.txt".into(),
            ..Item::default()
        };
        for (cell, written) in [
            (Cell::from("Bold"), json!("Bold")),
            (Cell::from(700_u32), json!(700)),
            (Cell::from(1.5), json!(1.5)),
            (Cell::from(2.0), json!(2)),
            (Cell::from(true), json!(true)),
            (Cell::from(None::<&str>), json!(null)),
            (Cell::size(1_024.0), json!({"size": 1024})),
            (Cell::chip("OFL").tone("good"), json!({"chip": "OFL", "tone": "good"})),
            (
                Cell::from(&item),
                json!({"file": "a.txt", "isFolder": false, "path": "C:\\a.txt"}),
            ),
            (
                Cell::folder("b").at("C:\\b"),
                json!({"file": "b", "isFolder": true, "path": "C:\\b"}),
            ),
        ] {
            let mut text = Vec::new();
            cell.write(&mut text);
            assert_eq!(serde_json::from_slice::<Json>(&text).ok(), Some(written.clone()));
            assert_eq!(cell.written(), written);
        }
        assert_eq!(
            (
                Cell::size(7.0).amount(),
                Cell::from(3).amount(),
                Cell::from("3").amount()
            ),
            (7.0, 3.0, 0.0)
        );
        for (stands, written) in [
            (Stands::of(&item), Some(json!({"path": "C:\\a.txt"}))),
            (Stands::at("\\\\nas\\a"), Some(json!({"path": "\\\\nas\\a"}))),
            (
                Stands::folder("C:\\b"),
                Some(json!({"path": "C:\\b", "isFolder": true})),
            ),
            (Stands::at("a.txt"), None),
            (Stands::at("C:a"), None),
        ] {
            let mut text = Vec::new();
            let is_written = stands.write(&mut text).is_ok();
            assert_eq!(serde_json::from_slice::<Json>(&text).ok(), written);
            assert_eq!(is_written, written.is_some());
        }
    }
}
