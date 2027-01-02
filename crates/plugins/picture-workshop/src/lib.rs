//! Picture Workshop: resizes, converts, shrinks and marks pictures, one or hundreds at once, and makes icons and contact
//! sheets.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-picture-workshop.exe`), which Glint starts once
//! it has checked their signature. Glint reads, changes and writes the pictures. Here is what is to be done with them.
//!
//! It was a script before: Picture Workshop 1.2.3, the TypeScript at the tag `picture-workshop-1.2.3` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint can't do it or the person stops it"
)]

pub mod making;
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
        .command("resize", pages::resize::resize)
        .command("shrink", pages::shrink::shrink)
        .command("icons", pages::icons::icons)
        .command("sheet", pages::sheet::sheet)
        .command("mark", pages::mark::mark)
}
