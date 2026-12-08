//! One file copied with Windows' `CopyFileEx`, without progress for a small file and with it for a big one.

use super::{FileError, Job, JobState};
use glint_win::files;
use std::io;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;

/// Whether a copy failed for want of the folder it goes to.
fn no_folder(error: &io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_PATH_NOT_FOUND.0.cast_signed())
}

/// Copies one small file with Windows' `CopyFileEx`, without progress (its streams, attributes and dates
/// go too; a link is copied as the link).
///
/// # Errors
///
/// When Windows can't copy the file.
pub(super) fn copy_plain(from: &Path, to: &Path) -> io::Result<()> {
    match files::copy(from, to) {
        Err(e) if no_folder(&e) => {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(parent)?;
            }
            files::copy(from, to)
        }
        result => result,
    }
}

/// Copies one file with Windows' `CopyFileEx` (its streams, attributes and dates go too; a link is copied
/// as the link). As it goes, the job hears how far it is, the copy waits while the job is paused, and it stops when
/// the job is cancelled.
///
/// # Errors
///
/// [`FileError::Cancelled`] when the job was stopped; [`FileError::Copy`] when Windows can't copy the file.
pub(super) fn copy_file(from: &Path, to: &Path, job: &Job, done: &AtomicU64, base: u64) -> Result<(), FileError> {
    let progress = |transferred: u64| {
        done.store(base + transferred, Ordering::Relaxed);
        job.set(|v| v.bytes_done = done.load(Ordering::Relaxed));
        // Paused: the copy waits here, its files open, until it's resumed.
        if job.paused.load(Ordering::SeqCst) {
            job.set(|v| v.state = JobState::Paused);
            if job.hold() {
                job.set(|v| v.state = JobState::Copying);
            }
        }
        if job.stop() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let mut result = files::copy_reporting(from, to, &progress);
    if let Err(ref e) = result
        && !job.stop()
        && no_folder(e)
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(FileError::Copy)?;
        }
        result = files::copy_reporting(from, to, &progress);
    }
    match result {
        Ok(()) => Ok(()),
        Err(_) if job.stop() => Err(FileError::Cancelled),
        Err(e) => Err(FileError::Copy(e)),
    }
}
