//! Projects: a place in the sidebar for the person's code, with what of it no server has yet, and a command that frees the space
//! which builds and packages take.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-projects.exe`), which Glint starts once it has
//! checked their signature. Glint [`scan`]s the folders for it, Git is asked about each [`repository`], and what goes to the
//! Recycle Bin is a plan that the person agrees to.
//!
//! It was a script before: Projects 1.2.1, the TypeScript at the tag `projects-1.2.1` of glint-plugins. The walks in `gold` are
//! what that showed of made-up folders and repositories.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever looks at folders fails when a drive is gone or the page is closed"
)]

pub mod builds;
pub mod kinds;
pub mod pages;
pub mod paths;
pub mod projects;
pub mod repository;
pub mod scan;
pub mod search;
pub mod signs;
pub mod space;
pub mod there;
pub mod turns;
pub mod words;

#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("freeUp", pages::space::free_up)
        .search("search", search::search)
        .place("projects", pages::overview::projects)
}
