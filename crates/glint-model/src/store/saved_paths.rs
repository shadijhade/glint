//! The settings' paths of files and folders that aren't places, written and read as [`path_json`] does, for the
//! fields that `Settings` writes and `lenient_deserialize!` reads one by one.

use crate::path_json;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// A path as [`path_json`] writes it.
pub(super) struct PathOut<'a>(pub(super) &'a Path);

impl Serialize for PathOut<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        path_json::serialize(self.0, serializer)
    }
}

/// A list of paths, each as [`path_json`] writes it.
pub(super) struct PathsOut<'a>(pub(super) &'a [PathBuf]);

impl Serialize for PathsOut<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.0.iter().map(|path| PathOut(path)))
    }
}

/// A list of paths, each in either form [`path_json`] writes.
///
/// # Errors
///
/// When the value isn't a list, or one of its items is neither form of a path.
pub(super) fn read_paths(value: Value) -> Result<Vec<PathBuf>, serde_json::Error> {
    Vec::<Value>::deserialize(value)?
        .into_iter()
        .map(path_json::deserialize)
        .collect()
}
