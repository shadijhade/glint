//! The state file on disk: where it is, loading it, and writing it atomically.

use super::error::{SaveError, WriteError};
use glint_core::fsx::{Unreported, unreported};
use glint_model::store::{AppState, load_persisted, persisted_json};
use serde_json::Value;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The saved state's file name, in the app data folder.
pub(super) const STATE_FILE: &str = "state.json";

/// Where the state is saved: `%APPDATA%\com.shado.shadui-ripgrep\state.json`.
#[must_use]
pub fn state_path() -> Option<PathBuf> {
    glint_core::host::PathResolver
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(STATE_FILE))
}

/// What loading found.
#[derive(Debug, Default)]
pub struct Loaded {
    /// The saved state, or the defaults.
    pub state: AppState,
    /// Set when the file was not a saved state: where it was moved to.
    pub set_aside: Option<PathBuf>,
    /// The file is there but couldn't be read, or wasn't a saved state and couldn't be moved aside: this
    /// run must not save over it (the defaults it started with would replace what the person had).
    pub keep_file: bool,
}

/// Whether `text` is a saved state: `{"state": {...}, "version": 0}`.
pub(super) fn is_saved_state(text: &str) -> bool {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => {
            map.get("state").is_some_and(Value::is_object)
                && map.get("version").and_then(Value::as_i64) == Some(glint_model::store::PERSIST_VERSION)
        }
        _ => false,
    }
}

/// The state in `text`, if it is a saved state. One parse into the state itself for a file this app wrote; only
/// text that parse refused is looked at again, by [`is_saved_state`], which can still call it a saved state (one
/// whose state has a part that doesn't fit: the defaults then, and the file stays).
pub(super) fn saved_state(text: &str) -> Option<AppState> {
    glint_model::store::parse_persisted(text).or_else(|| is_saved_state(text).then(|| load_persisted(text)))
}

/// Seconds since 1970, for names.
pub(super) fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Moves a file that isn't a saved state out of the way, keeping it. Returns where it went.
pub(super) fn set_aside(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let stem = path.file_stem()?;
    let stamp = unix_secs();
    for n in 0..100u32 {
        let mut name = stem.to_os_string();
        if n == 0 {
            name.push(format!(".corrupt-{stamp}.json"));
        } else {
            name.push(format!(".corrupt-{stamp}-{n}.json"));
        }
        let target = dir.join(name);
        if target.exists() {
            continue;
        }
        return std::fs::rename(path, &target).ok().map(|()| target);
    }
    None
}

/// [`load_from`] for a window that mustn't write: text that isn't a saved state gives the defaults and the
/// file stays where it is (the main window moves it aside).
#[must_use]
pub fn load_read_only(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Loaded {
                keep_file: error.kind() != std::io::ErrorKind::NotFound,
                ..Loaded::default()
            };
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match saved_state(text) {
        Some(state) => Loaded {
            state,
            ..Loaded::default()
        },
        None => Loaded {
            keep_file: true,
            ..Loaded::default()
        },
    }
}

/// Reads the state at `path`. Missing or unreadable (a locked file, a permission) gives the defaults and
/// leaves the file alone; text that isn't a saved state is renamed aside first.
#[must_use]
pub fn load_from(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Loaded {
                keep_file: error.kind() != std::io::ErrorKind::NotFound,
                ..Loaded::default()
            };
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    if let Some(state) = saved_state(text) {
        return Loaded {
            state,
            set_aside: None,
            keep_file: false,
        };
    }
    let aside = set_aside(path);
    Loaded {
        state: AppState::default(),
        keep_file: aside.is_none(),
        set_aside: aside,
    }
}

/// The name of the temp file [`write_atomic`] writes beside `path` before renaming it over `path`.
pub(super) fn scratch_name(path: &Path) -> OsString {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    name
}

/// Writes `bytes` to `path` so a reader sees the old file or the new one, never half of it: a temp file in
/// the same folder, flushed to disk, then renamed over. Tries a few times, since a virus scanner or an
/// indexer may hold the target for a moment.
///
/// # Errors
///
/// When `path` has no folder, the folder can't be made, or the file can't be written, flushed or renamed into place
/// after a few tries.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), WriteError> {
    use std::io::Write;
    let dir = path.parent().ok_or(WriteError::NoFolder)?;
    std::fs::create_dir_all(dir).map_err(|source| WriteError::MakeFolder {
        folder: dir.to_path_buf(),
        source,
    })?;
    let temp = dir.join(scratch_name(path));
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    };
    if let Err(source) = write() {
        unreported(std::fs::remove_file(&temp), Unreported::Scratch);
        return Err(WriteError::Write { temp, source });
    }
    let mut attempt = 0u64;
    let source = loop {
        match std::fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) if attempt == 4 => break e,
            Err(_) => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(20 * attempt));
            }
        }
    };
    unreported(std::fs::remove_file(&temp), Unreported::Scratch);
    Err(WriteError::Replace {
        path: path.to_path_buf(),
        source,
    })
}

/// Writes `state` to `path` in the saved shape.
///
/// # Errors
///
/// When `state` can't be encoded or the file can't be written: see [`write_atomic`].
pub(super) fn save_to(path: &Path, state: &AppState) -> Result<(), SaveError> {
    let json = persisted_json(state).map_err(SaveError::Encode)?;
    Ok(write_atomic(path, json.as_bytes())?)
}
