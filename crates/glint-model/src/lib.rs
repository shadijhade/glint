//! Glint's pure logic.
//!
//! No GPUI and no window: everything here is plain Rust that the interface and the engine call, each module
//! with its own tests. Only `collate` and `format` call Windows, and so hold the unsafe code.

#![deny(unsafe_code)]
// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

#[expect(unsafe_code, reason = "compares names with Windows' own collation")]
pub mod collate;

pub mod archives;
pub mod aware;
pub mod calendar;
pub mod chardiff;
pub mod color;
pub mod columns;
pub mod cut;
pub mod editor;
pub mod entries;
pub mod file_lego;
pub mod file_types;
pub mod flashfill;
#[expect(unsafe_code, reason = "asks Windows for the user's locale and formats dates with it")]
pub mod format;
pub mod grid;
pub mod groups;
pub mod hex;
pub mod i18n;
pub mod json_tree;
pub mod keyboard;
pub mod markdown;
pub mod marks;
pub mod natural;
pub mod num;
pub mod paths;
pub mod plain;
pub mod po;
#[cfg(test)]
mod proptests;
pub mod rank;
pub mod store;
pub mod text;
pub mod time_machine;
pub mod usage;
