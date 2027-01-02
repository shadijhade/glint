//! Programs: a place in the sidebar that has winget and Scoop update, install and remove what is on the PC.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-programs.exe`), which Glint starts once it has
//! checked their signature. Both managers write for a person at a [`terminal`], in the language of Windows, so what they say is
//! read as it stands: [`winget`], [`scoop`], their [`tables`] and the [`reasons`] that they give.
//!
//! It was a script before: Programs 1.2.1, the TypeScript at the tag `programs-1.2.1` of glint-plugins. The walks in `gold` are
//! what that showed of a made-up PC, and what it told winget and Scoop.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever winget or Scoop are asked for fails when they aren't here or say no, or the page is closed: `program::Wrong`"
)]

pub mod about;
pub mod lists;
pub mod pages;
pub mod picks;
pub mod program;
pub mod reasons;
pub mod scoop;
pub mod stock;
pub mod tables;
pub mod terminal;
pub mod winget;
pub mod words;
pub mod work;

#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .place("programs", pages::programs)
}
