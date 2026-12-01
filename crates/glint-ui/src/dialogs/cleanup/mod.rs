//! Clean up: what can go to free space below a folder. glint-core's `cleanup.rs` does the finding.
//!
//! - [`open`], [`open_kind`]; the kind last picked is kept in [`LastKind`].
//! - [`Kind`] and its methods: the kinds of look.
//! - [`Helper`] and [`Helper::pick`]: the footer's quick choices.
//! - [`Options`], [`request_for`], [`SIZES`]: a look's options.
//! - [`engine_text`], [`in_root`]: words and paths.
//! - [`Source`] (glint-core in the app, a fake in tests).
//! - [`Cleanup`], a model entity (`scan`, `drop_items`, `recycle`).
//! - [`groups_of`], [`Ready`]: the results in groups.
//! - Recycling is `Explorer::file_op`, so Undo and the Recycle Bin notice are the explorer's.
//! - Notifications are raised by the view from [`CleanupEvent`].
//! - [`CleanupDialog`]: the view.
//!
//! **What it does.** Four kinds of look, in a list at the start edge. Each kind is looked for
//! the first time it is picked, in glint-core on its runtime (never the UI thread), and its answer is kept
//! while the dialog is open. Nothing is chosen until you look: a project's own build may be wanted. The
//! footer's helpers choose quickly; the big button moves what is chosen to the Recycle Bin (Windows asks
//! first about one too big for it, and Undo offers it back).
//!
//! **Details.**
//! - Rows are one height, so the list can be virtualized (it can hold 5,000).
//! - The dialog layer draws the title, so the header holds the folder's path, the badge and Refresh.
//!
//! **Keyboard.** The results are one tab stop: Up and Down move, Page Up/Down and Home/End jump, Space or
//! Enter chooses the row (or a whole group when on its heading).

use glint_core::cleanup::Found;

mod dialog;
mod model;
mod rules;
#[cfg(test)]
mod tests;

pub use dialog::open;
#[cfg(test)]
pub use dialog::open_with;
#[cfg(test)]
pub use rules::{Kind, Scan, Source};

/// What Clean up finds: glint-core's `Found` (path, size, date, kind).
pub type Item = Found;

/// The lane Clean up scans in, and asks for thumbnails in: one at a time, whichever tab opened it.
pub const LANE: &str = "cleanup";

/// A day in milliseconds.
const DAY: i64 = 86_400_000;
