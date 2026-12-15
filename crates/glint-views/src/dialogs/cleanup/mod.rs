//! Clean up: what can go to free space below a folder. glint-core's `cleanup` does the finding.
//!
//! Four kinds of look, in a list at the start edge. Each kind is looked for the first time it is picked, in glint-core
//! on its runtime (never the UI thread), and its answer is kept while the dialog is open. Nothing is chosen until you
//! look: a project's own build may be wanted. What the person ignores (a row's Ignore action) is saved in Settings and
//! left out of every look, with a strip that lists it and takes it back. The footer's helpers choose quickly; the big
//! button asks first (how many and how much, unless Settings turns that off) and moves what is chosen to the Recycle
//! Bin through `Explorer::file_op` (Windows asks first about an item too big for it), so Undo and the Recycle Bin notice
//! are the explorer's.

use glint_core::cleanup::Found;

mod dialog;
mod model;
mod rules;
#[cfg(test)]
mod tests;

pub use dialog::{open, open_with};
pub use rules::{Kind, Scan, Source};

/// What Clean up finds: glint-core's `Found` (path, size, date, kind).
pub type Item = Found;

/// The lane Clean up scans in, and asks for thumbnails in: one at a time, whichever tab opened it.
pub const LANE: &str = "cleanup";

/// A day in milliseconds.
const DAY: i64 = 86_400_000;
