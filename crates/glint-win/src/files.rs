//! Files and folders: a folder's entries, what its files take up on the disk, what Windows knows of a file without opening
//! it, where an open one really is, its NTFS streams, cloud files' placeholders, copies, moves and replacements by Windows'
//! own calls, many small reads at once through an I/O ring, and Windows' notice that a folder's files changed.
//!
//! A call on a file fails with an `io::Error`, as std's own do, so callers match its kind and Windows' code.

mod attributes;
mod copy;
mod final_path;
mod junction;
mod on_disk;
mod placeholders;
pub mod ring;
mod scan;
mod streams;

pub use attributes::{
    Dates, Identity, LongIdentity, Metadata, attributes, dates, identity, is_on_disk, links, long_identity, metadata,
    set_attributes, set_dates,
};
pub use copy::{copy, copy_new, copy_reporting, move_no_replace, move_replacing, replace, replace_whole};
pub use final_path::final_path;
pub use junction::make_junction;
pub use on_disk::{SizedEntry, SizedScan, on_disk};
pub use placeholders::{ExposedPlaceholders, PlaceholderState, placeholder_state, unregister_sync_root};
pub use scan::{Found, Scan, Wanted};
pub use streams::{Stream, each_stream_name, streams};

use crate::error::{CallError, Named};
use crate::sync::wait;
use std::os::windows::io::BorrowedHandle;
use std::path::Path;
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FindClose,
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows::core::HSTRING;

/// Changes to the files of one folder: a file made, renamed, removed, written or resized. Changes in its subfolders
/// aren't watched. The watch ends when this is dropped.
#[derive(Debug)]
pub struct FolderChanges(HANDLE);

// SAFETY: a change notification handle is a kernel handle, which any thread may wait on and close.
unsafe impl Send for FolderChanges {}

impl FolderChanges {
    /// Starts watching `folder`.
    ///
    /// # Errors
    ///
    /// When Windows won't watch the folder, as when it isn't there.
    pub fn watch(folder: &Path) -> Result<Self, CallError> {
        let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        // SAFETY: the path lives until the call returns. The handle it gives is owned below.
        let handle = unsafe { FindFirstChangeNotificationW(&HSTRING::from(folder), false, filter) }
            .named("FindFirstChangeNotificationW")?;
        Ok(Self(handle))
    }

    /// Waits up to `timeout` for a change: whether there was one. After a change, every wait says so at once until
    /// [`watch_next`](Self::watch_next) is called.
    ///
    /// # Errors
    ///
    /// When Windows can't wait on the watch.
    pub fn wait(&self, timeout: Duration) -> Result<bool, CallError> {
        // SAFETY: the handle is open until `self` is dropped, which the borrow outlives.
        wait(unsafe { BorrowedHandle::borrow_raw(self.0.0) }, timeout)
    }

    /// Watches for the change after the one a wait saw. A change made since that wait counts.
    ///
    /// # Errors
    ///
    /// When the folder can't be watched any further, as when it has been removed. Later waits then time out.
    pub fn watch_next(&self) -> Result<(), CallError> {
        // SAFETY: the handle is open until `self` is dropped.
        unsafe { FindNextChangeNotification(self.0) }.named("FindNextChangeNotification")
    }
}

impl Drop for FolderChanges {
    fn drop(&mut self) {
        // SAFETY: the handle came from FindFirstChangeNotificationW and is closed once, here.
        let _ = unsafe { FindCloseChangeNotification(self.0) };
    }
}

/// A search handle from `FindFirstFileExW` or `FindFirstStreamW`, closed when dropped.
#[derive(Debug)]
struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from `FindFirstFileExW` or `FindFirstStreamW`, both closed by `FindClose`, and is
        // closed once, here.
        let _ = unsafe { FindClose(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    /// A new folder for one test, under the temp folder.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glint-win-files-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a test folder");
        folder
    }

    #[test]
    fn a_file_written_in_the_folder_is_a_change_until_the_next_one_is_watched_for() {
        let top = folder("written");
        // An unpaired surrogate in the folder's name, which a `String` couldn't hold.
        let watched = top.join(OsString::from_wide(&[0x0067, 0xDC00, 0x0077]));
        std::fs::create_dir_all(&watched).expect("a folder in the test folder");
        let changes = FolderChanges::watch(&watched).expect("Windows watches the folder");
        assert_eq!(changes.wait(Duration::ZERO).ok(), Some(false), "nothing changed yet");
        std::fs::write(watched.join("settings.json"), b"{}").expect("a file in the folder");
        assert_eq!(changes.wait(Duration::from_secs(10)).ok(), Some(true));
        assert_eq!(
            changes.wait(Duration::ZERO).ok(),
            Some(true),
            "still, until the next is watched for"
        );
        changes.watch_next().expect("the next change is watched for");
        // The write may have come as more than one change, so wait for them all to be seen.
        while changes.wait(Duration::from_millis(200)).ok() == Some(true) {
            changes.watch_next().expect("the next change is watched for");
        }
        assert_eq!(changes.wait(Duration::ZERO).ok(), Some(false), "nothing changed since");
        drop(changes);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_removed_folder_cant_be_watched_further() {
        let watched = folder("removed");
        let changes = FolderChanges::watch(&watched).expect("Windows watches the folder");
        std::fs::remove_dir(&watched).expect("an empty folder can be removed while it is watched");
        assert_eq!(
            changes.wait(Duration::from_secs(10)).ok(),
            Some(true),
            "the removal is a change"
        );
        assert!(changes.watch_next().is_err());
        // A folder made with the same name is another folder.
        std::fs::create_dir(&watched).expect("a new folder with the same name");
        std::fs::write(watched.join("settings.json"), b"{}").expect("a file in it");
        assert_eq!(
            changes.wait(Duration::from_millis(500)).ok(),
            Some(false),
            "later waits time out"
        );
        drop(changes);
        let _ = std::fs::remove_dir_all(&watched);
    }

    #[test]
    fn a_missing_folder_is_not_watched() {
        let missing = std::env::temp_dir().join("glint-win-no-such-folder").join("deeper");
        assert!(FolderChanges::watch(&missing).is_err());
    }
}
