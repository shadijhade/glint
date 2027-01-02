//! The kit of Glint's own plugins. Each is a program, which Glint starts once it has checked that its makers signed it
//! (`glint_core`'s `plugins/native.rs`), and this is what all of them have of Glint: the conversation with it, the pages
//! that it draws for them, and what they can ask it for. It is to a program what Glint's module `glint` is to a plugin that
//! is a script (`crates/glint-core/plugin-sdk`), and both do the same in the same way.
//!
//! A program says what it is with [`serve::Plugin`] and gives that to [`start::run`]:
//!
//! ```no_run
//! use glint_plugin::page::ui;
//! use glint_plugin::serve::Plugin;
//!
//! fn main() -> std::process::ExitCode {
//!     let plugin = Plugin::default().command("count", |call| async move {
//!         let size = call.item()?.bytes().await?.len();
//!         let text = format!("{size} bytes");
//!         Ok(ui::view(move || ui::page("Count", vec![ui::plain(&text)])))
//!     });
//!     glint_plugin::start::run(plugin)
//! }
//! ```
//!
//! A program runs as the person does, and nothing shuts it in. So it does by itself only what it calculates: whatever it
//! reads, writes or starts goes through Glint, which looks at the rights that the plugin has (`may` in `plugin.json`).

#![deny(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(
    any(test, feature = "test-support"),
    allow(clippy::missing_panics_doc, reason = "a test panics when it fails")
)]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint says so or the person stops it: `fault::Fault`"
)]

pub mod agents;
mod alloc;
mod dates;
pub mod fault;
pub mod files;
pub mod format;
pub mod js;
pub mod known;
pub mod letters;
mod listing;
pub mod looks;
pub mod math;
pub mod net;
pub mod now;
pub mod page;
pub mod picture;
pub mod plan;
pub mod programs;
pub mod run;
pub mod schema;
pub mod serve;
pub mod sides;
pub mod start;
pub mod store;
pub mod talk;
#[cfg(any(test, feature = "test-support"))]
pub mod test;
#[cfg(test)]
mod tests;
pub mod threads;
pub mod unpack;
pub mod url;
pub mod wire;
pub mod words;
