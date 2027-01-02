//! What the names in a folder say about it: one with a `Cargo.toml` has a project in Rust in it.
//!
//! A sign is a name in small letters, in which a `*` stands for any text. That of a folder ends with a `\`.

use crate::{builds, kinds};
use glint_plugin::files::Item;
use std::collections::BTreeSet;
use std::sync::LazyLock;

/// That a repository begins here, for which submodules and worktrees have a file where others have a folder.
const GIT: [&str; 2] = [".git", r".git\"];

/// All signs that anybody looks for.
static ALL: LazyLock<BTreeSet<&str>> = LazyLock::new(|| kinds::signs().chain(builds::signs()).chain(GIT).collect());

/// The signs that are in a folder.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Signs(Vec<&'static str>);

impl Signs {
    /// Keeps what an `item` in the folder says about it.
    pub fn note(&mut self, item: &Item) {
        let name = item.name.to_lowercase();
        if item.is_folder {
            self.keep(&format!(r"{name}\"));
        } else {
            self.keep(&name);
            self.keep(&format!("*.{}", item.kind()));
        }
    }

    fn keep(&mut self, sign: &str) {
        if let Some(sign) = ALL.get(sign)
            && !self.has(sign)
        {
            self.0.push(sign);
        }
    }

    /// Whether this one is among them.
    #[must_use]
    pub fn has(&self, sign: &str) -> bool {
        self.0.contains(&sign)
    }

    /// Whether one of these is.
    #[must_use]
    pub fn has_any(&self, signs: &[&str]) -> bool {
        signs.iter().any(|sign| self.has(sign))
    }

    /// Whether a repository begins in the folder.
    #[must_use]
    pub fn has_git(&self) -> bool {
        self.has_any(&GIT)
    }
}
