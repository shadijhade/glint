//! What a plugin's code was given, or has made: single files, and folders with all that is in them.

use super::BESIDE;
use super::paths::{in_lower_case, really_at};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Items that the code was given or has made.
#[derive(Debug, Default)]
pub(super) struct Places {
    /// Each by its path in lower case.
    pub(super) by_path: HashMap<PathBuf, Arc<Place>>,
    /// One of those in a folder, by the folder's path in lower case.
    by_folder: HashMap<PathBuf, Arc<Place>>,
}

/// One of them.
#[derive(Debug)]
pub(super) struct Place {
    /// As the code has it.
    pub(super) path: PathBuf,
    /// The same in lower case.
    lower: PathBuf,
    pub(super) is_folder: bool,
    /// Where it really is, once that was asked for and it could be opened.
    pub(super) real: OnceLock<PathBuf>,
    /// Where the folder that it is in really is, likewise.
    folder: OnceLock<PathBuf>,
}

/// From paths, and whether there is a folder at each.
impl FromIterator<(PathBuf, bool)> for Places {
    fn from_iter<T: IntoIterator<Item = (PathBuf, bool)>>(items: T) -> Self {
        let mut places = Self::default();
        places.extend(items);
        places
    }
}

impl Extend<(PathBuf, bool)> for Places {
    fn extend<T: IntoIterator<Item = (PathBuf, bool)>>(&mut self, items: T) {
        for (path, is_folder) in items {
            self.add(Place::new(path, is_folder));
        }
    }
}

impl Places {
    pub(super) fn add(&mut self, place: Place) {
        let place = Arc::new(place);
        if let Some(folder) = place.lower.parent() {
            self.by_folder.insert(folder.to_path_buf(), place.clone());
        }
        self.by_path.insert(place.lower.clone(), place);
    }

    /// Those that the item at `lower`, a path in lower case, is or may lie in.
    pub(super) fn around(&self, lower: &Path) -> impl Iterator<Item = Arc<Place>> {
        lower.ancestors().filter_map(|path| self.by_path.get(path).cloned())
    }

    /// One of those in each folder that the item at `lower` is, or lies [near](Place::is_near) in.
    pub(super) fn beside(&self, lower: &Path) -> impl Iterator<Item = Arc<Place>> {
        let folders = lower.ancestors().take(BESIDE + 1);
        folders.filter_map(|folder| self.by_folder.get(folder).cloned())
    }
}

impl Place {
    pub(super) fn new(path: PathBuf, is_folder: bool) -> Self {
        Self {
            lower: in_lower_case(&path),
            path,
            is_folder,
            real: OnceLock::new(),
            folder: OnceLock::new(),
        }
    }

    /// Whether the item at `lower`, a path in lower case, is this one or lies in it, and does so where it `really` is, if
    /// that is known. Something can be put `into` a folder alone.
    pub(super) fn has(&self, lower: &Path, really: Option<&Path>, into: bool) -> bool {
        let has = |path: &Path, place: &Path| {
            if self.is_folder {
                path.starts_with(place)
            } else {
                !into && path == place
            }
        };
        let real = || known(&self.real, || really_at(&self.path));
        has(lower, &self.lower) && really.is_none_or(|really| real().is_some_and(|real| has(really, real)))
    }

    /// Whether the folder at `lower` is the one that this is in, likewise.
    pub(super) fn is_in(&self, lower: &Path, really: Option<&Path>) -> bool {
        self.lower.parent() == Some(lower) && really.is_none_or(|really| self.real_folder() == Some(really))
    }

    /// Whether the item at `lower` lies beside this one, likewise: in the same folder, or in a folder there. The folder
    /// that they are in counts too.
    pub(super) fn is_near(&self, lower: &Path, really: Option<&Path>) -> bool {
        let is_near = |path: &Path, folder: Option<&Path>| {
            let inside = folder.and_then(|folder| path.strip_prefix(folder).ok());
            inside.is_some_and(|inside| inside.iter().count() <= BESIDE)
        };
        is_near(lower, self.lower.parent()) && really.is_none_or(|really| is_near(really, self.real_folder()))
    }

    /// Where the folder that this is in really is.
    fn real_folder(&self) -> Option<&Path> {
        known(&self.folder, || self.path.parent().and_then(really_at))
    }
}

/// What is kept in `place`, or what `find` finds, which is kept from now on. A drive that isn't there now can be later.
fn known(place: &OnceLock<PathBuf>, find: impl FnOnce() -> Option<PathBuf>) -> Option<&Path> {
    if place.get().is_none() {
        // Another thread can have found it meanwhile.
        let _ = place.set(find()?);
    }
    place.get().map(PathBuf::as_path)
}
