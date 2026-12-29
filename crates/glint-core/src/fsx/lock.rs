//! A lock on one of Glint's own files that every Glint honours: an exclusive open of a file beside it.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Held while one of Glint's own files is read and written: an exclusive open of the file of its name with `.lock`
/// after it, so no other Glint can be mid-swap, or write between this one's read and its write. Windows lets go of it
/// when the process ends, so a holder that died leaves no stale lock.
pub(crate) struct Locked {
    /// Kept open while it is held: closing it lets go of the lock.
    _file: File,
}

impl Locked {
    /// The lock beside `path`, waited for up to `wait`.
    ///
    /// # Errors
    ///
    /// When the lock file can't be made or opened, or stays taken.
    pub(crate) fn take(path: &Path, wait: Duration) -> io::Result<Locked> {
        let start = Instant::now();
        loop {
            if let Some(locked) = Locked::take_now(path)? {
                return Ok(locked);
            }
            if start.elapsed() >= wait {
                return Err(io::Error::from(io::ErrorKind::WouldBlock));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The lock, or None while another Glint holds it.
    ///
    /// # Errors
    ///
    /// When the lock file can't be made or opened.
    pub(crate) fn take_now(path: &Path) -> io::Result<Option<Locked>> {
        use std::os::windows::fs::OpenOptionsExt as _;
        let lock = lock_path(path);
        if let Some(folder) = lock.parent() {
            fs::create_dir_all(folder)?;
        }
        // No share: another open of it, in this process or another, is refused while it is held.
        match fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&lock)
        {
            Ok(file) => Ok(Some(Locked { _file: file })),
            Err(error) if super::held_open(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// `path`'s lock file: its name with `.lock` after it.
fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}
