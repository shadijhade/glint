//! Photo Facts: shows when, where and how photos were taken, takes that out, sets wrong clocks right, and names and sorts photos
//! by date.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-photo-facts.exe`), which Glint starts once it has
//! checked their signature. It reads and changes the files of cameras, phones and programs itself. The picture in them stays as
//! it is, to the last byte.
//!
//! It was a script before: Photo Facts 1.1.3, the TypeScript at the tag `photo-facts-1.1.3` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever reads a file fails when that can't be read or the person stops it"
)]

pub mod columns;
pub mod pages;
pub mod photo;
pub mod words;

#[cfg(test)]
mod tests;

use columns::{COLUMNS, Known};
use glint_plugin::does;
use glint_plugin::files::Item;
use glint_plugin::serve::Plugin;
use std::rc::Rc;

/// The plugin: what each of the functions does that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let known = Rc::new(Known::default());
    let plugin = Plugin::default()
        .speaks(words::LANGUAGES)
        .command("facts", pages::facts::facts)
        .command("takeOut", pages::take_out::take_out)
        .command("clock", pages::clock::clock)
        .command("names", pages::names::names)
        .command("folders", pages::folders::folders);
    COLUMNS.into_iter().fold(plugin, |plugin, (name, column)| {
        let value = does!([known] | item: Item | {
            let summary = known.of(&item).await;
            Ok(summary.map(|summary| column(&summary)).unwrap_or_default())
        });
        plugin.column(name, value)
    })
}
