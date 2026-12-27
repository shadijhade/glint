//! Who has the data folder: one Glint saves in it at a time. The person's `AppData` folders are only this PC's, where
//! one Glint runs, so nobody asks there. A portable copy's folder and a chosen one can be open on another PC as well.

use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The file whose open handle says that a Glint has the data folder. It stays there, so it also says that a folder is
/// one.
pub(crate) const LOCK: &str = "glint.lock";
/// How long the lock is waited for: a Glint that is just quitting holds it until it ends.
const PATIENCE: Duration = Duration::from_millis(600);

/// Whether this run may save in the data folder ([`hold`]).
#[derive(Debug)]
pub enum Hold {
    /// It may: the folder is this run's, or it is the usual one.
    Held,
    /// A Glint on another PC or in another session of Windows has the folder open. Saving here would undo what it
    /// saves.
    InUse,
    /// The folder can't be written: a stick with its write protection on, a folder of an administrator's.
    ReadOnly(io::Error),
}

/// Takes the data folder for this run, which the main window does before it reads what is in it. Further windows are of
/// the same Glint and don't ask. The folder can be read, and copied, all the while.
pub fn hold() -> Hold {
    // Kept open until the program ends, which is what holds the folder.
    static HELD: OnceLock<File> = OnceLock::new();
    let Some(data) = crate::portable::data().or_else(super::chosen) else {
        return Hold::Held;
    };
    match take(data, PATIENCE) {
        Ok(Some(lock)) => {
            let _ = HELD.set(lock);
            Hold::Held
        }
        Ok(None) => {
            ELSEWHERE.store(true, Ordering::Relaxed);
            Hold::InUse
        }
        Err(error) => Hold::ReadOnly(error),
    }
}

/// Set once [`hold`] found that another Glint has the folder. Process-wide, as the folder is.
static ELSEWHERE: AtomicBool = AtomicBool::new(false);

/// Whether another Glint has the data folder ([`Hold::InUse`]). What this run would keep there for its next start is
/// then left as the other one has it.
#[must_use]
pub fn held_elsewhere() -> bool {
    ELSEWHERE.load(Ordering::Relaxed)
}

/// The lock in `data`, waited for up to `patience`. None when another Glint has it.
///
/// # Errors
///
/// When the folder can't be made, or nothing can be written in it.
pub(crate) fn take(data: &Path, patience: Duration) -> io::Result<Option<File>> {
    std::fs::create_dir_all(data)?;
    take_file(&data.join(LOCK), patience)
}

/// The file at `path`, open so that nobody else can open it like this, waited for up to `patience`. None when somebody
/// has it.
///
/// # Errors
///
/// When it can't be made or written.
pub(super) fn take_file(path: &Path, patience: Duration) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
    let start = Instant::now();
    loop {
        // Others may read it, so that the folder can be copied, but not open it to write, as this does.
        let opened = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(FILE_SHARE_READ.0)
            .open(path);
        match opened {
            // Windows opens a file to write on a write-protected stick as well, and refuses to change it.
            Ok(lock) => return lock.set_len(0).map(|()| Some(lock)),
            Err(error) if !crate::fsx::held_open(&error) => return Err(error),
            Err(_) if start.elapsed() >= patience => return Ok(None),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;

    #[test]
    fn one_glint_has_the_folder_and_it_can_be_copied_meanwhile() {
        let scratch = Scratch::new("lock");
        let data = scratch.path().join("data");
        let held = take(&data, Duration::ZERO).unwrap().expect("nobody else has it");
        assert!(
            take(&data, Duration::ZERO).unwrap().is_none(),
            "a second one is refused"
        );
        let copied = scratch.path().join("copied");
        std::fs::copy(data.join(LOCK), &copied).expect("a copy of the folder takes the lock's file along");
        drop(held);
        assert!(
            take(&data, Duration::ZERO).unwrap().is_some(),
            "and free again once it ended"
        );
    }

    #[test]
    fn a_glint_that_is_just_quitting_is_waited_for() {
        let scratch = Scratch::new("patience");
        let data = scratch.path().join("data");
        let held = take(&data, Duration::ZERO).unwrap().unwrap();
        let quitting = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(held);
        });
        assert!(take(&data, Duration::from_secs(20)).unwrap().is_some());
        quitting.join().unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_written_is_an_error_and_not_another_glint() {
        let scratch = Scratch::new("read-only");
        // A file where the folder would be: nothing can be made in it, whoever asks.
        std::fs::write(scratch.path().join("no folder"), "").unwrap();
        assert!(take(&scratch.path().join("no folder"), Duration::ZERO).is_err());
        // The folder is there, and Windows refuses to have its file written.
        let data = scratch.path().join("data");
        drop(take(&data, Duration::ZERO).unwrap());
        let read_only = |on| {
            let lock = data.join(LOCK);
            let mut access = std::fs::metadata(&lock).unwrap().permissions();
            access.set_readonly(on);
            std::fs::set_permissions(&lock, access).unwrap();
        };
        read_only(true);
        assert!(take(&data, Duration::ZERO).is_err());
        read_only(false);
        assert!(take(&data, Duration::ZERO).unwrap().is_some());
    }
}
