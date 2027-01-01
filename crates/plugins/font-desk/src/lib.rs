//! Font Desk, which shows fonts: thumbnails and columns in the lists of files, a preview with the person's own text, all
//! glyphs of a font and what it says of itself, many of them side by side, and folders in which they are sorted.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-font-desk.exe`), which Glint starts once it has
//! checked their signature. [`font`] reads fonts and draws them, and [`pages`] is what the person sees.
//!
//! It was a script before: Font Desk 1.0.0, the TypeScript at the tag `font-desk-1.0.0` of glint-plugins. The lists in `gold`
//! are what that made of the fonts that the tests make up.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever asks Glint for something fails when Glint says so or the person stops it: `fault::Fault`"
)]

pub mod font;
#[cfg(test)]
mod made;
pub mod pages;
pub mod words;

use glint_plugin::does;
use glint_plugin::serve::Plugin;
use pages::kept::Keeps;
use pages::{compare, desk, files, organize, preview};
use std::rc::Rc;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    let (keeps, known) = (Rc::new(Keeps::default()), Rc::new(files::Known::default()));
    let column = |of: fn(&font::facts::Facts) -> glint_plugin::page::Cell| {
        let known = Rc::clone(&known);
        move |item| {
            let known = Rc::clone(&known);
            async move { files::column(&known, &item, of).await }
        }
    };
    Plugin::default()
        .speaks(words::LANGUAGES)
        .preview("preview", does!([keeps] | look | { preview::font(look, keeps).await }))
        .thumbnail("thumbnail", |item, _| async move { files::thumbnail(&item).await })
        .column("family", column(|facts| (&facts.family).into()))
        .column("style", column(|facts| (&facts.style).into()))
        .column("weight", column(|facts| facts.weight.into()))
        .column("glyphs", column(|facts| facts.glyphs.into()))
        .column("license", column(|facts| facts.license.name().into()))
        .column("variable", column(|facts| facts.is_variable().into()))
        .marks(
            "badges",
            does!([known] | folder | { files::marks(&known, &folder).await }),
        )
        .command("compare", compare::fonts)
        .command("poster", compare::poster)
        .command("audit", organize::audit)
        .command("organize", organize::fonts)
        .place("desk", desk::place)
        .search("fonts", |text| async move { desk::search(&text).await })
}
