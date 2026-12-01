//! Comparing two files. glint-core's `filediff.rs` does the comparing.
//!
//! - [`open`]: two files, by their paths.
//! - [`Side`]: one of them.
//! - [`CompareDialog`]: Text, Pictures, Bytes, Swap.
//! - [`TextModel`]: the comparison.
//! - [`TextPane`]: the rows, the toolbar and the find bar.
//! - [`Analysis`], [`visible_items`], [`marks`] (pure, tested): the change blocks, what the list shows, the marked
//!   runs.
//! - [`PicturesPane`] and [`BytesPane`]: the other two views.
//!
//! **The five parts of a dialog** (see [`super`]): the comparing lives in a model entity ([`TextModel`]) that
//! asks glint-core through a [`Backend`] (never the UI thread; a fake in tests); the views draw only with kit
//! controls, theme tokens and `t!`; every row, button and bar has a role and a name; Escape closes it (or closes
//! the find bar first); and the tests open it with a fake backend.
//!
//! **Big files.** The rows are a `uniform_list`, so a file of 100,000 lines draws the dozen rows on screen. A row's
//! text is shaped only when drawn (and GPUI keeps the shaping from frame to frame), a line longer than
//! [`MAX_SHOWN_CHARS`] shows its first part and an ellipsis (shaping a minified line of a megabyte every frame would
//! not do), and the comparing, the change blocks and the find all run in the background. Over 8 MB glint-core says "too
//! big" and the dialog offers the bytes instead; the bytes are read 64 KB at a time as rows are drawn, in pages of
//! [`PAGE_ROWS`] rows (GPUI places rows with 32-bit pixels, exact only up to 16 million).
//!
//! **Left and right.** The two files are the *left* and the *right* one, in a way that has nothing to do with the
//! reading direction, so, like code and bytes, the panes keep their order in the Arabic interface: the left file
//! stays on the left. The chrome around them (toolbar, buttons) mirrors as everywhere.
//!
//! **Opening it.** `MenuEvent::Compare { left, right }` (the menus' "Compare … and …", "Compare with … in the
//! other pane") and the `CompareFiles` action (Ctrl+M, with the two files selected or one in each pane) call
//! `dialogs::compare_files::open(window, cx, left, right)`. The Versions dialog's `Request::CompareFiles { then,
//! now }` calls it with the made copy as `left`.
//!
//! **Details:**
//! - The first Enter in the find box goes to the first match.
//! - The hatching of the empty half of a row is a plain muted fill, and the checks behind a picture are the
//!   muted ground.
//! - The pictures' two sliders (swipe place or blend, and tolerance) are minus and plus buttons that step by
//!   10%; the pixel difference is the same, worked out in the background (GPUI has no slider in the kit).
//! - The hover text of a row's halves (the whole line) is not drawn: the row's name says both lines, and the list
//!   would otherwise create a tooltip per row.
//! - Not exercised by a test: the Difftastic install button and the AST switch (they read the Settings tools
//!   model, whose fake is private to that module).
//! - A line longer than [`MAX_SHOWN_CHARS`] characters is cut when drawn.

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
/// The most characters of a line that are drawn (see the module docs).
const MAX_SHOWN_CHARS: usize = 2_000;
/// Bytes in a row of the bytes view (`ROW`).
const BYTES_ROW: u64 = 16;
/// Bytes read at a time in the bytes view (`WINDOW`).
const WINDOW: u64 = 64 * 1024;
/// Rows in a page of the bytes view.
const PAGE_ROWS: u64 = 1 << 18;
/// Windows of the bytes view kept (3 MB for both files).
const KEPT_WINDOWS: usize = 24;

#[cfg(test)]
pub use backend::{CoreBackend, Side};
pub use dialog::open;
#[cfg(test)]
pub use dialog::open_with;
