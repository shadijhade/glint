//! Comparing two files, as text, as pictures or as bytes. glint-core's `filediff` does the comparing, asked through a
//! `Backend` (a fake in tests), never on the UI thread.
//!
//! The rows are a `uniform_list`, so a file of 100,000 lines draws only the rows on screen, each shaped as it is
//! drawn. Over 8 MB glint-core says "too big" and the dialog offers the bytes instead, read 64 KB at a time as rows
//! are drawn, in pages of `PAGE_ROWS` rows (GPUI places rows with 32-bit pixels, exact only up to 16 million).
//!
//! The *left* and the *right* file have nothing to do with the reading direction: like code and bytes, the panes keep
//! their order in the Arabic interface, and the chrome around them mirrors as everywhere.

mod analysis;
mod backend;
mod bytes;
mod dialog;
mod pictures;
#[cfg(test)]
mod tests;
mod text;

use crate::kit::prelude::*;

/// A row's height (`h-5`, 20 px at the usual size).
const LINE: Rems = rems(1.25);
/// Lines of context kept around a change in the Context view (`±3`).
const CONTEXT_LINES: usize = 3;
/// The most characters of a line that are drawn: a longer one shows its first part and an ellipsis, as shaping a
/// minified line of a megabyte every frame would not do.
const MAX_SHOWN_CHARS: usize = 2_000;
/// Bytes in a row of the bytes view (`ROW`).
const BYTES_ROW: u64 = 16;
/// Bytes read at a time in the bytes view (`WINDOW`).
const WINDOW: u64 = 64 * 1024;
/// Rows in a page of the bytes view.
const PAGE_ROWS: u64 = 1 << 18;
/// Windows of the bytes view kept (3 MB for both files).
const KEPT_WINDOWS: usize = 24;

pub use backend::{CoreBackend, Side};
pub use dialog::{open, open_with};
