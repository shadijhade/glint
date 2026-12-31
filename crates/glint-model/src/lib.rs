//! Glint's logic that needs neither the window nor the engine.
//!
//! No GPUI and no window: everything here is plain Rust that the interface and the engine call, each module
//! with its own tests. Only `collate`, `format` and `natural` call Windows, through glint-win.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

pub mod archives;
pub mod aware;
pub mod better_names;
pub mod calendar;
pub mod chardiff;
pub mod collate;
pub mod color;
pub mod columns;
pub mod covers;
pub mod custom;
pub mod cut;
pub mod delimited;
pub mod disguise;
pub mod editor;
pub mod entries;
pub mod errors;
pub mod file_dialog;
pub mod file_lego;
pub mod file_types;
pub mod find;
pub mod flashfill;
pub mod format;
pub mod front_matter;
pub mod grid;
pub mod groups;
pub mod hex;
pub mod i18n;
pub mod json_tree;
pub mod keyboard;
pub mod keys;
pub mod lines;
pub mod location;
pub mod loose_json;
pub mod markdown;
pub mod marks;
pub mod menu_rows;
pub mod mosaic;
pub mod natural;
pub mod num;
pub mod page_text;
pub mod parts;
pub mod path_json;
pub mod paths;
pub mod plain;
pub mod plugins;
pub mod po;
#[cfg(test)]
mod proptests;
pub mod quote;
pub mod rank;
pub mod shortcuts;
pub mod shown_name;
pub mod sidebar;
pub mod since;
pub mod store;
pub mod style;
pub mod text;
pub mod tiling;
pub mod time_machine;
pub mod usage;
pub mod wall;
pub mod wallpaper;
pub mod whereabouts;

pub use location::{Location, Place};
