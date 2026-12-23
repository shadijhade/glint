//! Folders for what a plugin's code needs only while it does something.

use crate::archive::Failure;
use crate::archive::extract::{Extraction, new_folder, remove_tree};
use crate::fsx::patiently;
use std::fs;
use std::path::{Path, PathBuf};

/// A folder that goes when this is dropped, with all that is in it.
#[derive(Debug)]
pub(super) struct Temporary(PathBuf);

impl Temporary {
    /// Makes one among Glint's own.
    ///
    /// # Errors
    ///
    /// When Windows can't.
    pub(super) fn new() -> Result<Self, Failure> {
        new_folder(Extraction::Plugin).map(Self)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // A program that was only just ended still has its files open. What is left goes when Glint closes.
        if patiently(|| fs::remove_dir_all(&self.0)).is_err() {
            remove_tree(&self.0);
        }
    }
}
