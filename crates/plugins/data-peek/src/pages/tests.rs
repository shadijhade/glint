//! Tries the plugin in a window of Glint that the kit plays.

mod ask;
mod columns;
mod convert;
mod in_words;
mod tables;

use crate::plugin;
use glint_plugin::test::{File, Page, Window};
use serde_json::{Value as Json, json};

/// A database with five tables and views: one is empty, and one has a question that can't be answered.
const SHOP: &[u8] = include_bytes!("../gold/pages/shop.db");
/// One with a single table, whose name can't be that of a file, and a view.
const NOTES: &[u8] = include_bytes!("../gold/pages/notes.db");
/// 40 columns in a file that has each by itself, and the 31st of them is broken.
const BROKEN_COLUMN: &[u8] = include_bytes!("../gold/pages/broken-column.parquet");
/// 130 columns.
const WIDE: &[u8] = include_bytes!("../gold/pages/wide.parquet");
/// An id, a year, an amount, and a number that is too long for a float.
const NUMBERS: &[u8] = include_bytes!("../gold/pages/numbers.parquet");

const PRICES: &[u8] = b"id;price\n1;2,5\n2;10\n";

const ASK: &str = "ask";
const CONVERT: &str = "convert";

/// Where the files are.
fn at(name: &str) -> String {
    format!("C:\\data\\{name}")
}

/// A window with these files, in the region that `about` says.
fn window_in(about: Json, files: &[(&str, &[u8])]) -> Window {
    let may = json!([{ "read": "chosen" }, { "write": "beside" }, { "use": "agents" }]);
    let window = Window::open(plugin(), &may, about);
    for (name, bytes) in files {
        window.around.files.borrow_mut().add(&at(name), File::of_bytes(*bytes));
    }
    window
}

fn window(files: &[(&str, &[u8])]) -> Window {
    window_in(json!({}), files)
}

/// What a command shows for these files of a window.
fn run(window: &Window, command: &str, names: &[&str]) -> Page {
    let paths: Vec<String> = names.iter().map(|name| at(name)).collect();
    window.run(command, &paths.iter().map(|path| &**path).collect::<Vec<_>>())
}

/// The preview with this name of a file.
fn preview(name: &str, file: &str, bytes: &[u8]) -> Page {
    window(&[(file, bytes)]).preview(name, &at(file))
}

/// A text with so many lines: `line` makes each of its number.
fn lines(count: usize, line: impl Fn(usize) -> String) -> String {
    let mut lines = String::new();
    for n in 0..count {
        lines.push_str(&line(n));
        lines.push('\n');
    }
    lines
}

/// What the person can choose in a field.
fn choices_in(page: &Page, label: &str) -> Vec<String> {
    let of = page.field(label)["of"].as_array().cloned().unwrap_or_default();
    of.iter()
        .map(|choice| choice["label"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The tables on a page: the titles of their columns, and their rows.
fn tables_in(page: &Page) -> Vec<(Vec<String>, Vec<Json>)> {
    let tables = page
        .blocks()
        .into_iter()
        .map(|block| block["table"].clone())
        .filter(Json::is_object);
    let tables = tables.map(|table| {
        let titles = table["columns"].as_array().into_iter().flatten();
        let titles = titles.map(|column| column["title"].as_str().unwrap_or_default().to_owned());
        (titles.collect(), table["rows"].as_array().cloned().unwrap_or_default())
    });
    tables.collect()
}

/// The rows of the first table on a page.
fn rows_in(page: &Page) -> Json {
    tables_in(page)
        .into_iter()
        .next()
        .map_or(Json::Null, |(_, rows)| rows.into())
}

/// The rows of the table with these titles.
fn rows_below(page: &Page, titles: &[&str]) -> Json {
    let table = tables_in(page).into_iter().find(|(own, _)| own == titles);
    table.map_or(Json::Null, |(_, rows)| rows.into())
}
