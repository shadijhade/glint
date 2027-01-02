//! Twins: finds files that are there twice and pictures that look alike, and compares two folders.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-twins.exe`), which Glint starts once it has
//! checked their signature. Whatever it wants to recycle or copy, Glint shows to the person first, and Ctrl+Z takes it back.
//!
//! It was a script before: Twins 1.2.1, the TypeScript at the tag `twins-1.2.1` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint can't do it or the person stops it"
)]

pub mod finding;
pub mod pages;
pub mod words;

#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;

/// The plugin: what each of the functions does that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("twins", pages::twins::twins)
        .command("alike", pages::alike::alike)
        .command("compare", pages::compare::compare)
}
