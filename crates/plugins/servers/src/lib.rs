//! Servers & Buckets: a place in the sidebar with folders on servers, and a command that sends files there.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-servers.exe`), which Glint starts once it has
//! checked their signature. [`remote`] is what a server is for the [`pages`], whatever it speaks: SFTP, through the person's own
//! `ssh` ([`sftp`]), WebDAV ([`dav`]), or what Amazon and others have for their buckets ([`s3`]).
//!
//! It was a script before: Servers & Buckets 1.2.1, the TypeScript at the tag `servers-1.2.1` of glint-plugins. The walks in
//! `gold` are what that showed on made-up servers, and what it asked them for.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever is asked of a server fails when that says no or is gone, or the person stops it: `reasons::Wrong`"
)]

pub mod bytes;
pub mod connect;
pub mod dav;
pub mod leftovers;
pub mod names;
pub mod pages;
pub mod parallel;
pub mod reasons;
pub mod remote;
pub mod s3;
pub mod server;
pub mod sftp;
pub mod transfer;
pub mod web;
pub mod words;
pub mod xml;

#[cfg(test)]
mod made;
#[cfg(test)]
mod tests;

use glint_plugin::serve::Plugin;
use pages::{list, send};

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .place("servers", list::servers)
        .command("send", send::send)
}
