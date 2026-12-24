//! Files that another program put on the clipboard without a path, written where Windows' file engine can copy them from.

use super::extract::{self, Extraction};
use super::staging::{counted, in_lane};
use super::tree::clean_path;
use super::{Damage, Error, Failure, Skipped, StageProgress, Staged};
use crate::fsx::{NewItem, create_numbered_in};
use crate::host::ipc::Channel;
use glint_model::paths::into_text;
use glint_win::clipboard::{Promised, PromisedFile, has_promised_files};
use glint_win::{CallError, com, time};
use std::ffi::OsStr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use std::{fs, io, thread};

/// How often the clipboard is tried while another program has it open, and the wait before the next try.
const TRIES: usize = 10;
const WAIT: Duration = Duration::from_millis(50);

/// Whether there are any on the clipboard. Quick: it isn't opened.
#[must_use]
pub fn clipboard_promises() -> bool {
    has_promised_files()
}

/// Writes the files that another program put on the clipboard without a path (attachments copied in Outlook, what was
/// copied in a Remote Desktop window) into a new staging folder. Reports progress, and stops when the tab `lane` cancels.
/// Files that can't be had are left out and reported.
///
/// # Errors
///
/// When there are none, nothing could be had, they don't fit on the drive, or the tab cancels.
pub async fn clipboard_stage(lane: String, on_progress: Channel<StageProgress>) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| {
        // OLE changes a thread for good, so it isn't one of the pool's.
        let staged = thread::scope(|scope| scope.spawn(|| stage(cancel, &on_progress)).join());
        Ok(staged.unwrap_or(Err(Failure::Damaged(Damage::Senseless)))?)
    })
    .await
}

/// What [`clipboard_stage`] does, on a thread that it gives to OLE.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn stage(cancel: &AtomicBool, progress: &Channel<StageProgress>) -> Result<Staged, Failure> {
    com::ole().map_err(|error| refused(&error))?;
    let mut tries = 1;
    let promised = loop {
        match Promised::on_clipboard() {
            Err(_) if tries < TRIES => {
                tries += 1;
                thread::sleep(WAIT);
            }
            read => break read.map_err(|error| refused(&error))?,
        }
    };
    let folder = extract::new_folder(Extraction::Copy)?;
    let staged = write_all(&promised, &folder, cancel, progress);
    if staged.is_err() {
        extract::remove_tree(&folder);
    }
    staged
}

/// A call that failed, in Windows' words.
fn refused(error: &CallError) -> Failure {
    io::Error::other(error.message()).into()
}

/// Writes all that is `promised` into `folder`.
///
/// # Errors
///
/// The same as [`clipboard_stage`]'s.
fn write_all(
    promised: &Promised,
    folder: &Path,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    let files = promised.files();
    let mut sizes = files.iter().filter(|file| !file.dir).map(|file| file.size);
    // Nobody knows how much it is when one of them doesn't say its size.
    let bytes = sizes
        .try_fold(0_u64, |sum, size| Some(sum.saturating_add(size?)))
        .unwrap_or_default();
    extract::check_space(folder, bytes)?;
    let on = counted(bytes, cancel, progress);
    let (mut skipped, mut why) = (Vec::new(), None);
    for (at, file) in files.iter().enumerate() {
        match write(promised, at, file, folder, &on) {
            Ok(()) => {}
            Err(Failure::Cancelled) => return Err(Failure::Cancelled),
            Err(failure) => {
                skipped.push(Skipped {
                    path: into_text(&file.path),
                    reason: failure.to_string(),
                });
                why.get_or_insert(failure);
            }
        }
    }
    let made = fs::read_dir(folder)?.map(|made| Ok(into_text(made?.path())));
    let paths = made.collect::<io::Result<Vec<String>>>()?;
    if paths.is_empty() {
        return Err(why.unwrap_or(Failure::NotFound));
    }
    Ok(Staged {
        folder: into_text(folder),
        paths,
        skipped,
        bytes,
    })
}

/// Writes `file`, which is `promised` at `at` in the list, below `folder`, whatever its name leads to. It gets a number when
/// another one has its name, as two attachments can. `on` hears of the bytes and says whether to go on.
///
/// # Errors
///
/// When the program doesn't hand it over, it can't be written, or `on` says to stop.
fn write(
    promised: &Promised,
    at: usize,
    file: &PromisedFile,
    folder: &Path,
    on: &impl Fn(u64) -> bool,
) -> Result<(), Failure> {
    let path = clean_path(&into_text(&file.path));
    let path: Vec<&str> = path.iter().map(String::as_str).collect();
    if file.dir {
        return Ok(fs::create_dir_all(extract::inside(folder, &path)?)?);
    }
    let Some((name, above)) = path.split_last() else {
        return Ok(());
    };
    let above = extract::inside(folder, above)?;
    fs::create_dir_all(&above)?;
    let mut bytes = promised.open(at).map_err(|error| refused(&error))?;
    let dest = create_numbered_in(&above, OsStr::new(name), NewItem::File).map_err(io::Error::other)?;
    let modified = time::unix_ms_saturating(file.modified);
    extract::write_entry(&mut bytes, &dest, None, modified, false, &mut |written| on(written))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use glint_win::clipboard::testing::{promise, with_own_clipboard};
    use std::cell::RefCell;
    use std::sync::{Arc, Mutex};

    /// What is below `folder`, each path with what is in it, `None` for a folder.
    fn below(folder: &Path) -> Vec<(String, Option<String>)> {
        let found = RefCell::new(Vec::new());
        let mut folders = vec![folder.to_path_buf()];
        while let Some(next) = folders.pop() {
            for entry in fs::read_dir(next).expect("a folder").flatten() {
                let path = entry.path();
                let name = into_text(path.strip_prefix(folder).expect("below it"));
                found.borrow_mut().push((name, fs::read_to_string(&path).ok()));
                if path.is_dir() {
                    folders.push(path);
                }
            }
        }
        let mut found = found.into_inner();
        found.sort();
        found
    }

    #[test]
    fn files_without_a_path_are_written_into_a_folder_of_their_own() {
        let test = "archive::promised::tests::files_without_a_path_are_written_into_a_folder_of_their_own";
        with_own_clipboard(test, || {
            let _scratch = Scratch::new("promised");
            promise(&[
                ("Trip", None),
                ("Trip\\a.txt", Some(b"one")),
                ("a.txt", Some(b"two")),
                ("A.txt", Some(b"three")),
                ("..\\..\\out.txt", Some(b"four")),
                ("C:\\Trip\\con", Some(b"five")),
                ("..", Some(b"six")),
            ]);
            let heard = Arc::new(Mutex::new(Vec::new()));
            let steps = Arc::clone(&heard);
            let progress = Channel::new(move |step: StageProgress| {
                steps.lock().expect("no panic").push(step);
                Ok(())
            });
            let staged = stage(&AtomicBool::new(false), &progress).expect("the files");
            let file = |path: &str, text: &str| (path.to_owned(), Some(text.to_owned()));
            let folder = |path: &str| (path.to_owned(), None);
            assert_eq!(
                below(Path::new(&staged.folder)),
                [
                    file("A (2).txt", "three"),
                    folder("C_"),
                    folder("C_\\Trip"),
                    file("C_\\Trip\\_con", "five"),
                    folder("Trip"),
                    file("Trip\\a.txt", "one"),
                    file("a.txt", "two"),
                    file("out.txt", "four"),
                ]
            );
            assert_eq!((staged.paths.len(), staged.skipped.len()), (5, 0));
            assert_eq!(staged.bytes, 22, "of all that are listed");
            assert_eq!(
                heard.lock().expect("no panic").first(),
                Some(&StageProgress { done: 0, total: 22 })
            );

            // One that is stopped leaves nothing behind.
            let beside = Path::new(&staged.folder).parent().expect("the folder of the copies");
            let stopped = stage(&AtomicBool::new(true), &progress);
            assert!(matches!(stopped, Err(Failure::Cancelled)), "{stopped:?}");
            assert_eq!(fs::read_dir(beside).expect("a folder").count(), 1);

            // Nothing is there to paste.
            let mut clipboard = glint_win::clipboard::Clipboard::open().expect("the clipboard");
            clipboard.empty().expect("an empty clipboard");
            drop(clipboard);
            let none = stage(&AtomicBool::new(false), &progress);
            assert!(matches!(none, Err(Failure::NotFound)), "{none:?}");
        });
    }
}
