//! One file copied with Windows' `CopyFileEx`, without progress for a small file and with it for a big one, and the
//! folder a copy goes into.

use super::names::clear_for_replacing;
use super::{Failure, FileError, Job};
use crate::said;
use glint_model::english;
use glint_model::entries::attr::{HIDDEN, READONLY, SYSTEM};
use glint_model::paths::into_text;
use glint_win::files;
use glint_win::text::exact_path;
use std::io;
use std::num::NonZero;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::Foundation::{
    ERROR_CLOUD_FILE_ACCESS_DENIED, ERROR_CLOUD_FILE_AUTHENTICATION_FAILED, ERROR_CLOUD_FILE_NETWORK_UNAVAILABLE,
    ERROR_CLOUD_FILE_PROVIDER_NOT_RUNNING, ERROR_CLOUD_FILE_PROVIDER_TERMINATED, ERROR_CLOUD_FILE_REQUEST_ABORTED,
    ERROR_CLOUD_FILE_REQUEST_CANCELED, ERROR_CLOUD_FILE_REQUEST_TIMEOUT, ERROR_CLOUD_FILE_UNSUCCESSFUL, ERROR_CRC,
    ERROR_LOCK_VIOLATION, ERROR_PATH_NOT_FOUND, ERROR_READ_FAULT, ERROR_SECTOR_NOT_FOUND, WIN32_ERROR,
};

/// The most small files copied at once.
const MOST_WORKERS: usize = 8;

/// Why an original that opens can't be read to its end: its disk is bad there, another program has locked a part of it, or
/// its cloud doesn't hand it over.
const UNREADABLE: [WIN32_ERROR; 13] = [
    ERROR_CRC,
    ERROR_SECTOR_NOT_FOUND,
    ERROR_READ_FAULT,
    ERROR_LOCK_VIOLATION,
    ERROR_CLOUD_FILE_PROVIDER_NOT_RUNNING,
    ERROR_CLOUD_FILE_PROVIDER_TERMINATED,
    ERROR_CLOUD_FILE_NETWORK_UNAVAILABLE,
    ERROR_CLOUD_FILE_AUTHENTICATION_FAILED,
    ERROR_CLOUD_FILE_ACCESS_DENIED,
    ERROR_CLOUD_FILE_UNSUCCESSFUL,
    ERROR_CLOUD_FILE_REQUEST_ABORTED,
    ERROR_CLOUD_FILE_REQUEST_CANCELED,
    ERROR_CLOUD_FILE_REQUEST_TIMEOUT,
];

/// How many threads copy `count` small files: one for a few files, else up to [`MOST_WORKERS`].
pub(crate) fn workers(count: usize) -> usize {
    if count < 16 {
        return 1;
    }
    std::thread::available_parallelism()
        .map_or(4, NonZero::get)
        .clamp(2, MOST_WORKERS)
}

/// Makes the folder `to` for a copy of the folder `from`, where it isn't there yet: whether it wasn't.
///
/// # Errors
///
/// When the folder can't be made.
pub(super) fn make_folder(from: &Path, to: &Path) -> io::Result<bool> {
    if exact_path(to).is_dir() {
        return Ok(false);
    }
    std::fs::create_dir_all(exact_path(to))?;
    look_like(from, to);
    Ok(true)
}

/// Gives the folder `to`, a copy just made of the folder `from`, what File Explorer's copies keep of a folder: whether
/// it is hidden, and that it has an icon or a name of its own, which its being read-only or a system folder says.
pub(crate) fn look_like(from: &Path, to: &Path) {
    let kept = files::attributes(from).unwrap_or(0) & (HIDDEN | READONLY | SYSTEM);
    if kept != 0 {
        crate::fsx::tidy(files::set_attributes(to, kept));
    }
}

/// What went wrong with the copy of `from` at `to`. Windows gives most codes for either side. An original that opens isn't
/// what failed, unless the code is one of reading, so the failure is the copy's then: why it couldn't be written.
pub(super) fn copy_failure(from: &Path, to: &Path, error: &io::Error) -> Failure {
    let unreadable = UNREADABLE.iter().any(|&code| is(error, code));
    if unreadable || std::fs::File::open(exact_path(from)).is_err() {
        return Failure::not_done(into_text(from), crate::fsx::file_error(error));
    }
    Failure::not_done(
        into_text(to),
        said(
            // For translators: after the name of a file that was to be copied. {error} is why, in Windows' words.
            english!("It couldn't be written there: {error}"),
            &[("error", &crate::fsx::words(error))],
        ),
    )
}

/// Whether `error` is Windows' `code`.
fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(code.0.cast_signed())
}

/// Whether a copy failed for want of the folder it goes to.
fn no_folder(error: &io::Error) -> bool {
    is(error, ERROR_PATH_NOT_FOUND)
}

/// Copies one small file with Windows' `CopyFileEx`, without progress (its streams, attributes and dates
/// go too; a link is copied as the link). It goes over a file that is there only with `replace`.
///
/// # Errors
///
/// When Windows can't copy the file.
pub(super) fn copy_plain(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    let copy: fn(&Path, &Path) -> io::Result<()> = if replace {
        clear_for_replacing(to);
        files::copy
    } else {
        files::copy_new
    };
    match copy(from, to) {
        Err(e) if no_folder(&e) => {
            if let Some(parent) = to.parent() {
                std::fs::create_dir_all(exact_path(parent))?;
            }
            copy(from, to)
        }
        result => result,
    }
}

/// Copies one file with Windows' `CopyFileEx` (its streams, attributes and dates go too; a link is copied
/// as the link). It goes over a file that is there only with `replace`. As it goes, the job hears how far it is, the copy
/// waits while the job is paused, and it stops when the job is cancelled.
///
/// # Errors
///
/// [`FileError::Cancelled`] when the job was stopped; [`FileError::Copy`] when Windows can't copy the file.
pub(super) fn copy_file(
    from: &Path,
    to: &Path,
    replace: bool,
    job: &Job,
    done: &AtomicU64,
    base: u64,
) -> Result<(), FileError> {
    if replace {
        clear_for_replacing(to);
    }
    let progress = |transferred: u64| {
        let now = base + transferred;
        done.store(now, Ordering::Relaxed);
        job.set(|v| v.bytes_done = now);
        job.keep_pace(now);
        #[cfg(test)]
        if transferred > 0 {
            super::run::cancel_on_purpose(job, to);
        }
        // Paused: the copy waits here, its files open, until it's resumed.
        if job.hold() {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    };
    let mut result = files::copy_reporting(from, to, replace, &progress);
    if let Err(ref e) = result
        && !job.stop()
        && no_folder(e)
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(exact_path(parent)).map_err(FileError::Copy)?;
        }
        result = files::copy_reporting(from, to, replace, &progress);
    }
    match result {
        Ok(()) => Ok(()),
        Err(_) if job.stop() => Err(FileError::Cancelled),
        Err(e) => Err(FileError::Copy(e)),
    }
}
