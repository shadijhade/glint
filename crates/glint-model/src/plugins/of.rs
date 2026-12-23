//! What a plugin adds, named by a text.

use crate::paths::{self, PLUGIN};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

/// Something that a plugin adds: the plugin, and what its `plugin.json` calls the thing, as in `plugin:git/Branches`.
/// Whether it is a page, a column of the file list or a view of files is told by where it stands. Whether there is such a
/// plugin isn't looked at.
///
/// It is copied as what Glint has itself is, because each text that names one is kept once for as long as Glint runs. There
/// are few: they come from the plugins, and from what was saved while a plugin was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct OfPlugin(&'static str);

impl OfPlugin {
    /// What the plugin `id` calls `label`. `None` when either is empty.
    #[must_use]
    pub fn new(id: &str, label: &str) -> Option<Self> {
        Self::named(&format!("{PLUGIN}{id}/{label}"))
    }

    /// What `text` names ([`paths::plugin_place`]).
    #[must_use]
    pub fn named(text: &str) -> Option<Self> {
        static NAMES: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());
        let (id, label) = paths::plugin_place(text)?;
        let text = format!("{PLUGIN}{id}/{label}");
        let mut names = NAMES.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(name) = names.get(text.as_str()) {
            return Some(Self(name));
        }
        let name: &'static str = Box::leak(text.into_boxed_str());
        names.insert(name);
        Some(Self(name))
    }

    /// The text that names it.
    #[must_use]
    pub const fn text(self) -> &'static str {
        self.0
    }

    /// The plugin's id.
    #[must_use]
    pub fn plugin(self) -> &'static str {
        paths::plugin_place(self.0).map_or("", |(id, _)| id)
    }

    /// What the plugin's `plugin.json` calls it.
    #[must_use]
    pub fn label(self) -> &'static str {
        paths::plugin_place(self.0).map_or("", |(_, label)| label)
    }
}

impl Serialize for OfPlugin {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.0)
    }
}

impl<'de> Deserialize<'de> for OfPlugin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::named(&text).ok_or_else(|| serde::de::Error::custom("nothing of a plugin's is called that"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_plugin_adds_is_named_by_a_text() {
        let commits = OfPlugin::new("git", "Last commit/All").expect("neither is empty");
        assert_eq!(commits.text(), "plugin:git/Last commit/All");
        assert_eq!((commits.plugin(), commits.label()), ("git", "Last commit/All"));
        assert_eq!(OfPlugin::named("PLUGIN:git/Last commit/All"), Some(commits));
        assert_ne!(OfPlugin::new("git", "Last commit"), Some(commits));
        assert!(OfPlugin::new("", "A").is_none() && OfPlugin::new("a", "").is_none());
        let saved = serde_json::to_string(&commits).expect("it is a text");
        assert_eq!(saved, r#""plugin:git/Last commit/All""#);
        assert_eq!(serde_json::from_str::<OfPlugin>(&saved).ok(), Some(commits));
        assert!(serde_json::from_str::<OfPlugin>(r#""size""#).is_err());
    }
}
