//! The plugins that draw thumbnails, and the files that each of them has the word on.

use crate::plugins::Known;
use glint_core::plugins::{Error, Stopped};
use glint_model::plugins::Version;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::Path;

/// After how many files in a row that it gave no answer for a plugin isn't asked any more. Each of them can take as long as
/// the code of a plugin may.
const MOST_FAILURES: u8 = 3;

/// The extension of the file at `path`, as it is written there.
pub(super) fn extension_of(path: &str) -> &str {
    let extension = Path::new(path).extension().and_then(OsStr::to_str);
    extension.unwrap_or_default()
}

/// Which plugin draws the files of which type.
#[derive(Default)]
pub(super) struct Drawers {
    /// By the files' extension, in lower case.
    each: HashMap<String, Drawer>,
    /// How many times in a row a plugin gave no answer, by its id.
    failures: HashMap<String, u8>,
}

/// A plugin that has the word on a type of files.
#[derive(PartialEq, Eq)]
struct Drawer {
    id: String,
    /// Another one can draw them in another way.
    version: Option<Version>,
}

impl Drawers {
    /// Those among the `known` plugins. The first by name that is for a type has the word on it.
    pub(super) fn of(known: &Known) -> Self {
        let mut each = HashMap::new();
        for plugin in known.plugins().iter().filter(|plugin| known.may_run(plugin)) {
            for extension in plugin.thumbnails.iter().flat_map(|thumbnails| &thumbnails.types) {
                each.entry(extension.clone()).or_insert_with(|| Drawer {
                    id: plugin.id.clone(),
                    version: plugin.about.version,
                });
            }
        }
        let failures = HashMap::new();
        Self { each, failures }
    }

    /// The id of the plugin that draws the file at `path`, if there is one that still answers.
    pub(super) fn of_file(&self, path: &str) -> Option<&str> {
        if self.each.is_empty() {
            return None;
        }
        let drawer = self.each.get(&extension_of(path).to_lowercase())?;
        let failures = self.failures.get(&drawer.id).copied().unwrap_or_default();
        (failures < MOST_FAILURES).then_some(&drawer.id)
    }

    /// The types on which the plugin called `id` has the word.
    pub(super) fn types_of(&self, id: &str) -> HashSet<String> {
        let its = self.each.iter().filter(|(_, drawer)| drawer.id == id);
        its.map(|(extension, _)| extension.clone()).collect()
    }

    /// The types on which another one has it than `before`, or none any more.
    pub(super) fn others_than(&self, before: &Self) -> HashSet<String> {
        let all = self.each.keys().chain(before.each.keys());
        let others = all.filter(|extension| self.each.get(*extension) != before.each.get(*extension));
        others.cloned().collect()
    }

    /// The plugin called `id` has answered, or didn't because of this `error`. Whether that was once too often.
    pub(super) fn has_answered(&mut self, id: &str, error: Option<&Error>) -> bool {
        match error {
            // What is wrong with one file, or in the code, was said at once.
            None | Some(Error::Stopped(Stopped::Said(_) | Stopped::Broken(_) | Stopped::BrokenAt(..))) => {
                self.failures.remove(id);
                false
            }
            Some(_) => {
                let failures = self.failures.entry(id.to_owned()).or_default();
                *failures = failures.saturating_add(1);
                *failures == MOST_FAILURES
            }
        }
    }

    /// Those that failed too often are asked again.
    pub(super) fn begin_anew(&mut self) {
        self.failures.clear();
    }
}
