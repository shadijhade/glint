//! Archives, disk images and previous versions on the fake disk.

use super::{ArchiveFake, FakeDisk, StageCall, State, core_error, key};
use crate::explorer::archive_types::{OpenHow, ProgressSink, StageProgress};
use crate::explorer::errors::ArchiveError;
use crate::explorer::source::CompressRequest;
use glint_core::archive::Forgotten;
use glint_model::archives::archive_in_path;
use glint_model::entries::{FileEntry, InArchive, attr};
use glint_model::location::Location;
use glint_model::paths::base_name;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

impl FakeDisk {
    /// Makes a folder inside an archive: listed like any folder, but read-only, with the archive it is in. Its
    /// entries get the in-archive mark, as core's do.
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn archive_folder(&self, path: &str, outer: &str, entries: Vec<FileEntry>) -> &Self {
        let entries: Vec<FileEntry> = entries
            .into_iter()
            .map(|mut e| {
                e.attrs |= attr::IN_ARCHIVE;
                e
            })
            .collect();
        self.folder(path, entries);
        // An archive in it is an archive of its own, and any other folder is one of the archive's.
        let is_its_top = path == outer || archive_in_path(base_name(path));
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.archive = Some(InArchive {
                path: Location::parse(if is_its_top { path } else { outer }),
                outer: PathBuf::from(outer),
                format: "zip",
                entries: 3,
                cached: true,
                read_ms: 0.0,
            });
        }
        self
    }

    /// Holds staging, compressing and extracting back until the returned sender sends (or is dropped).
    #[must_use]
    pub fn hold_stages(&self) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().arch.gate = Some(wait);
        gate
    }

    /// What a staging reports as it starts: (done, total) pairs.
    pub fn script_progress(&self, steps: &[(u64, u64)]) {
        self.state.borrow_mut().arch.progress = steps.to_vec();
    }

    /// The next archive call (staging, compressing, extracting, mounting, a version's copy) fails saying `message`.
    pub fn fail_archive_next(&self, message: &str) {
        self.state.borrow_mut().arch.fail = Some(message.to_string());
    }

    /// The next staging, compressing or extracting is stopped, as Stop or newer work stops it.
    pub fn stop_archive_next(&self) {
        self.state.borrow_mut().arch.stop = true;
    }

    /// The next opening of a file fails with this.
    pub fn fail_open_next(&self, message: &str) {
        self.state.borrow_mut().arch.fail_open = Some(message.to_string());
    }

    /// This item of an archive can't be extracted (password-protected, damaged), for this reason.
    pub fn skip_in_archive(&self, path: &str, reason: &str) {
        self.state.borrow_mut().arch.skip.insert(key(path), reason.to_string());
    }

    /// What the archive file at `path` extracts to: names with sizes.
    pub fn archive_contents(&self, path: &str, files: &[(&str, u64)]) {
        self.state
            .borrow_mut()
            .arch
            .contents
            .insert(key(path), files.iter().map(|(n, s)| (n.to_string(), *s)).collect());
    }

    /// The compressed file at `path` (a .gz) holds one file, which comes out as itself.
    pub fn single_file_archive(&self, path: &str, inner: &str) {
        self.state.borrow_mut().arch.single.insert(key(path), inner.to_string());
    }

    /// The drive the next mount of a disk image gives; it is added to the drives, so reading them finds it.
    pub fn set_mount_drive(&self, drive: Option<&str>) {
        self.state.borrow_mut().arch.mount_drive = drive.map(str::to_string);
    }

    /// Windows' Mount is the default app of disk images (default: it isn't).
    pub fn set_mounts_by_default(&self, yes: bool) {
        self.state.borrow_mut().arch.mounts_by_default = yes;
    }

    /// Every staging asked for, in order.
    #[must_use]
    pub fn stages(&self) -> Vec<StageCall> {
        self.state.borrow().arch.stages.clone()
    }

    /// Every compression asked for, with its lane.
    #[must_use]
    pub fn compressions(&self) -> Vec<(CompressRequest, String)> {
        self.state.borrow().arch.compressions.clone()
    }

    /// Every Pack archive asked for: the paths added, the archive and the lane.
    #[must_use]
    pub fn additions(&self) -> Vec<(Vec<PathBuf>, PathBuf, String)> {
        self.state.borrow().arch.additions.clone()
    }

    /// The names at the top of the archive file at `path`, which extracting it gives.
    #[must_use]
    pub fn archive_names(&self, path: &str) -> Vec<String> {
        contents_of(&self.state.borrow().arch, path)
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    /// Every extract here asked for: the archive and the lane.
    #[must_use]
    pub fn extractions(&self) -> Vec<(PathBuf, String)> {
        self.state.borrow().arch.extractions.clone()
    }

    /// The lanes whose staging was asked to stop and hasn't stopped yet.
    #[must_use]
    pub fn stopped(&self) -> Vec<String> {
        self.state.borrow().arch.stopped.clone()
    }

    /// The next time passwords are forgotten, it is those of the archives `locked`, and `more` are left then.
    pub fn forget_next(&self, locked: &[&str], more: bool) {
        self.state.borrow_mut().arch.passwords.next = Forgotten {
            locked: locked.iter().map(ToString::to_string).collect(),
            more,
        };
    }

    /// Each time passwords were to be forgotten: the places that somebody was looking at, and how long a password may have
    /// been unused.
    #[must_use]
    pub fn forgettings(&self) -> Vec<(Vec<String>, Duration)> {
        self.state.borrow().arch.passwords.asked.clone()
    }

    /// Nobody has touched the keyboard or the mouse for this long.
    pub fn set_idle(&self, idle: Duration) {
        self.state.borrow_mut().arch.passwords.idle = idle;
    }

    /// The staging folders removed.
    #[must_use]
    pub fn unstaged(&self) -> Vec<PathBuf> {
        self.state.borrow().arch.unstaged.clone()
    }

    /// The files in archives extracted to open.
    #[must_use]
    pub fn extracted_files(&self) -> Vec<String> {
        self.state.borrow().arch.extracted_files.clone()
    }

    /// The images mounted.
    #[must_use]
    pub fn mounted(&self) -> Vec<PathBuf> {
        self.state.borrow().arch.mounted.clone()
    }

    /// The previous versions copied out.
    #[must_use]
    pub fn version_copies(&self) -> Vec<PathBuf> {
        self.state.borrow().arch.version_copies.clone()
    }

    /// What was opened, and how.
    #[must_use]
    pub fn opened(&self) -> Vec<(PathBuf, OpenHow)> {
        self.state.borrow().arch.opened.clone()
    }

    /// The drives asked to eject.
    #[must_use]
    pub fn ejected(&self) -> Vec<String> {
        self.state.borrow().ejected.clone()
    }
}

/// Waits while staging is held, then stops if the lane was asked to (the ask is used up).
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when the lane was asked to stop; otherwise the error a test set for staging.
pub(super) async fn wait_stage(state: &Rc<RefCell<State>>, lane: &str) -> Result<(), ArchiveError> {
    let gate = state.borrow().arch.gate.clone();
    if let Some(gate) = gate {
        let _ = gate.recv().await;
    }
    let mut state = state.borrow_mut();
    if let Some(at) = state.arch.stopped.iter().position(|l| l == lane) {
        state.arch.stopped.remove(at);
        return Err(ArchiveError::Cancelled);
    }
    if let Some(error) = archive_refusal(&mut state.arch) {
        return Err(error);
    }
    Ok(())
}

/// The names and sizes at the top of the archive file at `path`, as a test gave them, else one readme.
pub(super) fn contents_of(arch: &ArchiveFake, path: impl AsRef<Path>) -> Vec<(String, u64)> {
    arch.contents
        .get(&key(path))
        .cloned()
        .unwrap_or_else(|| vec![("readme.txt".to_string(), 10)])
}

/// What a staging sends to its progress sink when it starts.
pub(super) fn send_progress(state: &Rc<RefCell<State>>, progress: &ProgressSink) {
    let steps = state.borrow().arch.progress.clone();
    for (done, total) in steps {
        let _ = progress.try_send(StageProgress { done, total });
    }
}

/// An archive call's failure that says `message`.
pub(super) fn archive_failure(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> ArchiveError {
    ArchiveError::Archive(glint_core::archive::Error::Fsx(core_error(message)))
}

/// Takes the stop or the failure a test asked for the next archive work.
pub(super) fn archive_refusal(arch: &mut ArchiveFake) -> Option<ArchiveError> {
    if std::mem::take(&mut arch.stop) {
        return Some(ArchiveError::Cancelled);
    }
    arch.fail.take().map(archive_failure)
}
