//! Data Peek, which looks into files with tables: CSV, TSV, JSON, `SQLite`, Parquet and Arrow. It shows their first rows
//! and what their columns have, answers questions about them in SQL, and writes them as other files.
//!
//! It is a plugin of Glint's own makers, and its code is this program (`glint-data-peek.exe`), which Glint starts once it
//! has checked their signature. [`readers`] makes tables ([`data`]) of a file, [`sql`] answers
//! questions about them, and [`pages`] shows what comes of both.
//!
//! It was a script before: Data Peek 1.2.1, the TypeScript at the tag `data-peek-1.2.1` of glint-plugins. The lists in
//! `gold` are what that made of the files that the tests have.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![recursion_limit = "256"]
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]
#![expect(
    clippy::missing_errors_doc,
    reason = "whatever reads a file fails when it is broken or the person stops it: `fault::Fault`"
)]

pub mod data;
pub mod pages;
pub mod readers;
pub mod sql;
pub mod unpack;
pub mod words;

#[cfg(test)]
mod made;

use glint_plugin::serve::Plugin;
use pages::{ask, columns, convert, tables};

/// What the plugin is: the functions that its `plugin.json` names.
#[must_use]
pub fn plugin() -> Plugin {
    Plugin::default()
        .speaks(words::LANGUAGES)
        .command("ask", ask::ask)
        .command("convert", convert::convert)
        .preview("tables", tables::tables)
        .preview("columns", columns::columns)
}
