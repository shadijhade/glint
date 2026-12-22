//! The state file on disk: where it is, loading it, and writing it atomically.

use super::error::{SaveError, WriteError};
use glint_core::fsx::{Unreported, unreported};
use glint_core::portable;
use glint_model::store::{AppState, Travel, parse_persisted_at, persisted_json};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// The saved state's file name, in the app data folder.
pub(super) const STATE_FILE: &str = "state.json";

/// Where the state is saved: `%APPDATA%\com.shado.shadui-ripgrep\state.json`, or `data\state.json` beside a portable
/// copy's program.
#[must_use]
pub fn state_path() -> Option<PathBuf> {
    glint_core::host::PathResolver
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(STATE_FILE))
}

/// What loading found.
#[derive(Debug)]
pub struct Loaded {
    /// The saved state, or what a first start has.
    pub state: AppState,
    /// How the state is saved again, in a portable copy ([`StateFile`]).
    pub travel: Option<Travel>,
    /// Set when the file was not a saved state: where it was moved to.
    pub set_aside: Option<PathBuf>,
    /// The file is there but couldn't be read, or wasn't a saved state and couldn't be moved aside: this
    /// run must not save over it (the defaults it started with would replace what the person had).
    pub keep_file: bool,
}

impl Loaded {
    /// The saved `state`, which a portable copy saves again as `travel` says.
    fn saved((state, travel): (AppState, Travel)) -> Self {
        Self {
            state,
            travel: portable::is_portable().then_some(travel),
            set_aside: None,
            keep_file: false,
        }
    }

    /// No saved state: what a first start has. `keep_file` when there is a file all the same.
    fn first(keep_file: bool) -> Self {
        let state = AppState {
            settings: super::first_settings(),
            ..AppState::default()
        };
        Self {
            keep_file,
            ..Self::saved((state, Travel::new(portable::anchors())))
        }
    }

    /// No saved state, as reading the file failed.
    fn unread(error: &std::io::Error) -> Self {
        Self::first(error.kind() != std::io::ErrorKind::NotFound)
    }
}

/// Seconds since 1970, for names.
pub(super) fn unix_secs() -> u64 {
    SystemTime::now()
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

/// The text of a state file, without the byte order mark a hand edit may have put first. None when the bytes aren't
/// UTF-8, which every saved state is, as replacement characters for them would be saved over what the file held.
fn state_text(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes)
        .ok()
        .map(|text| text.trim_start_matches('\u{feff}'))
}

/// The saved state that is in a file as `bytes`, with its paths as this PC has them. None when it isn't one.
pub(super) fn parse(bytes: &[u8]) -> Option<(AppState, Travel)> {
    parse_persisted_at(state_text(bytes)?, portable::anchors())
}

/// [`load_from`] for a window that mustn't write: text that isn't a saved state gives the defaults and the
/// file stays where it is (the main window moves it aside).
#[must_use]
pub fn load_read_only(path: &Path) -> Loaded {
    match std::fs::read(path) {
        Ok(bytes) => parse(&bytes).map_or_else(|| Loaded::first(true), Loaded::saved),
        Err(error) => Loaded::unread(&error),
    }
}

/// Reads the state at `path`. Missing or unreadable (a locked file, a permission) gives the defaults and
/// leaves the file alone; a file that isn't a saved state (bytes that aren't UTF-8 included) is renamed aside
/// first.
#[must_use]
pub fn load_from(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return Loaded::unread(&error),
    };
    if let Some(state) = parse(&bytes) {
        return Loaded::saved(state);
    }
    let aside = set_aside(path);
    Loaded {
        set_aside: aside.clone(),
        ..Loaded::first(aside.is_none())
    }
}

/// The name of the temp file [`write_atomic`] writes beside `path` before renaming it over `path`.
pub(super) fn scratch_name(path: &Path) -> OsString {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    name
}

/// Whether `file` is a temp file [`write_atomic`] writes for the file `name`, by some process ([`scratch_name`]).
pub(super) fn is_scratch_of(name: &OsStr, file: &OsStr) -> bool {
    file.as_encoded_bytes()
        .strip_prefix(name.as_encoded_bytes())
        .and_then(|rest| rest.strip_prefix(b"."))
        .and_then(|rest| rest.strip_suffix(b".tmp"))
        .is_some_and(|pid| !pid.is_empty() && pid.iter().all(u8::is_ascii_digit))
}

/// A temp file beside the state that is older than this was left by a process that ended mid-write: a write's own
/// lasts a few seconds at most.
const STRAY_AFTER: Duration = Duration::from_secs(60);

/// Removes the temp files that writes of `path` left beside it when their process ended mid-write. One less than a
/// minute old may be another copy's write in progress, and stays.
pub fn sweep_scratch(path: &Path) {
    if let (Some(dir), Some(name)) = (path.parent(), path.file_name()) {
        // A folder that isn't there yet holds nothing to sweep.
        unreported(sweep_in(dir, name), Unreported::Scratch);
    }
}

/// [`sweep_scratch`] in `dir`, for the file `name`.
///
/// # Errors
///
/// When `dir` can't be listed. A file that can't be removed stays, for the next start.
fn sweep_in(dir: &Path, name: &OsStr) -> std::io::Result<()> {
    let now = SystemTime::now();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !is_scratch_of(name, &entry.file_name()) {
            continue;
        }
        // One whose date can't be read, or is ahead of the clock, is taken for a write in progress.
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| now.duration_since(at).ok());
        if age.is_some_and(|age| age > STRAY_AFTER) {
            unreported(std::fs::remove_file(entry.path()), Unreported::Scratch);
        }
    }
    Ok(())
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

/// The file the state is saved in, and how it is written there.
#[derive(Debug)]
pub struct StateFile {
    /// Where the file is.
    pub path: PathBuf,
    /// How a portable copy writes its paths, so that the next PC finds them. Any other writes them as they are. The worker
    /// saves by it, and quitting does when there is none.
    travel: Option<Mutex<Travel>>,
}

impl From<PathBuf> for StateFile {
    fn from(path: PathBuf) -> Self {
        Self::new(path, None)
    }
}

impl StateFile {
    /// The file at `path`, whose paths are written as `travel` says.
    pub(super) fn new(path: PathBuf, travel: Option<Travel>) -> Self {
        Self {
            path,
            travel: travel.map(Mutex::new),
        }
    }

    /// Writes `state` in the saved shape.
    ///
    /// # Errors
    ///
    /// When `state` can't be encoded or the file can't be written: see [`write_atomic`].
    pub(super) fn save(&self, state: &AppState) -> Result<(), SaveError> {
        let json = match &self.travel {
            // After a panic half way it may have forgotten which paths are another PC's. The state is saved all the same.
            Some(travel) => travel.lock().unwrap_or_else(PoisonError::into_inner).json(state),
            None => persisted_json(state),
        };
        Ok(write_atomic(&self.path, json.map_err(SaveError::Encode)?.as_bytes())?)
    }
}
