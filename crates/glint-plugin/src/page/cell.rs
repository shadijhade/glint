//! What stands in a cell of a table, behind the name of a fact or on a bar, and the file or folder that a row is for.

use crate::fault::{Done, Fault};
use crate::files::Item;
use crate::js;
use serde_json::{Map, Value as Json, json};

/// What stands in a cell. A text, a number or a yes and no is what it is, and Glint writes a size or a date as the person's
/// region has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cell(Json);

impl Cell {
    fn of(kind: &str, value: Json) -> Self {
        Self(Json::Object(Map::from_iter([(kind.to_owned(), value)])))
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
        Self::of("file", Json::String(name.into())).with("isFolder", json!(true))
    }

    /// In the colors of a tone: "info", "good", "warn" or "bad".
    #[must_use]
    pub fn tone(self, tone: &str) -> Self {
        self.with("tone", json!(tone))
    }

    /// The file or the folder is at this path, and can be opened from there.
    #[must_use]
    pub fn at(self, path: impl Into<String>) -> Self {
        self.with("path", Json::String(path.into()))
    }

    fn with(mut self, key: &str, value: Json) -> Self {
        if let Json::Object(cell) = &mut self.0 {
            cell.insert(key.to_owned(), value);
        }
        self
    }

    /// Whether nothing stands in it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_null()
    }

    /// The number that it is, or that is in it. None is 0.
    pub(crate) fn amount(&self) -> f64 {
        let inside = ["size", "duration", "number"].iter().find_map(|kind| self.0.get(*kind));
        inside.unwrap_or(&self.0).as_f64().unwrap_or(0.0)
    }

    /// The path of the file in it, if there is one.
    pub(crate) fn path(&self) -> Option<&str> {
        self.0.get("path").and_then(Json::as_str)
    }

    /// As Glint reads it.
    #[must_use]
    pub fn written(self) -> Json {
        self.0
    }
}

impl From<&str> for Cell {
    fn from(text: &str) -> Self {
        Self(Json::String(text.to_owned()))
    }
}

impl From<String> for Cell {
    fn from(text: String) -> Self {
        Self(Json::String(text))
    }
}

impl From<&String> for Cell {
    fn from(text: &String) -> Self {
        Self(Json::String(text.clone()))
    }
}

impl From<bool> for Cell {
    fn from(yes: bool) -> Self {
        Self(Json::Bool(yes))
    }
}

impl From<f64> for Cell {
    fn from(number: f64) -> Self {
        Self(js::num(number))
    }
}

macro_rules! cells_of_wholes {
    ($($kind:ty),+) => {$(
        impl From<$kind> for Cell {
            fn from(number: $kind) -> Self {
                Self(Json::from(number))
            }
        }
    )+};
}
cells_of_wholes!(usize, u64, u32, u16, i64, i32);

impl From<&Item> for Cell {
    fn from(item: &Item) -> Self {
        Self(json!({ "file": item.name, "isFolder": item.is_folder, "path": item.path }))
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

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    /// As Glint reads it.
    ///
    /// # Errors
    ///
    /// When its path isn't a whole one.
    pub(crate) fn written(&self) -> Done<Json> {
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
        Ok(if self.is_folder {
            json!({ "path": self.path, "isFolder": true })
        } else {
            json!({ "path": self.path })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(Stands::of(&item).written(), Ok(json!({"path": "C:\\a.txt"})));
        assert_eq!(Stands::at("\\\\nas\\a").written(), Ok(json!({"path": "\\\\nas\\a"})));
        assert!(Stands::at("a.txt").written().is_err() && Stands::at("C:a").written().is_err());
    }
}
