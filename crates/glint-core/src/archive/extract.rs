//! Where extracted entries go, and writing them there. Everything lands under one folder in the user's temp folder,
//! `%TEMP%\Glint\archives`:
//!
//! - `s<pid>-<n>`: this run's copies, for previews, thumbnails, opening a file, archives inside archives, and copies to
//!   the other pane on their way through Windows' file engine. A lock file in it, held open while the app runs, keeps
//!   another running Glint from deleting it. It goes when the app closes; whatever was still open elsewhere then goes
//!   the next time it starts.
//! - `out\<time>-<n>`: copies put on the clipboard or dragged out, which another app reads after Glint has handed them
//!   over. They go once they're no longer on the clipboard: the next time Glint starts, or an hour after they were
//!   made, when the next one is. If the clipboard can't be read then, they stay until the next time.

use super::{Bomb, Damage, Failure};
use glint_model::format::now_ms;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

/// Disk space left free on the drive an extraction writes to.
pub(crate) const SPACE_MARGIN: u64 = 1 << 30;

#[cfg(not(test))]
fn root() -> PathBuf {
    std::env::temp_dir().join("Glint").join("archives")
}

/// Tests extract into a folder of the test process's own, never the app's, and it goes once no test
/// is running (see `testing::Scratch`).
#[cfg(test)]
fn root() -> PathBuf {
    std::env::temp_dir().join(format!("glint-archive-test-temp-{}", std::process::id()))
}

struct Session {
    path: PathBuf,
    /// Held open without sharing for as long as the app runs: see the module's comment.
    _lock: File,
}

/// This run's folder, made once so that its lock file stays held until the process ends.
static SESSION: OnceLock<Result<Session, Arc<io::Error>>> = OnceLock::new();
/// Numbers the folders that [`new_folder`] and [`new_out_folder`] make, so that no two in this run get the same name.
static SEQ: AtomicU64 = AtomicU64::new(0);

/// This run's folder for extractions, made on first use.
///
/// # Errors
///
/// When the folder or its lock file can't be made. The first attempt's error is kept and returned every time.
fn session() -> Result<&'static Path, Failure> {
    let session = SESSION.get_or_init(|| {
        let path = root().join(format!("s{}-{}", std::process::id(), now_ms()));
        let made = fs::create_dir_all(&path).and_then(|()| lock_file(&path.join("lock")));
        made.map(|lock| Session { path, _lock: lock }).map_err(Arc::new)
    });
    session
        .as_ref()
        .map(|s| s.path.as_path())
        .map_err(|e| Failure::Io(Arc::clone(e)))
}

/// Creates the lock file at `path`, which nothing else may open while it is, so that a sweep can tell this
/// run's folder is in use.
///
/// # Errors
///
/// When `path` can't be created or opened without sharing.
#[cfg(not(test))]
fn lock_file(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(0)
        .open(path)
}

/// Tests delete their whole temp folder when they're done, lock included.
///
/// # Errors
///
/// When `path` can't be created.
#[cfg(test)]
fn lock_file(path: &Path) -> io::Result<File> {
    File::create(path)
}

/// What an extraction is for, which names the folder of this run's folder that [`new_folder`] makes its folder in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extraction {
    /// Files staged for a copy made in Glint, on their way through Windows' file engine.
    Copy,
    /// A file to open, preview or make a thumbnail of.
    Open,
    /// An archive inside an archive.
    Nested,
}

impl Extraction {
    /// The name of its folder in this run's folder.
    fn folder(self) -> &'static str {
        match self {
            Self::Copy => "copy",
            Self::Open => "open",
            Self::Nested => "nested",
        }
    }
}

/// A new empty folder for one extraction, in this run's folder for `extraction` (see the module's comment).
///
/// # Errors
///
/// When this run's folder or the new folder can't be made.
pub(crate) fn new_folder(extraction: Extraction) -> Result<PathBuf, Failure> {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = session()?.join(extraction.folder()).join(n.to_string());
    fs::create_dir_all(&path)?;
    Ok(path)
}

/// A new empty folder under `out` for copies handed to other apps, which outlasts the run.
///
/// # Errors
///
/// When the folder can't be made.
pub(crate) fn new_out_folder() -> Result<PathBuf, Failure> {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let path = root().join("out").join(format!("{}-{n}", now_ms()));
    fs::create_dir_all(&path)?;
    Ok(path)
}

/// Whether `path` is one of the folders extractions go to (or in one), so it may be deleted.
pub(crate) fn is_ours(path: &Path) -> bool {
    let root = root();
    path.starts_with(&root) && path != root && !path.components().any(|c| matches!(c, Component::ParentDir))
}

/// Deletes a folder (or file) and everything in it, read-only copies included. What's in use
/// elsewhere stays, to go another time.
pub(crate) fn remove_tree(path: &Path) {
    if fs::remove_dir_all(path).is_ok() || !path.exists() {
        return;
    }
    // Read-only files (copies opened in other apps are made read-only) need that cleared first.
    let mut stack = vec![path.to_path_buf()];
    while let Some(at) = stack.pop() {
        if let Ok(meta) = fs::symlink_metadata(&at) {
            if meta.is_dir() {
                if let Ok(entries) = fs::read_dir(&at) {
                    stack.extend(entries.flatten().map(|e| e.path()));
                }
            } else {
                crate::queue::clear_read_only(&at);
            }
        }
    }
    crate::fsx::tidy(fs::remove_dir_all(path));
}

/// At start, off the UI's way: deletes what earlier runs left (those that aren't running any more),
/// and copies handed to other apps that aren't on the clipboard.
pub(crate) fn sweep() {
    let root = root();
    let Ok(entries) = fs::read_dir(&root) else { return };
    let ours = SESSION.get().and_then(|s| s.as_ref().ok()).map(|s| s.path.as_path());
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == "out" {
            sweep_out(Duration::ZERO);
        } else if name.as_encoded_bytes().starts_with(b"s") && Some(path.as_path()) != ours {
            // The lock only goes when its run has ended.
            if fs::remove_file(path.join("lock")).is_ok() || !path.join("lock").exists() {
                remove_tree(&path);
            }
        }
    }
}

/// Deletes copies handed to other apps that are older than `age` and not on the clipboard. When the clipboard can't be
/// read, any of them may be on it, so they all stay for a later sweep.
pub(crate) fn sweep_out(age: Duration) {
    let Ok(entries) = fs::read_dir(root().join("out")) else {
        return;
    };
    let now = SystemTime::now();
    let is_old = |entry: &fs::DirEntry| {
        let modified = entry.metadata().and_then(|m| m.modified());
        modified.map_or(true, |t| now.duration_since(t).unwrap_or_default() >= age)
    };
    let old: Vec<PathBuf> = entries.flatten().filter(is_old).map(|entry| entry.path()).collect();
    // The clipboard is read only when something may be deleted: no other program can open it meanwhile.
    if old.is_empty() {
        return;
    }
    let Ok(on_clipboard) = crate::shell::clipboard_paths() else {
        return;
    };
    for copy in old {
        if !on_clipboard.iter().any(|p| Path::new(p).starts_with(&copy)) {
            remove_tree(&copy);
        }
    }
}

/// When the app closes: this run's copies go (what's still open in another app stays, for the next
/// start to delete).
pub(crate) fn finish() {
    if let Some(Ok(session)) = SESSION.get() {
        for entry in fs::read_dir(&session.path).into_iter().flatten().flatten() {
            if entry.file_name() != "lock" {
                remove_tree(&entry.path());
            }
        }
    }
}

/// Free space on the drive `dir` is on.
pub(crate) fn free_space(dir: &Path) -> Option<u64> {
    glint_win::volumes::space(dir).ok().map(|space| space.available)
}

/// Fails unless `bytes` fit on the drive `dir` is on, with room to spare.
///
/// # Errors
///
/// `Failure::NoSpace` when `bytes` and a margin don't fit in the free space of the drive.
pub(crate) fn check_space(dir: &Path, bytes: u64) -> Result<(), Failure> {
    match free_space(dir) {
        Some(free) if bytes.saturating_add(SPACE_MARGIN) > free => Err(Failure::NoSpace { need: bytes, free }),
        _ => Ok(()),
    }
}

/// Writes one entry's bytes from `reader` to a new file at `dest`, never more than the `declared`
/// size the archive gave (a bomb could claim one size and unpack to far more) and failing if it
/// gives fewer. `progress` gets the bytes as they're written and stops the copy by returning false.
/// The file gets the entry's date, and is made read-only when it's a copy for opening. On any
/// failure, the partial file is deleted.
///
/// # Errors
///
/// When `dest` can't be made or written, `reader` fails or gives more or fewer bytes than `declared`, or `progress`
/// returns false (`Failure::Cancelled`).
pub(crate) fn write_entry(
    reader: &mut dyn Read,
    dest: &Path,
    declared: u64,
    modified: i64,
    read_only: bool,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Failure> {
    let result = (|| {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(dest)?;
        let mut buf = vec![0u8; 256 << 10];
        let mut written = 0u64;
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(read_failure(e)),
            };
            written += n as u64;
            if written > declared {
                return Err(Failure::Bomb(Bomb::MoreThanSaid));
            }
            #[expect(clippy::indexing_slicing, reason = "a read gives at most `buf.len()` bytes")]
            file.write_all(&buf[..n])?;
            if !progress(n as u64) {
                return Err(Failure::Cancelled);
            }
        }
        if written != declared {
            return Err(Failure::Damaged(Damage::EndsAfter { written, declared }));
        }
        if modified > 0
            && let Err(error) =
                file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_millis(modified.cast_unsigned()))
        {
            crate::crash::note(format_args!("couldn't set the date of {}: {error}", dest.display()));
        }
        drop(file);
        if read_only {
            make_read_only(dest)?;
        }
        Ok(())
    })();
    if result.is_err() {
        crate::fsx::tidy(fs::remove_file(dest));
    }
    result
}

/// Makes a copy read-only, as what is in an archive is: a program that opens it then doesn't save into a file that goes.
///
/// # Errors
///
/// When Windows doesn't let the file's attributes be read or changed.
pub(super) fn make_read_only(copy: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(copy)?.permissions();
    permissions.set_readonly(true);
    fs::set_permissions(copy, permissions)
}

/// What a read error from a decompressor means, judged by what the error is and never by its words: the failure that
/// one of Glint's readers failed with ([`Failure::into_io`]) is that failure, a 7z entry whose CRC doesn't match is
/// damaged, and so is any other data that doesn't decompress. The rest is a failure to read the file.
pub(super) fn read_failure(e: io::Error) -> Failure {
    let e = match e.downcast::<Failure>() {
        Ok(failure) => return failure,
        Err(e) => e,
    };
    let sevenz = e
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<sevenz_rust2::Error>());
    if matches!(sevenz, Some(sevenz_rust2::Error::ChecksumVerificationFailed)) {
        return Failure::Damaged(Damage::Checksum);
    }
    if matches!(
        e.kind(),
        io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other
    ) {
        // A decompressor's complaint ("corrupt deflate stream"), kept in brackets for whoever needs it.
        Failure::Damaged(Damage::EntryUndecompressable(e.to_string()))
    } else {
        Failure::Io(Arc::new(e))
    }
}

/// `dest` joined below `root` from names that are already safe (see `tree::clean_name`), checked
/// once more: nothing may land outside the folder it's extracted to.
///
/// # Errors
///
/// When a name isn't a single plain file or folder name.
pub(crate) fn inside(root: &Path, names: &[&str]) -> Result<PathBuf, Failure> {
    let mut path = root.to_path_buf();
    for name in names {
        let part = Path::new(name);
        let mut parts = part.components();
        if !matches!((parts.next(), parts.next()), (Some(Component::Normal(_)), None)) {
            return Err(Failure::Damaged(Damage::UnsafeName(name.to_string())));
        }
        path.push(part);
    }
    Ok(path)
}

#[cfg(test)]
pub(crate) mod testing {
    use super::{remove_tree, root};
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    /// How many tests are running with a `Scratch` folder: when the last one ends, what the test
    /// process extracted goes too. One that starts meanwhile waits for that to finish.
    static RUNNING: Mutex<usize> = Mutex::new(0);

    /// A fresh folder for one test, deleted when the test ends, pass or fail.
    pub(crate) struct Scratch(PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Scratch {
            let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
            let dir = std::env::temp_dir().join(format!("glint-archive-test-{name}-{}", std::process::id()));
            remove_tree(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            *running += 1;
            Scratch(dir)
        }
    }

    impl std::ops::Deref for Scratch {
        type Target = Path;
        fn deref(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            remove_tree(&self.0);
            let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
            *running -= 1;
            if *running == 0 {
                remove_tree(&root());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Scratch;
    use super::*;
    use glint_win::clipboard::{Clipboard, testing::with_own_clipboard};

    /// A read error is judged by what it is, never by the words in its message: a message that only mentions a
    /// password or a checksum, as a name in it can, is none of those.
    #[test]
    fn a_read_error_is_judged_by_its_kind_not_its_words() {
        let denied = read_failure(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "access to the password list is denied",
        ));
        assert!(
            matches!(&denied, Failure::Io(e) if e.kind() == io::ErrorKind::PermissionDenied),
            "{denied:?}"
        );
        let full = read_failure(io::Error::new(
            io::ErrorKind::StorageFull,
            "no room left for crc-tables.bin",
        ));
        assert!(
            matches!(&full, Failure::Io(e) if e.kind() == io::ErrorKind::StorageFull),
            "{full:?}"
        );
        // What Glint's own readers fail with comes back as it is, whatever its words.
        let wrong = Failure::WrongPassword(String::new()).into_io();
        assert!(matches!(read_failure(wrong), Failure::WrongPassword(at) if at.is_empty()));
        let bomb = || Failure::Bomb(Bomb::ThousandTimes).into_io();
        assert!(matches!(read_failure(bomb()), Failure::Bomb(Bomb::ThousandTimes)));
        assert!(
            matches!(Failure::from(bomb()), Failure::Bomb(_)),
            "and so for any I/O error"
        );
        // A 7z entry's CRC, which sevenz-rust2 gives as its own error.
        let crc = io::Error::other(sevenz_rust2::Error::ChecksumVerificationFailed);
        assert!(matches!(read_failure(crc), Failure::Damaged(Damage::Checksum)));
        // Data a decompressor refuses is damage, with its complaint kept.
        let complaint = "corrupt deflate stream";
        let failure = read_failure(io::Error::new(io::ErrorKind::InvalidData, complaint));
        assert!(
            matches!(&failure, Failure::Damaged(Damage::EntryUndecompressable(why)) if why.contains(complaint)),
            "{failure:?}"
        );
    }

    #[test]
    fn writes_exactly_what_the_archive_declares() {
        let dir = Scratch::new("write");
        let dest = dir.join("sub").join("a.txt");
        let mut seen = 0;
        write_entry(&mut &b"hello"[..], &dest, 5, 1_700_000_000_000, true, &mut |n| {
            seen += n;
            true
        })
        .unwrap();
        assert_eq!((fs::read(&dest).unwrap(), seen), (b"hello".to_vec(), 5));
        assert!(fs::metadata(&dest).unwrap().permissions().readonly());
        let modified = fs::metadata(&dest)
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_millis();
        assert_eq!(modified, 1_700_000_000_000);
        // More than declared: a bomb's trick. Fewer: damaged. Either way nothing's left behind.
        let more = dir.join("more.bin");
        assert!(matches!(
            write_entry(&mut &[0u8; 10][..], &more, 4, 0, false, &mut |_| true),
            Err(Failure::Bomb(_))
        ));
        assert!(!more.exists());
        assert!(matches!(
            write_entry(&mut &[0u8; 3][..], &more, 4, 0, false, &mut |_| true),
            Err(Failure::Damaged(_))
        ));
        assert!(matches!(
            write_entry(&mut &[0u8; 4][..], &more, 4, 0, false, &mut |_| false),
            Err(Failure::Cancelled)
        ));
        assert!(!more.exists());
        remove_tree(&dir);
        assert!(!dir.exists(), "read-only copies are deleted too");
    }

    #[test]
    fn each_extraction_gets_a_new_folder_in_its_own_folder_of_this_run() {
        // Held so that what this test extracts goes once the last test that extracts ends.
        let _scratch = Scratch::new("new-folder");
        let kinds = [
            (Extraction::Copy, "copy"),
            (Extraction::Open, "open"),
            (Extraction::Nested, "nested"),
        ];
        for (extraction, name) in kinds {
            let (first, second) = (new_folder(extraction).unwrap(), new_folder(extraction).unwrap());
            assert_ne!(first, second);
            assert!(first.is_dir() && second.is_dir());
            assert_eq!(first.parent(), Some(session().unwrap().join(name).as_path()));
        }
    }

    /// What the clipboard holds isn't known while another program has it open: the program may have emptied it to put
    /// the same files back.
    #[test]
    fn a_copy_for_other_apps_stays_while_it_may_be_on_the_clipboard() {
        with_own_clipboard(
            "archive::extract::tests::a_copy_for_other_apps_stays_while_it_may_be_on_the_clipboard",
            || {
                let _scratch = Scratch::new("sweep");
                let (copied, dragged) = (new_out_folder().unwrap(), new_out_folder().unwrap());
                let earlier_run = root().join("s1-1");
                fs::create_dir_all(earlier_run.join("open")).unwrap();
                let files = [copied.join("a.txt")];

                let mut clipboard = Clipboard::open().unwrap();
                clipboard.empty().unwrap();
                clipboard.put_files(&files).unwrap();
                sweep();
                assert!(copied.exists() && dragged.exists(), "another program has it open");
                assert!(!earlier_run.exists(), "the clipboard has no say in this");
                clipboard.empty().unwrap();
                sweep();
                assert!(
                    copied.exists() && dragged.exists(),
                    "it has been emptied, and is still open"
                );
                clipboard.put_files(&files).unwrap();
                drop(clipboard);

                sweep();
                assert!(copied.exists(), "it is on the clipboard");
                assert!(!dragged.exists(), "it isn't");
                Clipboard::open().unwrap().empty().unwrap();
                sweep();
                assert!(!copied.exists(), "nothing is");
            },
        );
    }

    #[test]
    fn the_free_space_of_a_folder_past_max_path_is_known() {
        let dir = Scratch::new("long");
        let long = dir.join("a".repeat(120)).join("b".repeat(120)).join("c".repeat(40));
        fs::create_dir_all(&long).unwrap();
        assert!(long.as_os_str().len() > 260);
        assert!(free_space(&long).is_some_and(|free| free > 0));
    }

    #[test]
    fn keeps_extraction_inside_its_folder() {
        let root = Path::new(r"C:\x");
        assert_eq!(inside(root, &["a", "b.txt"]).unwrap(), Path::new(r"C:\x\a\b.txt"));
        assert!(inside(root, &[".."]).is_err());
        assert!(inside(root, &["a\\..\\.."]).is_err());
        assert!(inside(root, &["C:\\Windows"]).is_err());
        assert!(inside(root, &["\\\\server\\share"]).is_err());
        assert!(inside(root, &[""]).is_err());
    }

    #[test]
    fn deletes_only_its_own_folders() {
        assert!(is_ours(&root().join("out").join("1-2")));
        assert!(!is_ours(&root()));
        assert!(!is_ours(&root().join("..").join("x")));
        assert!(!is_ours(Path::new(r"C:\Users")));
    }
}
