//! The signs that plugins can name for their commands, places, buttons, tabs and menus: the module's `signs.json`, which
//! `scripts/signs.mjs` writes.

use super::engine::text_of;
use serde::Deserialize;
use std::collections::HashMap;

/// The names of Lucide's icons.
#[derive(Debug, Default, Deserialize)]
pub struct Signs {
    /// Those of today, each with the words that people find it by.
    pub names: HashMap<String, Vec<String>>,
    /// What some of them were called before, each with its name of today.
    pub before: HashMap<String, String>,
}

/// Reads the names. It takes a moment, so whoever needs them more than once keeps them.
#[must_use]
pub fn signs() -> Signs {
    serde_json::from_str(text_of("signs.json")).unwrap_or_default()
}
