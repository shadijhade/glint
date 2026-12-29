//! Renaming several items at once.
//!
//! The preview is worked out here, not by core: `simulate` makes every new name, and core is asked only to apply the
//! pairs it made. Core's `batch_rename` checks them again (a name Windows refuses, two items landing on one name,
//! something already there) and renames all of them or none.

mod dialog;
mod engine;
mod model;
pub mod quick;
mod rest;
#[cfg(test)]
mod tests;

pub use dialog::{BatchRenameDialog, open, open_with};
pub use engine::Item;
pub use model::{BatchRename, Source, SourceError, core_source, gather};
pub use rest::do_the_rest;
