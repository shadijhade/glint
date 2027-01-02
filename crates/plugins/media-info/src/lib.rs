//! Media Info: what videos and sound say of themselves, in the preview, in columns and on badges, and pages that compare, check
//! and organize them by that.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-media-info.exe`), which Glint starts once it has
//! checked their signature. All of it is read here, from the bytes that say it: no other program is asked.
//!
//! It was a script before: Media Info 1.0.0, the TypeScript at the tag `media-info-1.0.0` of glint-plugins.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever reads a file fails when that can't be read or the person stops it"
)]

pub mod columns;
pub mod compare;
pub mod compat;
pub mod facts;
pub mod marks;
pub mod media;
pub mod names;
pub mod organize;
pub mod pages;
pub mod reports;
pub mod words;

#[cfg(test)]
mod tests;

use columns::{COLUMNS, Known};
use glint_plugin::does;
use glint_plugin::files::Item;
use glint_plugin::serve::{Plugin, Stay};
use pages::workbench::{self, Session};
use pages::{compare as comparison, compat as check, export, inspect, organize as order, preview};
use std::rc::Rc;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let (known, session) = (Rc::new(Known::default()), Session::default());
    let plugin = Plugin::default()
        .speaks(words::LANGUAGES)
        .preview("info", preview::preview)
        .marks_in_parts("badges", marks::marks)
        .command("inspect", inspect::show)
        .command("compare", comparison::show)
        .command("compat", check::show)
        .command("organize", order::show)
        .command("exportReport", export::show)
        .place(
            "workbench",
            does!([session] | stay: Stay | { Ok(workbench::show(session, stay)) }),
        );
    COLUMNS.into_iter().fold(plugin, |plugin, (name, column)| {
        let value = does!([known] | item: Item | {
            let report = known.of(&item).await;
            Ok(report.and_then(|report| column(&report)).unwrap_or_default())
        });
        plugin.column(name, value)
    })
}
