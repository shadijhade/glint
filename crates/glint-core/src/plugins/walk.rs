//! Going through all that is below a folder, for what a plugin's code wants to know of it.

use super::files::verbatim;
use crate::fsx::{Entry, read_dir};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

/// How many folders are read at once. A disk reads several of them faster than one after another.
const AT_ONCE: usize = 4;

/// The folders that are left to read.
#[derive(Debug, Default)]
struct Left {
    folders: Vec<PathBuf>,
    /// How many are being read. What is in them may be more to read.
    busy: usize,
}

/// Gives `look` each folder from `root` down, with what is in it or why that can't be read, on several threads at once and
/// in no order. It answers which of the folders in there to read too, or `None` when it wants no more. Whether it was given
/// all of them comes back.
pub(super) fn walk(root: PathBuf, look: impl Fn(&Path, io::Result<Vec<Entry>>) -> Option<Vec<PathBuf>> + Sync) -> bool {
    let left = Mutex::new(Left {
        folders: vec![root],
        ..Left::default()
    });
    let changed = Condvar::new();
    // Whether nobody wants more. Said without the lock: the other threads take it three times a folder, and the one
    // that waited for its turn to say so let them read on meanwhile.
    let is_over = AtomicBool::new(false);
    let read = || {
        while let Some(folder) = next(&left, &changed, &is_over) {
            // Dropped once the folder is read, whatever becomes of that, or the others would wait for good.
            let _busy = Busy {
                left: &left,
                changed: &changed,
            };
            match look(&folder, read_dir(&verbatim(&folder))) {
                Some(inside) => lock(&left).folders.extend(inside),
                None => is_over.store(true, Ordering::SeqCst),
            }
        }
    };
    thread::scope(|scope| {
        // This thread reads too, so one that can't start only leaves more to the others.
        for _ in 1..AT_ONCE {
            let thread = thread::Builder::new().name("plugin-walk".into());
            if thread.spawn_scoped(scope, read).is_err() {
                break;
            }
        }
        read();
    });
    !is_over.load(Ordering::SeqCst)
}

/// The next folder to read, once there is one. `None` when there is none any more.
fn next(left: &Mutex<Left>, changed: &Condvar, is_over: &AtomicBool) -> Option<PathBuf> {
    let mut now = lock(left);
    loop {
        if is_over.load(Ordering::SeqCst) {
            return None;
        }
        if let Some(folder) = now.folders.pop() {
            now.busy += 1;
            return Some(folder);
        }
        if now.busy == 0 {
            return None;
        }
        now = changed.wait(now).unwrap_or_else(PoisonError::into_inner);
    }
}

fn lock(left: &Mutex<Left>) -> MutexGuard<'_, Left> {
    left.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A folder while it is read.
struct Busy<'a> {
    left: &'a Mutex<Left>,
    changed: &'a Condvar,
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(self.left).busy -= 1;
        self.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The folders in what is there.
    fn folders(folder: &Path, entries: &[Entry]) -> Vec<PathBuf> {
        let folders = entries.iter().filter(|entry| entry.dir);
        folders.map(|entry| folder.join(&entry.name)).collect()
    }

    #[test]
    fn each_folder_is_looked_at_once() {
        let scratch = Scratch::new("walk-all");
        for inside in ["a/b/c", "a/d", "e"] {
            fs::create_dir_all(scratch.path().join(inside)).unwrap();
            fs::write(scratch.path().join(inside).join("file.txt"), "").unwrap();
        }
        let seen = Mutex::new(Vec::new());
        let is_whole = walk(scratch.path().to_path_buf(), |folder, entries| {
            let entries = entries.unwrap();
            seen.lock().unwrap().push((folder.to_path_buf(), entries.len()));
            Some(folders(folder, &entries))
        });
        assert!(is_whole);
        let mut seen = seen.into_inner().unwrap();
        seen.sort();
        let there = [("", 2), ("a", 2), (r"a\b", 1), (r"a\b\c", 1), (r"a\d", 1), ("e", 1)];
        let there = there.map(|(inside, items)| {
            let folder = if inside.is_empty() {
                scratch.path().to_path_buf()
            } else {
                scratch.path().join(inside)
            };
            (folder, items)
        });
        assert_eq!(seen, there);
    }

    #[test]
    fn nothing_more_is_read_once_nobody_wants_it() {
        let scratch = Scratch::new("walk-over");
        for number in 0..50 {
            fs::create_dir_all(scratch.path().join(format!("{number}/inside"))).unwrap();
        }
        let looked = AtomicUsize::new(0);
        let is_whole = walk(scratch.path().to_path_buf(), |folder, entries| {
            let is_enough = looked.fetch_add(1, Ordering::SeqCst) == 5;
            (!is_enough).then(|| folders(folder, &entries.unwrap()))
        });
        assert!(!is_whole);
        assert!(looked.load(Ordering::SeqCst) <= 6 + AT_ONCE);
    }

    #[test]
    fn a_folder_that_cant_be_read_is_told_of() {
        let scratch = Scratch::new("walk-gone");
        let kinds = Mutex::new(Vec::new());
        let is_whole = walk(scratch.path().join("none"), |_, entries| {
            kinds
                .lock()
                .unwrap()
                .push(entries.map(drop).map_err(|error| error.kind()));
            Some(Vec::new())
        });
        assert!(is_whole);
        assert_eq!(kinds.into_inner().unwrap(), [Err(io::ErrorKind::NotFound)]);
    }
}
