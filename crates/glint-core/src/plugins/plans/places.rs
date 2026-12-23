//! Where the items of a plan are while it is carried out. Its steps name each by the path that it had when the plan was
//! made, whatever the steps before did to it or to the folders that it is in.

use crate::plugins::files::in_lower_case;
use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The items that steps have taken elsewhere, by where each was, in lower case.
#[derive(Debug, Default)]
pub(super) struct Places(HashMap<PathBuf, Stands>);

/// Where an item is that isn't where it was.
#[derive(Debug)]
enum Stands {
    /// In the folder that was at this path, under this name.
    In(PathBuf, OsString),
    /// Nowhere.
    Gone,
}

impl Places {
    /// Where the item is that was at `path`. `None` when it is gone.
    pub(super) fn now(&self, path: &Path) -> Option<PathBuf> {
        if self.0.is_empty() {
            return Some(path.to_path_buf());
        }
        match self.0.get(&in_lower_case(path)) {
            Some(Stands::In(folder, name)) => Some(self.now(folder)?.join(name)),
            Some(Stands::Gone) => None,
            None => match (path.parent(), path.file_name()) {
                (Some(folder), Some(name)) => Some(self.now(folder)?.join(name)),
                _ => Some(path.to_path_buf()),
            },
        }
    }

    /// Whether what was at `path` is what was at `item`, or somewhere in it.
    pub(super) fn is_in(&self, path: &Path, item: &Path) -> bool {
        let item = in_lower_case(item);
        let mut at = Some(in_lower_case(path));
        while let Some(path) = at {
            if path == item {
                return true;
            }
            at = match self.0.get(&path) {
                Some(Stands::In(folder, _)) => Some(in_lower_case(folder)),
                Some(Stands::Gone) => None,
                None => path.parent().map(Path::to_path_buf),
            };
        }
        false
    }

    /// The item that was at `path` is called `name` now.
    pub(super) fn renamed(&mut self, path: &Path, name: &OsStr) {
        let folder = match self.0.remove(&in_lower_case(path)) {
            Some(Stands::In(folder, _)) => folder,
            _ => path.parent().unwrap_or(path).to_path_buf(),
        };
        self.moved(path, &folder, name);
    }

    /// The item that was at `path` is in the folder that was at `folder` now, and called `name`.
    pub(super) fn moved(&mut self, path: &Path, folder: &Path, name: &OsStr) {
        let stands = Stands::In(folder.to_path_buf(), name.to_os_string());
        self.0.insert(in_lower_case(path), stands);
    }

    /// There is no item any more that was at `path`.
    pub(super) fn gone(&mut self, path: &Path) {
        self.0.insert(in_lower_case(path), Stands::Gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_is_found_after_it_and_the_folders_around_it_went_elsewhere() {
        let mut places = Places::default();
        let now = |places: &Places, path: &str| places.now(Path::new(path)).map(|path| path.display().to_string());
        assert_eq!(now(&places, r"C:\a\b\c.txt").as_deref(), Some(r"C:\a\b\c.txt"));
        places.renamed(Path::new(r"C:\a\b"), OsStr::new("B 2"));
        assert_eq!(now(&places, r"C:\A\b\c.txt").as_deref(), Some(r"C:\a\B 2\c.txt"));
        // It leaves the folder before that goes elsewhere itself.
        places.moved(
            Path::new(r"C:\a\b\c.txt"),
            Path::new(r"C:\new"),
            OsStr::new("c (2).txt"),
        );
        places.moved(Path::new(r"C:\a\b"), Path::new(r"D:\"), OsStr::new("B 2"));
        assert_eq!(now(&places, r"C:\a\b\c.txt").as_deref(), Some(r"C:\new\c (2).txt"));
        assert_eq!(now(&places, r"C:\a\b\d.txt").as_deref(), Some(r"D:\B 2\d.txt"));
        places.renamed(Path::new(r"C:\a\b\c.txt"), OsStr::new("c.txt"));
        places.renamed(Path::new(r"C:\new"), OsStr::new("old"));
        assert_eq!(now(&places, r"C:\a\b\c.txt").as_deref(), Some(r"C:\old\c.txt"));
        places.gone(Path::new(r"C:\new"));
        assert_eq!(now(&places, r"C:\a\b\c.txt"), None);
        assert_eq!(now(&places, r"C:\a").as_deref(), Some(r"C:\a"));
    }

    #[test]
    fn what_is_in_a_folder_is_known_wherever_that_is() {
        let mut places = Places::default();
        let is_in = |places: &Places, path: &str, item: &str| places.is_in(Path::new(path), Path::new(item));
        assert!(is_in(&places, r"C:\a\b", r"c:\A") && is_in(&places, r"C:\a", r"C:\a"));
        assert!(!is_in(&places, r"C:\ab", r"C:\a") && !is_in(&places, r"C:\a", r"C:\a\b"));
        places.moved(Path::new(r"C:\x"), Path::new(r"C:\a\b"), OsStr::new("x"));
        assert!(is_in(&places, r"C:\x\y", r"C:\a"));
        places.moved(Path::new(r"C:\a\b"), Path::new(r"C:\"), OsStr::new("b"));
        assert!(!is_in(&places, r"C:\x\y", r"C:\a"));
    }
}
