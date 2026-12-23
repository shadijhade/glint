//! A portable Glint (#82): a copy in a folder of its own that keeps everything it saves in `data`, beside the program.
//! That folder is then all there is of it: a copy of it is a backup, and on a stick it goes from PC to PC.
//!
//! A file named `.portable` beside the program makes a copy portable. It is looked for once, the first time anything
//! asks. Such a copy leaves the PC as it is: no entries of File Explorer's, no Start with Windows, nothing changed about
//! the instant search service, and a temp folder of its own that goes with it. It runs beside an installed Glint, and
//! neither reads what the other keeps.

use crate::fsx::lowercase;
use crate::host::PathResolver;
use crate::media_tools::seahash;
use glint_model::store::{Anchors, Volume};
use glint_win::network::mapped_share;
use glint_win::shell::KnownFolder;
use glint_win::volumes::{DriveType, drive_type, volume_guid, volume_serial};
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The file that makes a copy portable, and the same as it comes out where Windows hides the extensions of files. What
/// is in it is never read.
const MARKS: [&str; 2] = [".portable", ".portable.txt"];
/// The file of [`LOCK`], which every start of a portable copy leaves in its data folder: one that lost its mark stays
/// portable, so that its settings don't seem to be gone. No other program that keeps a `data` folder has it.
const STARTED: &str = r"data\glint.lock";
/// Any of these beside the program says that an installer looks after the copy: the setup program's uninstaller, or
/// Scoop's record of what it installed (since its 0.6, and before).
const INSTALLED: [&str; 3] = ["uninstall.exe", "scoop-install.json", "install.json"];

/// A portable copy: its folder, and what goes by it.
#[derive(Debug, PartialEq, Eq)]
struct Portable {
    /// The program's folder.
    folder: PathBuf,
    /// Where it keeps what it saves.
    data: PathBuf,
    /// What tells it from every other Glint of this user: a digest of its folder's path.
    name: String,
}

/// What a copy is, as far as this module goes.
#[derive(Debug, PartialEq, Eq)]
enum Copy {
    /// One that keeps its data where Windows has programs keep it.
    Plain,
    /// The same, although the mark is beside it: an installer looks after its folder.
    MarkIgnored,
    Portable(Portable),
}

impl Copy {
    /// What the program at `exe` is, by what is beside it. The setup program's copy isn't portable whatever is there:
    /// Windows would still start it by the entries it has in File Explorer and at sign-in. Neither is Scoop's, which puts
    /// each version in a new folder and leaves `data` in the old one, to be deleted with it.
    fn of(exe: &Path) -> Self {
        let beside = |name: &&str| exe.with_file_name(name).exists();
        let marked = MARKS.iter().any(beside);
        if !marked && !beside(&STARTED) {
            return Self::Plain;
        }
        if looked_after(exe) {
            return if marked { Self::MarkIgnored } else { Self::Plain };
        }
        let Some(folder) = exe.parent() else {
            return Self::Plain;
        };
        // One name however the folder was reached: a mapped drive's letter, another case.
        let one_way = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let digest = seahash(lowercase(one_way.as_os_str()).as_encoded_bytes());
        Self::Portable(Portable {
            folder: folder.to_path_buf(),
            data: folder.join("data"),
            name: format!("portable-{digest:016x}"),
        })
    }
}

/// Whether an installer looks after the program at `exe`: the setup program or Scoop.
#[must_use]
pub fn looked_after(exe: &Path) -> bool {
    INSTALLED.iter().any(|name| exe.with_file_name(name).exists())
}

/// What this program's copy is. The Microsoft Store's is in a folder where nobody can put a file.
fn copy() -> &'static Copy {
    // Process-wide, as the copy is the same for the whole run, and settings read from one folder must go back to it.
    static COPY: OnceLock<Copy> = OnceLock::new();
    #[cfg(any(test, feature = "test-support"))]
    if let Some(copy) = testing::current() {
        return copy;
    }
    COPY.get_or_init(|| match std::env::current_exe() {
        Ok(exe) if !crate::packaged() => Copy::of(&exe),
        _ => Copy::Plain,
    })
}

fn portable() -> Option<&'static Portable> {
    match copy() {
        Copy::Portable(portable) => Some(portable),
        Copy::Plain | Copy::MarkIgnored => None,
    }
}

/// Whether this copy is portable.
#[must_use]
pub fn is_portable() -> bool {
    portable().is_some()
}

/// Whether the mark is beside this copy and doesn't count, as an installer looks after its folder.
#[must_use]
pub fn mark_ignored() -> bool {
    *copy() == Copy::MarkIgnored
}

/// A portable copy's folder, with the program and all it keeps. None for any other copy.
#[must_use]
pub fn folder() -> Option<&'static Path> {
    portable().map(|portable| portable.folder.as_path())
}

/// Where a portable copy keeps what it saves. None for any other copy.
pub(crate) fn data() -> Option<&'static Path> {
    portable().map(|portable| portable.data.as_path())
}

/// A portable copy's own name among this user's Glints (`portable-` and a digest of its folder), for what they would
/// otherwise share: the name later launches find it by, its passwords, its temp folder. None for any other copy.
#[must_use]
pub fn name() -> Option<&'static str> {
    portable().map(|portable| portable.name.as_str())
}

/// What the paths in the saved state are written from on this PC: a portable copy's folder, its drive, and the person's
/// own folder. Any other copy has the last alone, for a state that a portable one saved.
#[must_use]
pub fn anchors() -> Anchors {
    let folder = folder();
    let home = KnownFolder::Profile.path().ok();
    Anchors::new(
        folder.and_then(Path::to_str),
        folder.and_then(volume),
        home.as_deref().and_then(Path::to_str),
    )
}

/// What tells the drive of `folder` from another that has its letter on another PC. None for a folder on no such drive: a
/// share opened by its name, a letter that stands for a folder.
fn volume(folder: &Path) -> Option<Volume> {
    let Component::Prefix(prefix) = folder.components().next()? else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    let letter = char::from(letter);
    if let Some(share) = mapped_share(letter) {
        return Some(Volume {
            id: share.to_str()?.to_lowercase(),
            removable: false,
        });
    }
    let root = PathBuf::from(format!(r"{letter}:\"));
    // A letter that `subst` made has the serial number of the drive its folder is on, but no volume of its own.
    volume_guid(&root).ok()?;
    let serial = volume_serial(&root).ok()?;
    Some(Volume {
        id: format!("{serial:08X}"),
        removable: drive_type(&root) == DriveType::Removable,
    })
}

/// The file whose open handle says that a Glint has the data folder.
const LOCK: &str = "glint.lock";
/// How long the lock is waited for: a Glint that is just quitting holds it until it ends.
const PATIENCE: Duration = Duration::from_millis(600);

/// Whether this run may save in the data folder ([`hold`]).
#[derive(Debug)]
pub enum Hold {
    /// It may: the folder is this run's, or this copy isn't portable.
    Held,
    /// A Glint on another PC or in another session of Windows has the folder open. Saving here would undo what it saves.
    InUse,
    /// The folder can't be written: a stick with its write protection on, a folder of an administrator's.
    ReadOnly(io::Error),
}

/// Takes a portable copy's data folder for this run, which the main window does before it reads what is in it. Further
/// windows are of the same Glint and don't ask. The folder can be read, and copied, all the while.
pub fn hold() -> Hold {
    // Kept open until the program ends, which is what holds the folder.
    static HELD: OnceLock<File> = OnceLock::new();
    let Some(data) = data() else {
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

/// Whether another Glint has this copy's data folder ([`Hold::InUse`]). What this run would keep there for its next start
/// is then left as the other one has it.
#[must_use]
pub fn held_elsewhere() -> bool {
    ELSEWHERE.load(Ordering::Relaxed)
}

/// The lock in `data`, waited for up to `patience`. None when another Glint has it.
///
/// # Errors
///
/// When the folder can't be made, or nothing can be written in it.
fn take(data: &Path, patience: Duration) -> io::Result<Option<File>> {
    use std::os::windows::fs::OpenOptionsExt as _;
    use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
    std::fs::create_dir_all(data)?;
    let start = Instant::now();
    loop {
        // Others may read it, so that the folder can be copied, but not open it to write, as this does.
        let opened = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(FILE_SHARE_READ.0)
            .open(data.join(LOCK));
        match opened {
            // Windows opens a file to write on a write-protected stick as well, and refuses to change it.
            Ok(lock) => return lock.set_len(0).map(|()| Some(lock)),
            Err(error) if !crate::fsx::held_open(&error) => return Err(error),
            Err(_) if start.elapsed() >= patience => return Ok(None),
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// As a window of a portable copy quits: its temp folder goes, so that nothing of it stays on this PC. What was copied
/// out of an archive and is still on the clipboard stays, to be pasted, and so does a copy that a `further` window gave
/// to the program whose dialog it stood in for. A `further` window takes out only what it extracted while the main one
/// runs, which takes out the rest. So does a Glint that found the data folder taken: the other may be the same person's
/// in another session of Windows, with this same temp folder.
pub fn clear_temp(further: bool) {
    let Some(data) = data() else {
        return;
    };
    let temp = PathResolver.temp_dir();
    if is_last(data, further) {
        crate::archive::extract::clear(&temp, further);
    } else {
        crate::archive::extract::leave(&temp);
    }
}

/// Whether no other window of this copy can still use its temp folder. For a `further` one, that is when no Glint has the
/// data folder any more: one that stands in for another program's dialog stays when the main one quits. It is not the
/// last where the folder can't be written, as nobody can tell there.
fn is_last(data: &Path, further: bool) -> bool {
    if further {
        matches!(take(data, Duration::ZERO), Ok(Some(_)))
    } else {
        !held_elsewhere()
    }
}

/// A portable copy for tests, which run from a folder that isn't one.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::{Copy, Portable};
    use std::cell::Cell;
    use std::path::Path;

    thread_local! {
        /// What the calling thread's copy is, while a test says so.
        static AS: Cell<Option<&'static Copy>> = const { Cell::new(None) };
    }

    pub(super) fn current() -> Option<&'static Copy> {
        AS.with(Cell::get)
    }

    /// Puts the copy back as it is when it goes.
    #[derive(Debug)]
    pub struct Pretended;

    impl Drop for Pretended {
        fn drop(&mut self) {
            AS.with(|copy| copy.set(None));
        }
    }

    /// For the calling thread, this copy is a portable one in `folder`, until what this returns goes.
    #[must_use]
    pub fn as_portable(folder: impl AsRef<Path>) -> Pretended {
        let folder = folder.as_ref();
        pretend(Copy::Portable(Portable {
            folder: folder.to_path_buf(),
            data: folder.join("data"),
            name: "portable-test".to_owned(),
        }))
    }

    /// For the calling thread, the mark is beside this copy and doesn't count, until what this returns goes.
    #[must_use]
    pub fn with_ignored_mark() -> Pretended {
        pretend(Copy::MarkIgnored)
    }

    /// The copy lives as long as the test's process, as the program's own does.
    fn pretend(copy: Copy) -> Pretended {
        AS.with(|current| current.set(Some(Box::leak(Box::new(copy)))));
        Pretended
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::name_with;

    /// A folder of a test's own with a program in it.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("glint-portable-{test}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let scratch = Self(folder);
            scratch.put("Glint.exe");
            scratch
        }

        fn put(&self, file: &str) {
            let path = self.0.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }

        fn take_out(&self, file: &str) {
            std::fs::remove_file(self.0.join(file)).unwrap();
        }

        fn copy(&self) -> Copy {
            Copy::of(&self.0.join("Glint.exe"))
        }

        fn is_portable(&self) -> bool {
            matches!(self.copy(), Copy::Portable(_))
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_mark_or_what_was_saved_beside_the_program_makes_a_copy_portable() {
        let scratch = Scratch::new("marks");
        assert_eq!(scratch.copy(), Copy::Plain);
        for mark in [".portable", ".portable.txt", STARTED] {
            scratch.put(mark);
            let Copy::Portable(portable) = scratch.copy() else {
                panic!("{mark} makes it portable");
            };
            assert_eq!(portable.folder, scratch.0);
            assert_eq!(portable.data, scratch.0.join("data"));
            scratch.take_out(mark);
        }
        // Neither an empty data folder, nor another program's files of like names.
        scratch.put("notes.portable");
        scratch.put(r"data\state.json");
        assert_eq!(scratch.copy(), Copy::Plain);
        drop(take(&scratch.0.join("data"), Duration::ZERO).unwrap());
        assert!(
            scratch.is_portable(),
            "what a start leaves there is the file looked for"
        );
    }

    #[test]
    fn the_saved_paths_go_by_the_folder_its_drive_and_the_persons_own_folder() {
        let scratch = Scratch::new("anchors");
        let home = KnownFolder::Profile.path().unwrap();
        assert_eq!(anchors(), Anchors::new(None, None, home.to_str()));

        let drive = volume(&scratch.0).expect("the drive of the temp folder has a volume");
        assert!(
            drive.id.len() == 8 && u32::from_str_radix(&drive.id, 16).is_ok(),
            "{drive:?}"
        );
        let _copy = testing::as_portable(&scratch.0);
        assert_eq!(anchors(), Anchors::new(scratch.0.to_str(), Some(drive), home.to_str()));
        for no_drive in [r"\\nas\tools\Glint", "Glint"] {
            assert_eq!(volume(Path::new(no_drive)), None, "{no_drive}");
        }
    }

    #[test]
    fn a_folder_an_installer_looks_after_is_never_portable() {
        let scratch = Scratch::new("installed");
        for installed in INSTALLED {
            scratch.put(installed);
            assert_eq!(scratch.copy(), Copy::Plain);
            scratch.put(".portable");
            assert_eq!(scratch.copy(), Copy::MarkIgnored, "{installed}");
            scratch.take_out(".portable");
            // The mark is what the person is told of, so without one there is nothing to say.
            scratch.put(STARTED);
            assert_eq!(scratch.copy(), Copy::Plain);
            scratch.take_out(STARTED);
            scratch.take_out(installed);
        }
        scratch.put(".portable");
        assert!(scratch.is_portable());
    }

    #[test]
    fn a_copy_goes_by_its_folder_however_it_is_reached() {
        let name = |folder: &Path| match Copy::of(&folder.join("Glint.exe")) {
            Copy::Portable(portable) => portable.name,
            other => panic!("{other:?}"),
        };
        let (one, two) = (Scratch::new("Name one"), Scratch::new("name two"));
        for scratch in [&one, &two] {
            scratch.put(".portable");
        }
        assert_eq!(name(&one.0), name(&one.0));
        assert_ne!(name(&one.0), name(&two.0));
        let shouted = PathBuf::from(one.0.to_str().unwrap().to_uppercase());
        assert_eq!(name(&shouted), name(&one.0));
        // No backslash, which a mutex's name can't hold.
        assert!(name(&one.0).bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        // Two folders whose names are the same as text are two copies.
        let odd = |unit| {
            let folder = one.0.join(name_with("x", unit, "y"));
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join(".portable"), "").unwrap();
            name(&folder)
        };
        assert_ne!(odd(0xD800), odd(0xDC00));
    }

    #[test]
    fn one_glint_has_the_folder_and_it_can_be_copied_meanwhile() {
        let scratch = Scratch::new("lock");
        let data = scratch.0.join("data");
        let held = take(&data, Duration::ZERO).unwrap().expect("nobody else has it");
        assert!(
            take(&data, Duration::ZERO).unwrap().is_none(),
            "a second one is refused"
        );
        assert!(!is_last(&data, true), "the main window still runs");
        assert!(is_last(&data, false), "which has the folder itself");
        let copied = scratch.0.join("copied");
        std::fs::copy(data.join(LOCK), &copied).expect("a copy of the folder takes the lock's file along");
        drop(held);
        assert!(
            take(&data, Duration::ZERO).unwrap().is_some(),
            "and free again once it ended"
        );
        assert!(is_last(&data, true));
    }

    #[test]
    fn a_glint_that_is_just_quitting_is_waited_for() {
        let scratch = Scratch::new("patience");
        let data = scratch.0.join("data");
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
        scratch.put("no folder");
        assert!(take(&scratch.0.join("no folder"), Duration::ZERO).is_err());
        // The folder is there, and Windows refuses to have its file written.
        let data = scratch.0.join("data");
        drop(take(&data, Duration::ZERO).unwrap());
        let read_only = |on| {
            let lock = data.join(LOCK);
            let mut access = std::fs::metadata(&lock).unwrap().permissions();
            access.set_readonly(on);
            std::fs::set_permissions(&lock, access).unwrap();
        };
        read_only(true);
        assert!(take(&data, Duration::ZERO).is_err());
        assert!(!is_last(&data, true), "nobody can tell");
        read_only(false);
        assert!(take(&data, Duration::ZERO).unwrap().is_some());
    }

    #[test]
    fn a_portable_copy_keeps_everything_in_its_own_folder() {
        let folder = Path::new(r"E:\Tools\Glint");
        let _pretended = testing::as_portable(folder);
        assert_eq!(PathResolver.app_data_dir().unwrap(), folder.join("data"));
        assert_eq!(PathResolver.app_local_data_dir().unwrap(), folder.join("data"));
        assert_eq!(crate::tools::local_data_dir(), Some(folder.join("data")));
        assert_ne!(PathResolver.temp_dir(), std::env::temp_dir().join("Glint"));
        assert_eq!(super::folder(), Some(folder));
        assert!(!mark_ignored());
    }

    #[test]
    fn any_other_copy_keeps_it_where_it_was() {
        assert!(!is_portable());
        assert_eq!((folder(), data(), name()), (None, None, None));
        assert_eq!(PathResolver.temp_dir(), std::env::temp_dir().join("Glint"));
        assert!(matches!(hold(), Hold::Held));
        let _pretended = testing::with_ignored_mark();
        assert!(mark_ignored() && !is_portable());
        assert!(PathResolver.app_data_dir().unwrap().ends_with(crate::host::IDENTIFIER));
    }
}
