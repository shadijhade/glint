//! Files copied, moved and replaced by Windows' own calls, which keep what a file has besides its bytes.

use crate::text::wide_path;
use std::ffi::c_void;
use std::io;
use std::ops::ControlFlow;
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    COPY_FILE_COPY_SYMLINK, COPY_FILE_FAIL_IF_EXISTS, COPYFILE_FLAGS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW,
    LPPROGRESS_ROUTINE_CALLBACK_REASON, MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MoveFileExW, PROGRESS_CANCEL,
    PROGRESS_CONTINUE, REPLACE_FILE_FLAGS, REPLACEFILE_IGNORE_MERGE_ERRORS, ReplaceFileW,
};
use windows::core::PCWSTR;

/// Copies the file `from` to `to`, over a file there, as `CopyFileExW` does: its streams, attributes and dates go too,
/// and a link is copied as the link.
///
/// # Errors
///
/// When Windows can't copy the file, as when the folder of `to` isn't there.
pub fn copy(from: &Path, to: &Path) -> io::Result<()> {
    copy_with(from, to, COPY_FILE_COPY_SYMLINK)
}

/// [`copy`], but never over an item at `to`.
///
/// # Errors
///
/// As [`copy`], and when `to` is taken.
pub fn copy_new(from: &Path, to: &Path) -> io::Result<()> {
    copy_with(from, to, COPY_FILE_COPY_SYMLINK | COPY_FILE_FAIL_IF_EXISTS)
}

/// Copies the file `from` to `to` as `flags` say.
///
/// # Errors
///
/// When Windows can't copy the file.
fn copy_with(from: &Path, to: &Path, flags: COPYFILE_FLAGS) -> io::Result<()> {
    let (from, to) = (wide_path(from), wide_path(to));
    // SAFETY: both paths end in a zero and outlive the call; no progress routine and no cancel flag are passed.
    unsafe { CopyFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), None, None, None, flags) }?;
    Ok(())
}

/// [`copy`] with `replace`, else [`copy_new`], which calls `progress` with the bytes copied so far as it goes, and stops when
/// `progress` breaks.
///
/// # Errors
///
/// As those. A copy that `progress` stopped fails with `ERROR_REQUEST_ABORTED`.
pub fn copy_reporting(
    from: &Path,
    to: &Path,
    replace: bool,
    progress: &dyn Fn(u64) -> ControlFlow<()>,
) -> io::Result<()> {
    let (from, to) = (wide_path(from), wide_path(to));
    let mut flags = COPY_FILE_COPY_SYMLINK;
    if !replace {
        flags |= COPY_FILE_FAIL_IF_EXISTS;
    }
    // SAFETY: both paths end in a zero and outlive the call. `CopyFileExW` calls `report` only during the call, on this
    // thread, with the pointer to `progress`, which outlives the call too.
    unsafe {
        CopyFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            Some(report),
            Some((&raw const progress).cast()),
            None,
            flags,
        )
    }?;
    Ok(())
}

/// What `CopyFileExW` calls as a copy goes.
///
/// # Safety
///
/// `data` points to the `&dyn Fn(u64) -> ControlFlow<()>` that [`copy_reporting`] passed, which lives until the copy
/// returns.
unsafe extern "system" fn report(
    _total: i64,
    transferred: i64,
    _stream_size: i64,
    _stream_transferred: i64,
    _stream: u32,
    _reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _source: HANDLE,
    _dest: HANDLE,
    data: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: as this function's contract says, `data` points to a live `&dyn Fn(u64) -> ControlFlow<()>`.
    let progress = unsafe { *data.cast::<&dyn Fn(u64) -> ControlFlow<()>>() };
    match progress(transferred.max(0).cast_unsigned()) {
        ControlFlow::Continue(()) => PROGRESS_CONTINUE,
        ControlFlow::Break(()) => PROGRESS_CANCEL,
    }
}

/// Moves `from` to `to` on one volume, as `MoveFileExW` with no flags does: never over an item at `to`, and never by a
/// copy to another volume.
///
/// # Errors
///
/// When Windows can't move it, as when `to` is taken, which is an `AlreadyExists` error, or on another volume.
pub fn move_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide_path(from), wide_path(to));
    // SAFETY: both paths end in a zero and outlive the call.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVE_FILE_FLAGS(0)) }?;
    Ok(())
}

/// Moves `from` over the file `to` on one volume, as `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING` does.
///
/// `std::fs::rename` does this too, but while another handle has `to` open it falls back to a POSIX rename, which can
/// take the old name away before `from` gets it. This fails instead.
///
/// # Errors
///
/// When Windows can't move it, as while `to` is open, which is a `PermissionDenied` error, or on another volume.
pub fn move_replacing(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide_path(from), wide_path(to));
    // SAFETY: both paths end in a zero and outlive the call.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_REPLACE_EXISTING) }?;
    Ok(())
}

/// Puts the file `replacement` in the place of the file `replaced`, as `ReplaceFileW` does. It takes the name of
/// `replaced`, and what `replaced` had besides its bytes: its attributes, permissions, creation date and streams. No
/// backup is kept.
///
/// # Errors
///
/// When Windows can't replace the file. After `ERROR_UNABLE_TO_MOVE_REPLACEMENT`, `replaced` is gone and
/// `replacement` keeps its own name.
pub fn replace(replaced: &Path, replacement: &Path) -> io::Result<()> {
    replace_with(replaced, replacement, REPLACEFILE_IGNORE_MERGE_ERRORS)
}

/// [`replace`], but where `replacement` can't be given all that `replaced` had besides its bytes, nothing is replaced.
///
/// # Errors
///
/// As [`replace`], and when an attribute, a permission or a stream can't be kept.
pub fn replace_whole(replaced: &Path, replacement: &Path) -> io::Result<()> {
    replace_with(replaced, replacement, REPLACE_FILE_FLAGS(0))
}

/// Puts `replacement` in the place of `replaced` as `flags` say.
///
/// # Errors
///
/// As [`replace`].
fn replace_with(replaced: &Path, replacement: &Path, flags: REPLACE_FILE_FLAGS) -> io::Result<()> {
    let (replaced, replacement) = (wide_path(replaced), wide_path(replacement));
    // SAFETY: both paths end in a zero and outlive the call; no backup name is given.
    unsafe {
        ReplaceFileW(
            PCWSTR(replaced.as_ptr()),
            PCWSTR(replacement.as_ptr()),
            PCWSTR::null(),
            flags,
            None,
            None,
        )
    }?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    /// A new folder for one test, under the temp folder.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glint-win-copy-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a test folder");
        folder
    }

    #[test]
    fn a_copy_reports_its_bytes_and_stops_when_asked() {
        let dir = folder("reports");
        let (from, to) = (dir.join("from.bin"), dir.join("to.bin"));
        std::fs::write(&from, vec![7u8; 100_000]).expect("a file");
        copy(&from, &to).expect("a copy");
        assert_eq!(std::fs::read(&to).expect("the copy").len(), 100_000);
        let last = Cell::new(0);
        let reported = |replace| {
            copy_reporting(&from, &dir.join("reported.bin"), replace, &|bytes| {
                last.set(bytes);
                ControlFlow::Continue(())
            })
        };
        assert!(reported(false).is_ok());
        assert_eq!(last.get(), 100_000);
        assert_eq!(
            reported(false).map_err(|e| e.kind()),
            Err(io::ErrorKind::AlreadyExists),
            "it is there now"
        );
        assert!(reported(true).is_ok());
        let stopped = copy_reporting(&from, &dir.join("stopped.bin"), false, &|_| ControlFlow::Break(()));
        // ERROR_REQUEST_ABORTED.
        assert_eq!(stopped.map_err(|e| e.raw_os_error()), Err(Some(1235)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_move_never_replaces_and_a_replacement_takes_the_name() {
        let dir = folder("moves");
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        std::fs::write(&a, b"a").expect("a file");
        std::fs::write(&b, b"b").expect("a file");
        assert_eq!(
            move_no_replace(&a, &b).map_err(|e| e.kind()),
            Err(io::ErrorKind::AlreadyExists)
        );
        let c = dir.join("c.txt");
        move_no_replace(&a, &c).expect("a move to a free name");
        assert!(!a.exists());
        replace(&b, &c).expect("a replacement");
        assert_eq!(std::fs::read(&b).expect("the replaced file"), b"a");
        assert!(!c.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A replacement takes the name and the bytes of the new file, and keeps what the old one had beside them:
    /// its streams (where Glint keeps marks) and its creation date.
    #[test]
    fn a_replacement_keeps_the_streams_and_creation_date_of_the_file_it_replaces() {
        use std::os::windows::fs::FileTimesExt as _;
        let dir = folder("keeps");
        let (kept, fresh) = (dir.join("kept.txt"), dir.join("fresh.txt"));
        std::fs::write(&kept, b"old").expect("a file");
        std::fs::write(&fresh, b"new").expect("a file");
        let stream = dir.join("kept.txt:glint.test");
        std::fs::write(&stream, b"in the stream").expect("a stream");
        // A creation date that stands out from either file's own.
        let stood_out = std::time::UNIX_EPOCH + std::time::Duration::from_hours(24 * 365 * 10);
        std::fs::OpenOptions::new()
            .write(true)
            .open(&kept)
            .expect("the kept file")
            .set_times(std::fs::FileTimes::new().set_created(stood_out))
            .expect("a creation date");
        replace(&kept, &fresh).expect("a replacement");
        assert_eq!(std::fs::read(&kept).expect("the replaced file"), b"new");
        assert_eq!(std::fs::read(&stream).expect("the stream is kept"), b"in the stream");
        assert_eq!(
            std::fs::metadata(&kept)
                .expect("its metadata")
                .created()
                .expect("a creation date"),
            stood_out,
            "the creation date is kept"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_replacing_move_is_refused_while_the_file_is_open() {
        let dir = folder("replacing");
        let (new, old) = (dir.join("new.txt"), dir.join("old.txt"));
        std::fs::write(&new, b"new").expect("a file");
        std::fs::write(&old, b"old").expect("a file");
        // Opened as std opens a file to read it, sharing delete, which lets `std::fs::rename` take the name.
        let reader = std::fs::File::open(&old).expect("the old file");
        assert_eq!(
            move_replacing(&new, &old).map_err(|e| e.kind()),
            Err(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(std::fs::read(&old).expect("the old file"), b"old");
        drop(reader);
        move_replacing(&new, &old).expect("a move over a closed file");
        assert_eq!(std::fs::read(&old).expect("the new file"), b"new");
        assert!(!new.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
