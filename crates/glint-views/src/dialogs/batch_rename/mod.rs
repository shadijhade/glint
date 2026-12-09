//! Renaming several items at once. glint-core's `batch_rename.rs` does the renaming.
//!
//! - [`BatchRename`], a model entity made by [`open`]: the items and their new names.
//! - `Rules`, held by the model: what the person has set.
//! - `simulate`, pure; the model keeps its latest answer.
//! - `split_stem_ext`, `transform_case`, `validate_target_name`: the helpers.
//! - `Source::details`, asked once when the pattern wants a detail.
//! - `Source::rename` (core's two-phase, all-or-nothing renamer).
//! - [`BatchRenameDialog`], opened with [`open`].
//! - `renamed`: a notification with an Undo button (Ctrl+Z too).
//! - `LastBatch`, a global the dialog's header button ("Undo last batch") reads.
//! - [`quick`]: a saved pattern applied in one press ("Rename as"), and the names of New's saved folders.
//!
//! The preview is computed here, not by core. `simulate` works out every new name, and core is asked only to
//! apply the pairs; core's `batch_rename` re-checks them (a name Windows refuses, two items landing on one name,
//! something already there) and renames all of them or none. The pairs `simulate` produces are what
//! `Source::rename` gets.
//!
//! - Find and replace uses the regex crate (through `glint_model::text`): the usual syntax for patterns and `$1`, `$&`,
//!   `$<name>` in the replacement, but lookaround and back-references are refused (the error is shown, nothing is
//!   renamed), and `\d`, `\w`, `\b` are Unicode-aware.
//! - Start # and Step are whole numbers ("2.5" is 2).
//! - Ctrl+Z takes a batch back too: `renamed` keeps an `UndoAction::RenameBatch` (the pairs of `undo_ops`) as the
//!   step "rename of 3 items", the notification's Undo button and the dialog's "Undo last batch" run that same step,
//!   and the explorer runs it through core's all-or-nothing renamer, says how it went and reads the folders again.

mod dialog;
mod engine;
mod model;
pub mod quick;
#[cfg(test)]
mod tests;

#[cfg(any(test, feature = "test-support"))]
pub use dialog::open_with;
pub use dialog::{BatchRenameDialog, open};
pub use engine::Item;
pub use model::{BatchRename, core_source, gather};
#[cfg(any(test, feature = "test-support"))]
pub use model::{Source, SourceError};
