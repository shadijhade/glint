//! PDF Desk: joins, sorts, turns and splits PDFs, makes them smaller, makes them of pictures, and changes title and author.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-pdf-desk.exe`), which Glint starts once it has
//! checked their signature. It reads and writes PDFs itself. Only what has to do with pixels is Glint's: the pictures of the pages,
//! and those that are made smaller.
//!
//! It was a script before: PDF Desk 1.2.1, the TypeScript at the tag `pdf-desk-1.2.1` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever reads a file fails when that can't be read or the person stops it"
)]

pub mod bytes;
pub mod pages;
pub mod pdf;
pub mod picture;
#[cfg(test)]
mod tests;
pub mod words;

use glint_plugin::serve::Plugin;

/// The plugin: what each of the functions does that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("arrange", pages::arrange::arrange)
        .command("split", pages::split::split)
        .command("pictures", pages::pictures::pictures)
        .command("smaller", pages::smaller::smaller)
        .command("about", pages::about::about)
}
