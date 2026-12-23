//! Making a theme: everything about Glint's look that can be chosen, beside the window it changes.
//!
//! What there is to choose is said once, in `knobs`: Settings draws those sections on its pages, and the Studio in its
//! panel.

mod choose;
mod dropped;
mod history;
pub(crate) mod keep;
pub(crate) mod knobs;
mod live;
mod own;
mod paint;
mod panel;
mod point;
pub(crate) mod rows;
mod samples;
pub(crate) mod saving;
mod start;
mod stick;
#[cfg(test)]
mod tests;

pub use panel::{Studio, StudioEvent};
