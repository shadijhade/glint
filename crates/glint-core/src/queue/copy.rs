//! One file copied with Windows' `CopyFileEx`, without progress for a small file and with it for a big one.

use super::{FileError, Job, JobState};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Copies one small file with Windows' `CopyFileEx`, without progress (its streams, attributes and dates
/// go too; a link is copied as the link).
///
/// # Errors
///
/// When Windows can't copy the file.
pub(super) fn copy_plain(from: &Path, to: &Path) -> io::Result<()> {
    use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;
    use windows::Win32::Storage::FileSystem::{COPY_FILE_COPY_SYMLINK, CopyFileExW};
    use windows::core::PCWSTR;
    let (a, b) = (glint_win::text::wide_path(from), glint_win::text::wide_path(to));
    // SAFETY: `a` and `b` are NUL-terminated (`wide_path`) and outlive the call; no progress routine and no cancel flag
    // are passed.
    let mut res = unsafe {
        CopyFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            None,
            None,
            None,
            COPY_FILE_COPY_SYMLINK,
        )
    };
    if let Err(ref e) = res
        && e.code() == ERROR_PATH_NOT_FOUND.to_hresult()
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        // SAFETY: `a` and `b` are NUL-terminated (`wide_path`) and outlive the call; no progress routine and no cancel
        // flag are passed.
        res = unsafe {
            CopyFileExW(
                PCWSTR(a.as_ptr()),
                PCWSTR(b.as_ptr()),
                None,
                None,
                None,
                COPY_FILE_COPY_SYMLINK,
            )
        };
    }
    res.map_err(|e| crate::fsx::io_error(&e))
}

/// What a copy's progress routine is given: the job, and the bytes done before this file.
struct Progress<'a> {
    job: &'a Job,
    done: &'a AtomicU64,
    base: u64,
}

/// What `CopyFileExW` calls as a copy goes: the job hears how far it is, waits here while it is paused, and stops the
/// copy when it is cancelled.
///
/// # Safety
/// For `CopyFileExW` to call: `data` must be the `Progress` that `copy_file` passed with it, alive for the copy.
unsafe extern "system" fn progress(
    _total: i64,
    transferred: i64,
    _stream_size: i64,
    _stream_transferred: i64,
    _stream: u32,
    _reason: windows::Win32::Storage::FileSystem::LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _source: windows::Win32::Foundation::HANDLE,
    _dest: windows::Win32::Foundation::HANDLE,
    data: *const core::ffi::c_void,
) -> windows::Win32::Storage::FileSystem::COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: CopyFileExW calls this with the `data` it was given: a `Progress` its caller keeps on the stack until
    // the copy returns.
    unsafe {
        use windows::Win32::Storage::FileSystem::{PROGRESS_CANCEL, PROGRESS_CONTINUE};
        let p = &*data.cast::<Progress<'_>>();
        p.done
            .store(p.base + transferred.max(0).cast_unsigned(), Ordering::Relaxed);
        p.job.set(|v| v.bytes_done = p.done.load(Ordering::Relaxed));
        // Paused: the copy waits here, its files open, until it's resumed.
        if p.job.paused.load(Ordering::SeqCst) {
            p.job.set(|v| v.state = JobState::Paused);
            if p.job.hold() {
                p.job.set(|v| v.state = JobState::Copying);
            }
        }
        if p.job.stop() {
            PROGRESS_CANCEL
        } else {
            PROGRESS_CONTINUE
        }
    }
}

/// Copies one file with Windows' `CopyFileEx` (its streams, attributes and dates go too; a link is copied
/// as the link).
///
/// # Errors
///
/// [`FileError::Cancelled`] when the job was stopped; [`FileError::Copy`] when Windows can't copy the file.
pub(super) fn copy_file(from: &Path, to: &Path, job: &Job, done: &AtomicU64, base: u64) -> Result<(), FileError> {
    use windows::Win32::Foundation::ERROR_PATH_NOT_FOUND;
    use windows::Win32::Storage::FileSystem::{COPY_FILE_COPY_SYMLINK, CopyFileExW};
    use windows::core::PCWSTR;
    let (a, b) = (glint_win::text::wide_path(from), glint_win::text::wide_path(to));
    let context = Progress { job, done, base };
    // SAFETY: `a` and `b` are NUL-terminated and outlive the call; `context` is a local that does too, and `progress`
    // is called only during the call, with that pointer.
    let mut result = unsafe {
        CopyFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            Some(progress),
            Some((&raw const context).cast()),
            None,
            COPY_FILE_COPY_SYMLINK,
        )
    };
    if let Err(ref e) = result
        && !job.stop()
        && e.code() == ERROR_PATH_NOT_FOUND.to_hresult()
    {
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(FileError::Copy)?;
        }
        // SAFETY: `a` and `b` are NUL-terminated and outlive the call; `context` is a local that does too, and
        // `progress` is called only during the call, with that pointer.
        result = unsafe {
            CopyFileExW(
                PCWSTR(a.as_ptr()),
                PCWSTR(b.as_ptr()),
                Some(progress),
                Some((&raw const context).cast()),
                None,
                COPY_FILE_COPY_SYMLINK,
            )
        };
    }
    match result {
        Ok(()) => Ok(()),
        Err(_) if job.stop() => Err(FileError::Cancelled),
        Err(e) => Err(FileError::Copy(crate::fsx::io_error(&e))),
    }
}
