//! Where everything stands on a contact sheet.

use super::Size;
use glint_num::nearest_f64;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use serde_json::{Value as Json, json};

one_of! {
    /// What a sheet is.
    Paper {
        /// A4, higher than wide.
        A4 = "a4",
        /// A4, wider than high.
        A4Across = "a4 across",
        /// The paper of North America.
        Letter = "letter",
        /// The same, wider than high.
        LetterAcross = "letter across",
        /// A screen.
        Screen = "screen",
    }
}

one_of! {
    /// What a sheet is written as.
    SheetFormat {
        /// A JPEG.
        Jpeg = "jpg",
        /// A PNG.
        Png = "png",
    }
}

impl Paper {
    /// How large it is: paper has 300 dots to an inch.
    #[must_use]
    pub fn size(self) -> Size {
        Size::from(match self {
            Self::A4 => (2480.0, 3508.0),
            Self::A4Across => (3508.0, 2480.0),
            Self::Letter => (2550.0, 3300.0),
            Self::LetterAcross => (3300.0, 2550.0),
            Self::Screen => (3840.0, 2160.0),
        })
    }
}

/// What the person has set.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSettings {
    /// What a sheet is.
    pub paper: Paper,
    /// How many pictures stand beside one another.
    pub columns: usize,
    /// How many rows of them there are.
    pub rows: usize,
    /// How much room is between the pictures, in hundredths of the sheet's shorter side.
    pub space: f64,
    /// The color of the sheet.
    pub ground: String,
    /// Whether the name of each stands below it.
    pub has_names: bool,
    /// What stands at the top.
    pub heading: String,
    /// What it is written as.
    pub format: SheetFormat,
}

impl Default for SheetSettings {
    fn default() -> Self {
        Self {
            paper: Paper::A4,
            columns: 4,
            rows: 5,
            space: 2.0,
            ground: "#ffffff".into(),
            has_names: true,
            heading: String::new(),
            format: SheetFormat::Jpeg,
        }
    }
}

impl SheetSettings {
    /// The settings that are kept as `kept`. What isn't there is as it is the first time.
    #[must_use]
    pub fn read(kept: &Json) -> Self {
        let first = Self::default();
        let text = |key: &str, first: String| kept[key].as_str().map_or(first, str::to_owned);
        let count = |key: &str, first: usize| {
            let count = kept[key].as_f64().map(glint_num::saturating_usize);
            count.filter(|count| *count > 0).unwrap_or(first)
        };
        let one = |key: &str| kept[key].as_str().unwrap_or_default();
        Self {
            paper: Paper::of(one("paper")).unwrap_or(first.paper),
            columns: count("columns", first.columns),
            rows: count("rows", first.rows),
            space: kept["space"].as_f64().unwrap_or(first.space),
            ground: text("ground", first.ground),
            has_names: kept["hasNames"].as_bool().unwrap_or(first.has_names),
            heading: text("heading", first.heading),
            format: SheetFormat::of(one("format")).unwrap_or(first.format),
        }
    }

    /// The settings as they are kept.
    #[must_use]
    pub fn written(&self) -> Json {
        json!({
            "paper": self.paper.to_string(),
            "columns": self.columns,
            "rows": self.rows,
            "space": js::num(self.space),
            "ground": self.ground,
            "hasNames": self.has_names,
            "heading": self.heading,
            "format": self.format.to_string(),
        })
    }

    /// How many pictures are on a sheet.
    #[must_use]
    pub const fn on_one(&self) -> usize {
        self.columns * self.rows
    }
}

/// A place on a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// How far it is from the left.
    pub x: f64,
    /// How far it is from the top.
    pub y: f64,
    /// How large it is.
    pub size: Size,
}

/// Where everything stands.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    /// Where the pictures can be, row by row. Below each is room for a name.
    pub areas: Vec<Area>,
    /// How high the letters of the names are, and those of the heading.
    pub letters: f64,
    /// How high the letters of the heading are.
    pub head_letters: f64,
    /// How far the feet of the names are below the pictures.
    pub name_foot: f64,
    /// How far the foot of the heading is below the top.
    pub head_foot: f64,
}

/// Lays out a sheet of this `size`. Its first picture is on the side from which the person reads.
#[must_use]
pub fn lay_out(settings: &SheetSettings, size: Size, is_right_to_left: bool) -> Layout {
    let (columns, rows) = (nearest_f64(settings.columns), nearest_f64(settings.rows));
    let shorter = size.shortest();
    let gap = js::round(shorter * settings.space / 100.0);
    let head_letters = shorter / 40.0;
    let has_heading = !trimmed(&settings.heading).is_empty();
    let top = gap
        + if has_heading {
            js::round(head_letters * 1.8)
        } else {
            0.0
        };
    let width = ((size.width - gap * (columns + 1.0)) / columns).floor();
    let height = ((size.height - top - gap * rows) / rows).floor();
    // As large as there is room for, and still to be read.
    let letters = (width * 0.07).max(shorter / 110.0).min(shorter / 45.0);
    let for_name = if settings.has_names {
        js::round(letters * 1.7)
    } else {
        0.0
    };
    let areas = (0..settings.on_one()).map(|number| {
        let (row, column) = (number / settings.columns, number % settings.columns);
        let column = if is_right_to_left {
            settings.columns - 1 - column
        } else {
            column
        };
        Area {
            x: gap + nearest_f64(column) * (width + gap),
            y: top + nearest_f64(row) * (height + gap),
            size: Size::from((width, (height - for_name).max(1.0))),
        }
    });
    Layout {
        areas: areas.collect(),
        letters,
        head_letters,
        name_foot: letters * 1.25,
        head_foot: gap + head_letters,
    }
}

impl Area {
    /// The largest place in it for a picture of this `size`, in its middle.
    #[must_use]
    pub fn for_picture(self, size: Size) -> Self {
        let part = (self.size.width / size.width).min(self.size.height / size.height);
        let own = size.scaled(part);
        Self {
            x: self.x + ((self.size.width - own.width) / 2.0).floor(),
            y: self.y + ((self.size.height - own.height) / 2.0).floor(),
            size: own,
        }
    }
}
