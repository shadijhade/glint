//! Writing a whole file without leaving it half written: a temp file next to it, swapped in.

use crate::{crash, fsx};
use glint_model::paths::MAX_NAME_UNITS;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

/// Writes a temp file next to `path` and swaps it in (`ReplaceFileW` keeps the original's attributes,
/// permissions and streams), so a write cut short by a full disk or a dropped share leaves the file
/// as it was. A folder that doesn't allow a new file gets a plain write. A swap refused while another program holds
/// the file is tried again, five tries in all. While it swaps, a reader can find no file, or be refused it, for a
/// moment: Glint's own files go through [`write_whole`].
///
/// # Errors
///
/// When the temp file can't be made or swapped in, or `path` isn't a file; a folder that refuses a new file gets a
/// plain write, whose error is returned.
pub fn replace_contents(path: &Path, content: &[u8]) -> io::Result<()> {
    replace_with(path, content)
}

/// [`replace_contents`] for what a function writes, too: a file too large to be held in memory.
///
/// # Errors
///
/// As [`replace_contents`], or when `content` can't be written.
pub(crate) fn replace_with<C: Contents>(path: &Path, content: C) -> Result<(), C::Error> {
    through_temp(path, content, |temp| {
        // A new file: there's nothing to replace (ReplaceFileW would fail), so the copy takes its name.
        let swapped = if path.exists() {
            glint_win::files::replace(path, temp)
        } else {
            fs::rename(temp, path)
        };
        Ok(swapped?)
    })
}

/// Writes one of Glint's own files the same way, but the temp file takes `path`'s name (`fs::rename`): a reader finds
/// the old file or the new one, never none, and several writers of one file all get through. What the old file had
/// besides its bytes (attributes, permissions, creation date, streams) is gone.
///
/// # Errors
///
/// As [`replace_contents`].
pub fn write_whole(path: &Path, content: &[u8]) -> io::Result<()> {
    through_temp(path, content, |temp| fs::rename(temp, path))
}

/// What [`through_temp`] writes into the temp file, which is bytes or a function that writes them.
pub(crate) trait Contents {
    /// What a write fails with.
    type Error: From<io::Error> + Transient;

    /// Writes the contents into the temp file, which is open to read too.
    ///
    /// # Errors
    ///
    /// When the contents can't be written.
    fn write_into(self, file: &mut fs::File) -> Result<(), Self::Error>;

    /// Writes the contents over `path` itself, for a folder that refuses a new file. None when they can't be.
    fn write_in_place(self, path: &Path) -> Option<Result<(), Self::Error>>;
}

impl Contents for &[u8] {
    type Error = io::Error;

    fn write_into(self, file: &mut fs::File) -> io::Result<()> {
        file.write_all(self)
    }

    fn write_in_place(self, path: &Path) -> Option<io::Result<()>> {
        Some(fs::write(path, self))
    }
}

/// A function that writes the temp file, as a new archive made from the one it replaces is written. It may read that
/// file while it writes, so it never writes over it.
impl<F, E> Contents for F
where
    F: FnOnce(&mut fs::File) -> Result<(), E>,
    E: From<io::Error> + Transient,
{
    type Error = E;

    fn write_into(self, file: &mut fs::File) -> Result<(), E> {
        self(file)
    }

    fn write_in_place(self, _: &Path) -> Option<Result<(), E>> {
        None
    }
}

/// An error that trying again may get past.
pub(crate) trait Transient {
    /// Whether trying again may get past it.
    fn is_transient(&self) -> bool;
}

/// A file that another program holds for a moment: a virus scanner, an indexer or another copy of Glint reading or
/// writing it.
impl Transient for io::Error {
    fn is_transient(&self) -> bool {
        use windows::Win32::Foundation::{
            ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION, ERROR_UNABLE_TO_REMOVE_REPLACED,
            ERROR_USER_MAPPED_FILE,
        };
        // A file open without sharing its deletion makes a move over it fail as denied.
        let held = [
            ERROR_SHARING_VIOLATION,
            ERROR_LOCK_VIOLATION,
            ERROR_ACCESS_DENIED,
            ERROR_UNABLE_TO_REMOVE_REPLACED,
            ERROR_USER_MAPPED_FILE,
        ];
        self.raw_os_error()
            .is_some_and(|code| held.iter().any(|held| held.0.cast_signed() == code))
    }
}

/// Writes `content` into a temp file next to `path`, then tries `swap`, which is given that file, up to five times
/// while it fails in a way that trying again may get past ([`Transient`]). When a second temp name is refused too, the
/// folder is taken to allow no new file, and `content` is written over `path` itself. A temp file that isn't written
/// in full or swapped in is removed, unless a failed swap took away the file at `path`, as `ReplaceFileW` can, and then
/// the temp file takes its place.
///
/// The swap is the caller's, because files differ in what they must keep:
///
/// - A file of the user's keeps what it had besides its bytes (attributes, permissions, creation date and streams,
///   marks among them), so [`replace_contents`] and adding to an archive swap by [`glint_win::files::replace`]. While
///   it swaps, a reader can find no file, or be refused it, for a moment.
/// - One of Glint's own files has nothing to keep besides its bytes, so [`write_whole`] swaps by `std::fs::rename`: a
///   reader finds the old file or the new one, never none, and a reader that has it open (sharing it for deletion, as
///   `std` opens files) doesn't stop the swap.
/// - A sidecar (`marks::beside`) is hidden first, then moved in by [`glint_win::files::move_replacing`], which waits
///   while a reader has the old one open rather than take its name from under that reader.
///
/// # Errors
///
/// As [`replace_contents`], or when `content` can't be written.
pub(crate) fn through_temp<C: Contents>(
    path: &Path,
    content: C,
    swap: impl Fn(&Path) -> Result<(), C::Error>,
) -> Result<(), C::Error> {
    let (temp, mut file) = match temp_beside(path) {
        Ok(temp) => temp,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            return content.write_in_place(path).unwrap_or_else(|| Err(e.into()));
        }
        Err(e) => return Err(e.into()),
    };
    let written = content.write_into(&mut file).and_then(|()| Ok(file.sync_all()?));
    drop(file);
    if let Err(e) = written {
        fsx::tidy(fs::remove_file(&temp));
        return Err(e);
    }
    swap_in(&temp, path, swap)
}

/// A new temp file next to `path`, for whoever writes it bit by bit and then has it take its place ([`swap_in`]).
///
/// # Errors
///
/// When Windows can't make it. A folder that allows no new file is a `PermissionDenied` error.
pub(crate) fn temp_beside(path: &Path) -> io::Result<(PathBuf, fs::File)> {
    let name = path.file_name().ok_or_else(|| io::Error::other("not a file"))?;
    // The first name that is free: one left by a run that ended mid-write, or held by another write of this file,
    // is passed over. Windows refuses a name whose file is pending deletion as denied, as it refuses every name in a
    // folder that allows no new file, so only a second refusal means the folder.
    let mut taken = 0;
    let mut refused = false;
    loop {
        let temp = path.with_file_name(temp_name(name, taken));
        match fs::File::create_new(&temp) {
            Ok(file) => return Ok((temp, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && taken < 99 => taken += 1,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && !refused && taken < 99 => {
                refused = true;
                taken += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// Has the file `temp`, which is written in full and closed, take the place of `path` by `swap`, as [`through_temp`]
/// says.
///
/// # Errors
///
/// The one of `swap`. `temp` is gone then, unless it is all there is of the file.
pub(crate) fn swap_in<E: From<io::Error> + Transient>(
    temp: &Path,
    path: &Path,
    swap: impl Fn(&Path) -> Result<(), E>,
) -> Result<(), E> {
    // A file that is gone before the swap was moved or deleted by another program, not taken by a failed swap.
    let existed = path.exists();
    let swapped = patiently(|| swap(temp));
    if swapped.is_err() {
        if !existed || path.exists() {
            fsx::tidy(fs::remove_file(temp));
        } else {
            // ReplaceFileW took the original but couldn't move the copy into its place
            // (ERROR_UNABLE_TO_MOVE_REPLACEMENT): the copy is all there is, so it's kept.
            if let Err(error) = fs::rename(temp, path) {
                crash::note(format_args!(
                    "couldn't move {} to {}: {error}",
                    temp.display(),
                    path.display()
                ));
            }
        }
    }
    swapped
}

/// Does `act`, up to five times while it fails in a way that trying again may get past ([`Transient`]).
///
/// # Errors
///
/// The one of the last try.
pub(crate) fn patiently<T, E: Transient>(act: impl Fn() -> Result<T, E>) -> Result<T, E> {
    let mut failed = 0;
    loop {
        match act() {
            Err(e) if e.is_transient() && failed < 4 => {
                failed += 1;
                thread::sleep(Duration::from_millis(20 * failed));
            }
            done => return done,
        }
    }
}

/// Opens a file by `open`, up to five times while another program holds it, as a virus scanner does for a moment. Unlike
/// [`patiently`] it takes a refused access for an answer: who may not read a file may not in a moment either.
///
/// # Errors
///
/// The one of the last try.
pub(crate) fn once_let_go<T>(open: impl Fn() -> io::Result<T>) -> io::Result<T> {
    struct Held(io::Error);
    impl Transient for Held {
        fn is_transient(&self) -> bool {
            fsx::held_open(&self.0)
        }
    }
    patiently(|| open().map_err(Held)).map_err(|Held(error)| error)
}

/// The name of the `taken`th temp file for a file named `name`: `.{name}.{pid}.{taken}.glint-tmp`, or
/// `.glint-{pid}-{taken}.tmp` when that would pass [`MAX_NAME_UNITS`], which no file can be named.
fn temp_name(name: &OsStr, taken: u32) -> OsString {
    let pid = std::process::id();
    let mut temp = OsString::from(".");
    temp.push(name);
    temp.push(format!(".{pid}.{taken}.glint-tmp"));
    if temp.encode_wide().count() > MAX_NAME_UNITS {
        return format!(".glint-{pid}-{taken}.tmp").into();
    }
    temp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_past_max_path_is_replaced_like_any_other() {
        let top = std::env::temp_dir().join(format!("glint-replace-{}", std::process::id()));
        let dir = top.join("d".repeat(120)).join("e".repeat(120));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f".repeat(40));
        assert!(file.as_os_str().len() > 260);
        replace_contents(&file, b"one").unwrap();
        // The second write finds a file to replace.
        replace_contents(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_temp_file_is_named_after_every_unit_of_the_file_name() {
        let top = std::env::temp_dir().join(format!("glint-replace-surrogates-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join(crate::testing::name_with("a", 0xD800, "b.txt"));
        let swapped = std::cell::RefCell::new(None);
        through_temp(&file, b"one".as_slice(), |temp| {
            *swapped.borrow_mut() = temp.file_name().map(OsString::from);
            fs::rename(temp, &file)
        })
        .unwrap();
        let mut temp = OsString::from(".");
        temp.push(file.file_name().unwrap());
        temp.push(format!(".{}.0.glint-tmp", std::process::id()));
        assert_eq!(swapped.into_inner(), Some(temp));
        assert_eq!(fs::read(&file).unwrap(), b"one");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_temp_name_that_would_pass_the_longest_name_is_short() {
        let pid = std::process::id();
        let long = |name: &str| OsString::from(format!(".{name}.{pid}.7.glint-tmp"));
        let short = OsString::from(format!(".glint-{pid}-7.tmp"));
        let room = MAX_NAME_UNITS - long("").len();
        for (name, temp) in [
            ("n".repeat(room), long(&"n".repeat(room))),
            ("n".repeat(room + 1), short.clone()),
            // Counted in UTF-16 units: 'é' is one, though two bytes in UTF-8, and '𝄞' is two.
            ("é".repeat(room), long(&"é".repeat(room))),
            ("𝄞".repeat(room / 2 + 1), short),
        ] {
            assert_eq!(temp_name(name.as_ref(), 7), temp, "{name}");
        }
    }

    #[test]
    fn a_file_with_a_name_near_the_longest_is_replaced_and_written_whole() {
        let top = std::env::temp_dir().join(format!("glint-replace-long-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        for units in [236, 240, MAX_NAME_UNITS] {
            let file = top.join(format!("{}.txt", "n".repeat(units - 4)));
            // A new file takes the temp file's name, then each write swaps one in.
            replace_contents(&file, b"new").unwrap();
            replace_contents(&file, b"replaced").unwrap();
            assert_eq!(fs::read(&file).unwrap(), b"replaced", "{units}");
            write_whole(&file, b"whole").unwrap();
            assert_eq!(fs::read(&file).unwrap(), b"whole", "{units}");
            assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
            fs::remove_file(&file).unwrap();
        }
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_function_writes_the_temp_file_from_the_file_it_replaces_and_a_failed_one_leaves_it_as_it_was() {
        let top = std::env::temp_dir().join(format!("glint-replace-function-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        fs::write(&file, b"old").unwrap();
        let replace = |temp: &Path| glint_win::files::replace(&file, temp);
        through_temp(
            &file,
            |temp: &mut fs::File| -> io::Result<()> {
                temp.write_all(&fs::read(&file)?)?;
                temp.write_all(b" and new")
            },
            replace,
        )
        .unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"old and new");
        let stopped = through_temp(
            &file,
            |temp: &mut fs::File| -> io::Result<()> {
                temp.write_all(b"half")?;
                Err(io::Error::other("stopped"))
            },
            replace,
        );
        assert!(stopped.is_err());
        assert_eq!(fs::read(&file).unwrap(), b"old and new");
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_temp_file_that_fails_never_takes_the_place_of_a_file_that_is_gone() {
        let top = std::env::temp_dir().join(format!("glint-replace-gone-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        let replace = |temp: &Path| glint_win::files::replace(&file, temp);
        let stopped = through_temp(
            &file,
            |temp: &mut fs::File| -> io::Result<()> {
                temp.write_all(b"half")?;
                Err(io::Error::other("stopped"))
            },
            replace,
        );
        assert!(stopped.is_err());
        assert!(!file.exists(), "a write cut short makes no file");
        fs::write(&file, b"old").unwrap();
        let moved = top.join("moved.txt");
        let swapped = through_temp(
            &file,
            |temp: &mut fs::File| -> io::Result<()> {
                // Another program moves the file away while the new one is written.
                fs::rename(&file, &moved)?;
                temp.write_all(b"new")
            },
            replace,
        );
        assert!(swapped.is_err());
        assert!(!file.exists(), "the file moved away isn't brought back");
        assert_eq!(fs::read(&moved).unwrap(), b"old");
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    /// A swap is tried again only while another program may hold the file. A failure another try can't get past is
    /// given back at once.
    #[test]
    fn only_a_swap_refused_for_a_held_file_is_tried_again() {
        use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
        let top = std::env::temp_dir().join(format!("glint-replace-tries-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        fs::write(&file, b"old").unwrap();
        let tries = std::cell::Cell::new(0);
        let failing = |error: fn() -> io::Error| {
            tries.set(0);
            let swapped = through_temp(&file, b"new".as_slice(), |_| {
                tries.set(tries.get() + 1);
                Err(error())
            });
            assert!(swapped.is_err());
            tries.get()
        };
        assert_eq!(
            failing(|| io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION.0.cast_signed())),
            5
        );
        assert_eq!(failing(|| io::ErrorKind::InvalidData.into()), 1);
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_temp_file_left_by_an_earlier_run_is_passed_over() {
        let top = std::env::temp_dir().join(format!("glint-replace-left-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        // What a run that ended mid-write leaves, when a later run gets its process id.
        let left = top.join(format!(".f.txt.{}.0.glint-tmp", std::process::id()));
        fs::write(&left, b"half").unwrap();
        replace_contents(&file, b"one").unwrap();
        replace_contents(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        assert_eq!(
            fs::read(&left).unwrap(),
            b"half",
            "it may be another write's: left alone"
        );
        assert_eq!(fs::read_dir(&top).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&top);
    }

    /// A temp name whose file is pending deletion, because a program still holds it open, is refused as denied, as a
    /// folder that allows no new file is. The next name is free, so the file is still swapped in whole.
    #[test]
    fn a_temp_name_pending_deletion_is_passed_over() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_DELETE_ON_CLOSE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        };
        let top = std::env::temp_dir().join(format!("glint-replace-pending-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        fs::write(&file, b"old").unwrap();
        let first = top.join(temp_name(OsStr::new("f.txt"), 0));
        let share = (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0;
        let deleting = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(share)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(&first)
            .unwrap();
        // Another program has it open too, so the close that deletes it leaves its name pending deletion until that
        // program lets go, as a delete on FAT32, exFAT or many shares does.
        let holder = fs::OpenOptions::new()
            .read(true)
            .share_mode(share)
            .open(&first)
            .unwrap();
        drop(deleting);
        assert_eq!(
            fs::File::create_new(&first).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied,
            "a name pending deletion is refused as denied"
        );
        let swapped = std::cell::RefCell::new(None);
        through_temp(&file, b"new".as_slice(), |temp| {
            *swapped.borrow_mut() = temp.file_name().map(OsString::from);
            fs::rename(temp, &file)
        })
        .unwrap();
        assert_eq!(swapped.into_inner(), Some(temp_name(OsStr::new("f.txt"), 1)));
        assert_eq!(fs::read(&file).unwrap(), b"new");
        drop(holder);
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    /// A folder that allows no new file refuses every temp name, so after the second the file is written in place.
    #[test]
    fn a_folder_that_allows_no_new_file_has_the_file_written_in_place() {
        let top = std::env::temp_dir().join(format!("glint-replace-shut-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        fs::write(&file, b"old").unwrap();
        // Everyone (S-1-1-0) is refused making a file in the folder, but not writing the one there.
        crate::testing::icacls(&top, &["/deny", "*S-1-1-0:(WD)"]);
        let swaps = std::cell::Cell::new(0);
        let written = through_temp(&file, b"new".as_slice(), |temp| {
            swaps.set(swaps.get() + 1);
            fs::rename(temp, &file)
        });
        // Allowed again before anything is checked, so a failure leaves nothing that can't be deleted.
        crate::testing::icacls(&top, &["/remove:d", "*S-1-1-0"]);
        written.unwrap();
        assert_eq!(swaps.get(), 0, "no temp file was made to swap in");
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_file_held_for_a_moment_is_replaced_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let top = std::env::temp_dir().join(format!("glint-replace-held-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        fs::write(&file, b"old").unwrap();
        // As a virus scanner or an indexer opens it: others may read it, none may replace it.
        let scanner = || {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&file)
                .unwrap()
        };
        let held = scanner();
        let holder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            drop(held);
        });
        replace_contents(&file, b"new").unwrap();
        holder.join().unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"new");

        // Held for good: it gives up, and the file is as it was.
        let held = scanner();
        assert!(replace_contents(&file, b"newer").is_err());
        drop(held);
        assert_eq!(fs::read(&file).unwrap(), b"new");
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }

    #[test]
    fn a_file_written_whole_is_there_for_every_reader_while_two_write_it() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let top = std::env::temp_dir().join(format!("glint-whole-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(&top).unwrap();
        let file = &top.join("f.txt");
        let (one, two) = (vec![b'1'; 4096], vec![b'2'; 8192]);
        write_whole(file, &one).unwrap();
        let done = AtomicBool::new(false);
        thread::scope(|s| {
            // As another copy of Glint reads the ledger. While a rename swaps the new file in, the name can point at
            // no file for a moment, and Windows can refuse a read that lands then ("Access is denied"); the ledger
            // looks again in both cases (`SWAP_GAP` in marks/ledger.rs), and so does this. What a read does get is
            // always the old file or the new one, whole.
            let watcher = s.spawn(|| {
                let mut looks = 0;
                while !done.load(Ordering::Relaxed) {
                    let got = match fs::read(file) {
                        Err(e) if matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound) => {
                            continue;
                        }
                        read => read.unwrap(),
                    };
                    assert!(
                        got == one || got == two,
                        "the old file or the new one, never half of one"
                    );
                    looks += 1;
                }
                looks
            });
            let writers = [&one, &two].map(|bytes| s.spawn(move || (0..50).try_for_each(|_| write_whole(file, bytes))));
            let wrote = writers.map(|w| w.join().unwrap());
            done.store(true, Ordering::Relaxed);
            assert!(watcher.join().unwrap() > 0);
            for w in wrote {
                w.unwrap();
            }
        });
        assert_eq!(fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = fs::remove_dir_all(&top);
    }
}
