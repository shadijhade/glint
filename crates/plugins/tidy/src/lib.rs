//! Tidy: puts messy folders in order by recipes, by rules of the person's own and with their agent.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-tidy.exe`), which Glint starts once it has
//! checked their signature. Whatever it wants to move, rename or recycle, Glint shows to the person first, and Ctrl+Z takes it
//! back.
//!
//! It was a script before: Tidy 1.0.0, the TypeScript at the tag `tidy-1.0.0` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint can't do it or the person stops it"
)]

pub mod engine;
pub mod pages;
pub mod patterns;
pub mod words;

#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;

/// The plugin: what each of the functions does that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("tidy", pages::workbench::tidy)
        .command("springClean", pages::workbench::spring_clean)
        .place("desk", pages::desk::desk)
        .marks("deskMarks", pages::marks::marks)
        .search("desks", pages::search::find)
}
