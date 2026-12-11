//! Keeping the marks file (`updater.json`) up to date.

use super::{MarkError, Updater, locked};
use crate::kit::prelude::*;
use crate::persistence;
use std::path::Path;

impl Updater {
    /// Writes the marks now, on this thread: for what must be on disk before Glint quits.
    ///
    /// # Errors
    ///
    /// When there's no file for them, or it can't be written.
    pub(super) fn save_marks_now(&mut self) -> Result<(), MarkError> {
        let path = self.config.marks.clone().ok_or(MarkError::NoFile)?;
        let text = serde_json::to_string_pretty(&self.marks).map_err(MarkError::Encode)?;
        self.marks_saved += 1;
        let mut newest = locked(&self.marks_written);
        write_marks(&path, &text)?;
        *newest = self.marks_saved;
        Ok(())
    }

    /// Writes the marks on a background thread. The writes land in order: an earlier snapshot finishing late never
    /// replaces a later one (a greeting's and a notice's, saved a moment apart). A write that fails goes to the crash
    /// log; without a file nothing is kept, and a notice can repeat, which beats never showing it.
    pub(super) fn save_marks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.config.marks.clone() else {
            return;
        };
        let text = match serde_json::to_string_pretty(&self.marks) {
            Ok(text) => text,
            Err(error) => return note_unsaved(&MarkError::Encode(error)),
        };
        self.marks_saved += 1;
        let (saved, written) = (self.marks_saved, self.marks_written.clone());
        cx.background_spawn(async move {
            let mut newest = locked(&written);
            if saved > *newest {
                match write_marks(&path, &text) {
                    Ok(()) => *newest = saved,
                    Err(error) => note_unsaved(&error),
                }
            }
        })
        .detach();
    }
}

/// Writes the marks' `text` to `path`.
///
/// # Errors
///
/// When the file can't be written.
fn write_marks(path: &Path, text: &str) -> Result<(), MarkError> {
    persistence::write_atomic(path, text.as_bytes()).map_err(|error| MarkError::Write(error.into()))
}

/// A save of the marks that failed, kept in the crash log, as nothing else shows it.
fn note_unsaved(error: &MarkError) {
    glint_core::crash::note(format_args!("{error}"));
}
