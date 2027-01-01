//! The Theme Studio, which makes themes for Glint: from a word, a picture or a wheel of colors, with scenes that it
//! draws, or by the person's own agent while they watch.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-theme-studio.exe`), which Glint starts
//! once it has checked their signature (`glint_core`'s `plugins/native.rs`). [`sdk`] is what it has of Glint, and
//! [`pages`] what it shows.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint says so or the person stops it: `sdk::fault::Fault`"
)]

pub mod making;
pub mod pages;
pub mod sdk;

pub use glint_plugin::does;

use glint_model::i18n::{self, Language};
use pages::of_picture::of_picture;
use pages::studio::{Covers, Over, Tab, studio};
use sdk::serve::Plugin;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .begins(|app| i18n::set_current(Language::from_code(&app.language).unwrap_or(Language::En)))
        .place("studio", |given| studio(given, None, None))
        .command("picture", |given| async move {
            let covers = given.items.first().cloned().map(|item| -> Covers {
                Box::new(|studio| {
                    Box::pin(async move {
                        let title = item.name.clone();
                        let side = of_picture(&studio, item).await?;
                        Ok(Over { title, side })
                    })
                })
            });
            studio(given, Some(Tab::Start), covers).await
        })
}
