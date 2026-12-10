use super::feed::parse_version;
use super::model::{Marks, locked, percent};
use super::signature::verify_file;
use super::source::Piece;
use crate::persistence;
use glint_core::fsx::{Unreported, unreported};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// No Glint setup program is anywhere near this big; a longer download is cut off.
const MAX_INSTALLER: u64 = 1 << 30;

/// What versions before 0.14 called the folders of their downloads in %TEMP%, which [`sweep`] still clears away.
const WORK_PREFIX: &str = "glint-update-";

/// How old such a folder is before a start removes it.
pub(super) const STALE_AFTER: Duration = Duration::from_hours(24);

/// A download broken off is picked up again for this long; an older part is removed.
const PART_KEPT: Duration = Duration::from_hours(72);

/// The record of the checked setup program waiting in the updates folder.
pub(super) const READY_FILE: &str = "ready.json";

/// Why a piece of the download couldn't go into its part file ([`Target::take`]).
#[derive(Debug, thiserror::Error)]
pub(crate) enum PartError {
    /// The download is bigger than [`MAX_INSTALLER`]; such a part isn't kept to be picked up.
    #[error("The update is bigger than any Glint installer")]
    TooBig,
    /// The updates folder couldn't be made.
    #[error("couldn't make a folder for it: {0}")]
    Folder(#[source] io::Error),
    /// The part couldn't be opened or written.
    #[error("couldn't save it: {0}")]
    Write(#[source] io::Error),
    /// The part isn't as long as the byte the download takes up from.
    #[error("couldn't take up the download where it stopped")]
    Resume,
    /// Bytes came before the piece that says where the download starts.
    #[error("the download sent bytes before it started")]
    NotStarted,
    /// A newer version took the place of the one the download is for, so it may no longer write ([`Tickets`]).
    #[error("the update it was for isn't offered any more")]
    Withdrawn,
    /// The part couldn't be flushed to disk once the download ended, so it may not hold what came.
    #[error("couldn't flush it to disk: {0}")]
    Flush(#[source] io::Error),
}

/// A file in the updates folder that couldn't be removed.
#[derive(Debug, thiserror::Error)]
#[error("couldn't remove {}: {source}", .path.display())]
pub(crate) struct RemoveError {
    path: PathBuf,
    #[source]
    source: io::Error,
}

/// Why a checked download couldn't be kept for a later start ([`keep_ready`]).
#[derive(Debug, thiserror::Error)]
pub(crate) enum KeepError {
    /// The part couldn't be renamed to the setup program's name.
    #[error("Couldn't keep the update: {0}")]
    Rename(#[source] io::Error),
    /// The record couldn't be turned into JSON.
    #[error(transparent)]
    Encode(#[from] serde_json::Error),
    /// The record couldn't be written.
    // glint-explorer doesn't export `write_atomic`'s error type, only this one that wraps it.
    #[error("Couldn't keep the update: {0}")]
    Record(#[source] persistence::SaveError),
}

/// The checked setup program waiting in the updates folder (`ready.json`), so that a later start still has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ReadyRecord {
    pub(super) version: String,
    /// Its file name in the updates folder (the name its address gives it: [`file_name`]).
    pub(super) file: String,
    pub(super) url: String,
    pub(super) signature: String,
}

/// Where one download goes: `<name>.part` in the updates folder while it comes (kept when it breaks off, to be
/// picked up from there), and how far it has come.
pub(super) struct Target {
    dir: PathBuf,
    part: PathBuf,
    file: Option<std::fs::File>,
    received: u64,
    total: Option<u64>,
    last_step: Option<u64>,
}

impl Target {
    pub(super) fn new(dir: &Path, name: &str) -> Self {
        Self {
            dir: dir.to_path_buf(),
            part: part_path(dir, name),
            file: None,
            received: 0,
            total: None,
            last_step: None,
        }
    }

    /// Applies one piece of the download to the part.
    ///
    /// # Errors
    ///
    /// When the download is too big, the folder or the part can't be made, the part isn't as long as the download takes
    /// up from, bytes arrive before it starts, or they can't be written.
    pub(super) fn take(
        &mut self,
        piece: Piece<'_>,
        progress: &async_channel::Sender<(u64, Option<u64>)>,
    ) -> Result<(), PartError> {
        match piece {
            Piece::Start { from, total } => {
                if total.is_some_and(|total| total > MAX_INSTALLER) {
                    return Err(PartError::TooBig);
                }
                std::fs::create_dir_all(&self.dir).map_err(PartError::Folder)?;
                let file = if from == 0 {
                    std::fs::File::create(&self.part)
                } else {
                    std::fs::OpenOptions::new().append(true).open(&self.part)
                }
                .map_err(PartError::Write)?;
                // Taking up from `from` needs exactly that much kept.
                if from > 0 && file.metadata().map(|meta| meta.len()).ok() != Some(from) {
                    return Err(PartError::Resume);
                }
                self.file = Some(file);
                self.received = from;
                self.total = total;
                self.report(progress);
                Ok(())
            }
            Piece::Bytes(chunk) => {
                let Some(file) = &mut self.file else {
                    return Err(PartError::NotStarted);
                };
                file.write_all(chunk).map_err(PartError::Write)?;
                self.received = self.received.saturating_add(chunk.len() as u64);
                if self.received > MAX_INSTALLER {
                    return Err(PartError::TooBig);
                }
                self.report(progress);
                Ok(())
            }
        }
    }

    /// Progress goes out when the percent changes (or about every megabyte when the size is unknown): at most a
    /// hundred redraws for the whole download.
    fn report(&mut self, progress: &async_channel::Sender<(u64, Option<u64>)>) {
        let now = self.total.map(|total| percent(self.received, total));
        let step = now.map(u64::from).or(Some(self.received >> 20));
        if step != self.last_step {
            self.last_step = step;
            // The download's channel is unbounded, so it refuses only once the model that shows the progress is gone,
            // and the download goes on without it.
            progress.try_send((self.received, self.total)).ok();
        }
    }

    /// Closes the part, flushed to disk, and says how many bytes it holds (none when the download never started).
    ///
    /// # Errors
    ///
    /// When the part can't be flushed to disk.
    pub(super) fn close(&mut self) -> Result<Option<u64>, PartError> {
        let Some(file) = self.file.take() else {
            return Ok(None);
        };
        file.sync_all().map_err(PartError::Flush)?;
        Ok(Some(self.received))
    }

    pub(super) fn part(&self) -> &Path {
        &self.part
    }
}

#[cfg(test)]
impl Target {
    /// A download that has come `received` bytes into its part through `file`, a handle the test opened.
    pub(super) fn written(dir: &Path, name: &str, file: std::fs::File, received: u64) -> Self {
        Self {
            file: Some(file),
            received,
            ..Self::new(dir, name)
        }
    }
}

/// Which download may write in the updates folder, and what the downloads taken back left there. Each download takes
/// a ticket, and the next one, or [`Tickets::void`], takes it back. A download writes its part, its checked file and
/// `ready.json` only while it holds the lock with the current ticket. What a download taken back left is removed under
/// the same lock, once, and before the next download asks for its first byte ([`Tickets::begin`]). So nothing the
/// model moved on from is picked up, and nothing the next download writes is removed.
#[derive(Clone, Default)]
pub(super) struct Tickets(Arc<Mutex<Ledger>>);

/// What [`Tickets`] keeps under its lock.
#[derive(Default)]
struct Ledger {
    /// The ticket that may write.
    current: u64,
    /// Files that downloads taken back left, to be removed.
    left: Vec<PathBuf>,
    /// Those that couldn't be removed. The next download doesn't pick up from one of them.
    stuck: Vec<PathBuf>,
}

impl Ledger {
    /// Removes the files downloads taken back left, each also after one that couldn't be removed, and keeps note of
    /// those that stay.
    fn clear(&mut self) -> Vec<RemoveError> {
        let mut stay = Vec::new();
        for path in std::mem::take(&mut self.left) {
            if let Err(error) = remove(&path) {
                self.stuck.push(path);
                stay.push(error);
            }
        }
        stay
    }
}

impl Tickets {
    /// The ticket of a new download.
    pub(super) fn take(&self) -> u64 {
        let mut ledger = locked(&self.0);
        ledger.current += 1;
        ledger.current
    }

    /// Takes back the current ticket, so no download writes once this returns, and leaves `files` (what the download
    /// taken back left) for [`Tickets::clear`] or the next [`Tickets::begin`] to remove.
    pub(super) fn void(&self, files: impl IntoIterator<Item = PathBuf>) {
        let mut ledger = locked(&self.0);
        ledger.current += 1;
        ledger.left.extend(files);
    }

    /// Removes the files downloads taken back left, while no download can write, and gives those that stay.
    pub(super) fn clear(&self) -> Vec<RemoveError> {
        locked(&self.0).clear()
    }

    /// Readies the download with `ticket` to write `part`. It removes what downloads taken back left first, then says
    /// where the download asks to start, which is where an earlier try stopped, or 0 when `part` is a file a download
    /// taken back left that couldn't be removed. None when `ticket` was taken back meanwhile. Also gives the files that
    /// stay.
    pub(super) fn begin(&self, ticket: u64, part: &Path) -> (Option<u64>, Vec<RemoveError>) {
        let mut ledger = locked(&self.0);
        let stay = ledger.clear();
        if ledger.current != ticket {
            return (None, stay);
        }
        let theirs = ledger.stuck.iter().any(|stuck| stuck == part);
        ledger.stuck.clear();
        (Some(if theirs { 0 } else { kept(part) }), stay)
    }

    /// Whether `ticket` is the current one, which it may not be a moment later.
    pub(super) fn is_current(&self, ticket: u64) -> bool {
        locked(&self.0).current == ticket
    }

    /// Runs `write` holding the lock, when `ticket` is the current one; none when it isn't.
    pub(super) fn write<T>(&self, ticket: u64, write: impl FnOnce() -> T) -> Option<T> {
        let ledger = locked(&self.0);
        (ledger.current == ticket).then(write)
    }
}

/// The bytes an earlier try left in `part`, where the next one asks to start.
fn kept(part: &Path) -> u64 {
    std::fs::metadata(part)
        .map(|meta| meta.len())
        .ok()
        .filter(|len| *len < MAX_INSTALLER)
        .unwrap_or(0)
}

/// The setup program's file name from its address: letters, digits and `._-` only, always ending in `.exe`.
pub(super) fn file_name(url: &str) -> String {
    let last = url
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    let clean: String = last
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    // No leading dots: a name is never "." or "..", nor hidden.
    let clean = clean.trim_start_matches('.').to_string();
    match clean {
        name if name.to_lowercase().ends_with(".exe") && name.len() > 4 => name,
        name if name.is_empty() => "Glint-setup.exe".to_string(),
        name => format!("{name}.exe"),
    }
}

/// Removes the file at `path`. A file that is already gone counts as removed.
///
/// # Errors
///
/// When the file is there and can't be removed.
pub(super) fn remove(path: &Path) -> Result<(), RemoveError> {
    match std::fs::remove_file(path) {
        Err(source) if source.kind() != io::ErrorKind::NotFound => Err(RemoveError {
            path: path.to_path_buf(),
            source,
        }),
        _ => Ok(()),
    }
}

/// What a download of the setup program called `name` leaves in the updates folder: its part, the checked file and
/// `ready.json`.
pub(super) fn download_files(dir: &Path, name: &str) -> [PathBuf; 3] {
    [part_path(dir, name), dir.join(name), dir.join(READY_FILE)]
}

/// Where the setup program called `name` comes in: `<name>.part`.
fn part_path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.part"))
}

/// Puts the checked download in its place (`<name>`, without `.part`) and writes `ready.json` beside it.
///
/// # Errors
///
/// When the part can't be moved into place or `ready.json` can't be written.
pub(super) fn keep_ready(dir: &Path, part: &Path, record: &ReadyRecord) -> Result<PathBuf, KeepError> {
    let path = dir.join(&record.file);
    unreported(remove(&path), Unreported::NextStepReports);
    std::fs::rename(part, &path).map_err(KeepError::Rename)?;
    let text = serde_json::to_string_pretty(record)?;
    persistence::write_atomic(&dir.join(READY_FILE), text.as_bytes())
        .map_err(|error| KeepError::Record(error.into()))?;
    Ok(path)
}

/// Forgets the waiting setup program's record (its file went, or a newer one takes its place).
///
/// # Errors
///
/// When the record is there and can't be removed.
pub(super) fn forget_ready(dir: &Path) -> Result<(), RemoveError> {
    remove(&dir.join(READY_FILE))
}

/// The updates folder at start: the checked setup program of a newer version stays (checked again now), a download
/// broken off lately stays to be picked up, the Scoop helper's files stay (it may still run), and everything else
/// goes: the setup program just installed, a refused or abandoned file.
pub(super) fn keep_or_clear(dir: &Path, current: &Version, key: &str) -> Option<(ReadyRecord, PathBuf)> {
    let record: Option<ReadyRecord> = std::fs::read_to_string(dir.join(READY_FILE))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok());
    let kept = record.and_then(|record| {
        let newer = parse_version(&record.version).is_some_and(|version| version > *current);
        // The file is named by its address; a record naming anything else isn't followed.
        let path = dir.join(file_name(&record.url));
        let named = file_name(&record.url) == record.file;
        (newer && named && verify_file(&path, &record.signature, key, &record.version).is_ok())
            .then_some((record, path))
    });
    // A record that stays is read again at the next start and turned down again.
    if kept.is_none() {
        unreported(forget_ready(dir), Unreported::Scratch);
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return kept;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        #[expect(
            clippy::disallowed_methods,
            reason = "the name is only compared with the updater's ASCII names"
        )]
        let name = entry.file_name().to_string_lossy().into_owned();
        let fresh = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age < PART_KEPT);
        let keep = (name == READY_FILE && kept.is_some())
            || kept.as_ref().is_some_and(|(_, ready)| *ready == path)
            || name.starts_with("scoop-")
            || (path.extension().is_some_and(|ext| ext == "part") && fresh);
        if !keep && path.is_file() {
            unreported(remove(&path), Unreported::Scratch);
        }
    }
    kept
}

/// Removes the folders of earlier downloads in `%TEMP%` (versions before 0.14 put them there) that are older than
/// `older_than`. Only folders the updater made, by their name.
#[expect(
    clippy::disallowed_methods,
    reason = "the name is only compared with the updater's ASCII prefix"
)]
pub(super) fn sweep(work_dir: &Path, older_than: Duration) {
    let Ok(entries) = std::fs::read_dir(work_dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with(WORK_PREFIX) {
            continue;
        }
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= older_than);
        if old && entry.path().is_dir() {
            unreported(std::fs::remove_dir_all(entry.path()), Unreported::Scratch);
        }
    }
}

pub(super) fn read_marks(path: &Path) -> Marks {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
