//! The lowest layer of Glint's window, which every view uses and which holds no app state.
//!
//! `kit` has the controls and layout helpers, `theme` the colors and sizes as tokens, `art` Glint's own pictures,
//! `i18n` the translated text (`t!`) and the reading direction, `interface_size` how large it is all drawn, `stage` the
//! transitions between a pane's views, `perf` the timings for measuring, `keep` the holder that keeps a task alive,
//! `actions` the commands and `shortcuts` the keys that run them, and `unheard` the one way to let go of a message its
//! channel won't take.
//! glint-ui re-exports each module at its root under the same name. docs/architecture/ui.md says how views use them.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, expect(clippy::missing_panics_doc, reason = "tests panic when they fail"))]

pub mod actions;
pub mod art;
pub mod frames;
pub mod i18n;
pub mod interface_size;
pub mod keep;
pub mod kit;
pub mod perf;
pub mod shortcuts;
pub mod stage;
pub mod theme;
pub mod unheard;

#[cfg(any(test, feature = "test-support"))]
pub mod testing;
