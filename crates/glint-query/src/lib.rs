//! Glint's search syntax, shared by every part that takes a query: the instant search service, the window's
//! filter and the engine's fd search.
//!
//! A query is name terms (`terms`) and filters (`parse`): `ext:`, `size:`, `dm:`, `file:`, `folder:`,
//! `path:`, the properties of photos, videos and songs, and the marks (`label:`, `tag:`, `comment:`,
//! `has:`). Matching names against terms is not here, because it depends on how each side stores names.
//!
//! Nothing here reads a file or calls Windows.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A test panics when it fails. clippy.toml's check-private-items also makes missing_panics_doc ask every test
// function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

mod filters;
mod marks;
mod parse;
mod terms;
#[cfg(test)]
mod tests;
mod typos;
mod values;

pub use filters::{Day, Filters, Item, Kind, Prop, Range, Taken, TimeUnit, age_secs};
pub use marks::{Has, MARK_KEYS, MarkTerms, MarksFilter, is_mark, is_marks_term};
pub use parse::{Query, QueryError, is_filter_term, is_prop_term, parse, without_marks, without_props};
pub use terms::{AN_I, clean_term, fold, fold_lower, is_path_term, places, split_drive_term, terms, unfolded};
pub use typos::{MAX_NEAR, edits};
