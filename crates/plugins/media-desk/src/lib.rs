//! Media Desk: cuts, shrinks, converts and joins videos and sound, and says what is in them.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-media-desk.exe`), which Glint starts once it
//! has checked their signature. All that has to do with pictures and sounds is done by the ffmpeg of the person: [`clip`]
//! asks it what is in a file, [`making`] is what it is told for a new one, and [`pages`] is what the person sees.
//!
//! It was a script before: Media Desk 1.3.1, the TypeScript at the tag `media-desk-1.3.1` of glint-plugins. The walks in
//! `gold` are what that showed of made-up videos, and what it told ffmpeg for them.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "a command fails when ffmpeg isn't there or the person stops it, and the page says so"
)]

pub mod clip;
pub mod containers;
pub mod encoders;
pub mod ffmpeg;
pub mod filters;
pub mod keys;
pub mod making;
pub mod names;
pub mod pages;
pub mod sounds;
pub mod tags;
pub mod waves;
pub mod words;

#[cfg(test)]
mod made;
#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;
use pages::{about, convert, cut, join, shrink, sound};

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("cut", cut::cut)
        .command("shrink", shrink::shrink)
        .command("convert", convert::convert)
        .command("sound", sound::sound)
        .command("join", join::join)
        .command("about", about::about)
}
