//! Models, which shows 3D models: thumbnails and columns in the lists of files, a preview that can be turned, and pages that
//! convert them, check and repair them for a 3D printer, and save pictures of them.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-models.exe`), which Glint starts once it has
//! checked their signature. [`read`] makes a [`model`] of a file.
//!
//! It was a script before: Models 1.3.1, the TypeScript at the tag `models-1.3.1` of glint-plugins. The lists in `gold` are
//! what that made of the files that the tests have.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something, or needs much memory, fails when there is none or the person stops it: `fault::Fault`"
)]

pub mod check;
pub mod draw;
pub mod memory;
pub mod model;
pub mod ordered;
pub mod pages;
pub mod pause;
pub mod read;
pub mod words;
pub mod write;

#[cfg(test)]
mod made;
#[cfg(test)]
mod tests;

use glint_plugin::does;
use glint_plugin::serve::Plugin;
use pages::{convert, files, pictures, preview, printing};
use std::rc::Rc;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let known = Rc::new(files::Known::default());
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("convert", convert::convert)
        .command("checkForPrinting", printing::check)
        .command("savePictures", pictures::save)
        .preview("model", preview::model)
        .thumbnail("thumbnail", files::thumbnail)
        .thumbnail("sliced", files::sliced)
        .column("dimensions", does!([known] | item | { known.dimensions(item).await }))
        .column("triangles", does!([known] | item | { known.triangles(item).await }))
}
