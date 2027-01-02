//! Mail Desk: opens mail that is kept as files, saves what is attached, converts it, and names it by date and sender. It
//! shows contacts and calendars too, which come with mail.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-mail-desk.exe`), which Glint starts once it has
//! checked their signature. All of it is read here: nothing is fetched, and no other program is asked.
//!
//! It was a script before: Mail Desk 1.2.2, the TypeScript at the tag `mail-desk-1.2.2` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever reads a file fails when that can't be read or the person stops it"
)]

pub mod boxes;
pub mod bytes;
pub mod cards;
pub mod columns;
pub mod html;
pub mod mail;
pub mod outlook;
pub mod pages;
pub mod text;
pub mod words;

#[cfg(test)]
mod tests;

use glint_plugin::does;
use glint_plugin::files::Item;
use glint_plugin::serve::Plugin;
use std::rc::Rc;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let known = Rc::new(columns::Known::default());
    let plugin = Plugin::default()
        .speaks(words::LANGUAGES)
        .command("look", pages::look::look)
        .command("save", pages::save::save)
        .command("convert", pages::convert::convert)
        .command("names", pages::names::names)
        .preview("message", pages::previews::message)
        .preview("mailbox", pages::previews::mailbox)
        .preview("contacts", pages::previews::contacts)
        .preview("calendar", pages::previews::calendar);
    columns::COLUMNS.into_iter().fold(plugin, |plugin, (name, column)| {
        plugin.column(name, does!([known] | item: Item | { known.value(&item, column).await }))
    })
}
