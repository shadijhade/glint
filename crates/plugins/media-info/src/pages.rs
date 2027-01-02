//! What the person sees: the preview of a file, the pages of the five commands, and the place in the sidebar.

pub mod compare;
pub mod compat;
pub mod export;
pub mod gather;
pub mod inspect;
pub mod one;
pub mod organize;
pub mod preview;
pub mod workbench;

use glint_plugin::page::Cell;
use glint_plugin::{js, say};

/// What stands where nothing is known.
fn or_dash(text: Option<String>) -> String {
    text.unwrap_or_else(|| "—".into())
}

/// A text that is as long as the page has room for, or its beginning.
fn beginning(text: &str, most: usize) -> String {
    match js::first(text, most) {
        whole if whole.len() == text.len() => text.to_owned(),
        begin => format!("{begin}\n…"),
    }
}

/// That something was written, and what it is called.
fn saved(name: &str) -> String {
    say!("Saved {name}", name = name)
}

/// Whether files differ in something, as a small label.
fn difference(differs: bool) -> Cell {
    if differs {
        Cell::chip(say!("Differs")).tone("warn")
    } else {
        Cell::chip(say!("Same")).tone("good")
    }
}
