//! What can fail when the saved state or a settings file is written or read.

use std::path::{Path, PathBuf};

/// Why [`write_atomic`](super::file::write_atomic) couldn't put a file in place.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// The path has no folder to write in.
    #[error("no folder to write in")]
    NoFolder,
    /// The folder couldn't be made.
    #[error("couldn't make {}: {source}", .folder.display())]
    MakeFolder {
        /// The folder.
        folder: PathBuf,
        /// Why, in Windows' words.
        source: std::io::Error,
    },
    /// The temp file couldn't be written or flushed.
    #[error("couldn't write {}: {source}", .temp.display())]
    Write {
        /// The temp file, beside the target.
        temp: PathBuf,
        /// Why, in Windows' words.
        source: std::io::Error,
    },
    /// The temp file couldn't be renamed over the target, after every try.
    #[error("couldn't replace {}: {source}", .path.display())]
    Replace {
        /// The target.
        path: PathBuf,
        /// Why, in Windows' words.
        source: std::io::Error,
    },
}

impl WriteError {
    /// The folder that was to be written in.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::NoFolder => None,
            Self::MakeFolder { folder, .. } => Some(folder),
            Self::Write { temp: file, .. } | Self::Replace { path: file, .. } => file.parent(),
        }
    }
}

/// Why a change to the saved state wasn't made ([`try_update_app`](super::try_update_app)). Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotChanged {
    /// There is no saved state: Glint found no app data folder to keep it in.
    #[error("there's no app data folder to keep it in")]
    NoSavedState,
    /// This is a secondary window, and the change was to what the main window keeps for every window: the settings
    /// as a whole, the pinned folders and their names, the saved searches, connections and workspaces, the search
    /// history, the recent tags or the notices shown. Those are changed in the main window.
    #[error("the main window keeps it")]
    SecondaryWindow,
}

/// Why the saved state couldn't be written (`save_to`).
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The state couldn't be turned into JSON.
    #[error("couldn't encode the state: {0}")]
    Encode(serde_json::Error),
    /// The file couldn't be written.
    #[error(transparent)]
    Write(#[from] WriteError),
    /// The thread that writes the state as it changes couldn't start: it is written only when Glint quits.
    #[error("couldn't start saving them as they change ({0}), so they will be saved when Glint quits")]
    NoWorker(std::io::Error),
}

/// Why a settings file couldn't be turned into JSON ([`export_settings`](super::export_settings)).
#[derive(Debug, thiserror::Error)]
#[error("couldn't encode the settings file: {0}")]
pub struct ExportError(#[from] pub serde_json::Error);

/// Why a settings file couldn't be written ([`write_settings_file`](super::write_settings_file)).
#[derive(Debug, thiserror::Error)]
pub enum ExportFileError {
    /// The settings couldn't be encoded.
    #[error(transparent)]
    Encode(#[from] ExportError),
    /// The file couldn't be written.
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// Why settings couldn't be compared or laid over others option by option, as the JSON they are saved as: a secondary
/// window's over the main window's. Said in the log only.
#[derive(Debug, thiserror::Error)]
pub(crate) enum SettingsPartError {
    /// Glint's settings couldn't be turned into JSON.
    #[error("couldn't encode the settings: {0}")]
    Encode(#[source] serde_json::Error),
    /// Glint's settings were turned into JSON that isn't an object.
    #[error("the settings aren't a JSON object")]
    NotObject,
    /// The settings with others' options laid over them couldn't be read back.
    #[error("couldn't read the settings back: {0}")]
    Decode(#[source] serde_json::Error),
}

/// Why a text isn't a settings file Glint can take ([`SettingsFile::parse`](super::SettingsFile::parse)).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SettingsFileError {
    /// The text isn't JSON.
    #[error("That isn't a Glint settings file (it isn't JSON)")]
    NotJson,
    /// It is JSON, but another kind of file.
    #[error("That isn't a Glint settings file")]
    NotSettings,
    /// A newer Glint wrote it, or it names no version.
    #[error("It's from a newer Glint: update this one first")]
    Newer,
}

/// Why a settings file couldn't be read ([`read_settings_file`](super::read_settings_file)).
#[derive(Debug, thiserror::Error)]
pub enum ReadSettingsError {
    /// The file couldn't be looked at or read.
    #[error("couldn't read {}: {source}", .path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// Why, in Windows' words.
        source: std::io::Error,
    },
    /// The file is bigger than any settings file.
    #[error("That isn't a Glint settings file")]
    TooBig,
    /// The file isn't text.
    #[error("That isn't a Glint settings file")]
    NotText,
    /// The text isn't a settings file Glint can take.
    #[error(transparent)]
    Parse(#[from] SettingsFileError),
}
