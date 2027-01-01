//! What a table can be written as, for the person to choose, and how it is written.

use crate::data::piece::Rows;
use crate::data::table::Column;
use crate::data::write::{Format, Written};
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, Place, Writes};
use glint_plugin::page::{Block, ui};
use glint_plugin::threads::Home;
use glint_plugin::{does, say, store};
use serde_json::json;
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;

/// Where the last choice is kept.
const KEY: &str = "format";

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The format that was chosen last, or a usual one. Nobody needs a file in the type that it has already.
pub async fn usual_format(kind: &str) -> Done<Format> {
    let last = store::get(KEY).await?.as_str().and_then(Format::by_name);
    Ok(last
        .into_iter()
        .chain(Format::ALL)
        .find(|format| format.ending() != kind)
        .unwrap_or(Format::Csv))
}

/// The field to choose the `format` in, which is kept for the next time.
pub fn format_field(label: String, format: &Rc<Cell<Format>>) -> Block {
    let of = Format::ALL.map(|format| {
        let label = match format {
            Format::Csv => "CSV".into(),
            Format::Excel => say!("CSV for Excel"),
            Format::Json => "JSON".into(),
            Format::JsonLines => say!("JSON lines"),
            Format::Tsv => say!("TSV, with tabs"),
        };
        (format, label)
    });
    let kept = does!([format] | to: Format | {
        format.set(to);
        store::set(KEY, &json!(to.name())).await
    });
    ui::choices(label, &format.get(), of)
        .id("format")
        .on_change(kept)
        .into()
}

/// Writes all rows into a new file at this place.
pub fn write_rows(home: &Home, place: &Place, format: Format, columns: &[Column], rows: Rows) -> Done<Item> {
    let mut writing = home.write(place, Writes::default());
    let mut written = Written::new(format, columns, rows);
    while let Some(text) = written.part()? {
        writing.add(text.as_bytes())?;
    }
    writing.finish()
}
