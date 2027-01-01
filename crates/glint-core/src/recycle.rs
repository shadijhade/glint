//! The Recycle Bin, a place Glint opens like a folder (`shell:RecycleBinFolder`, File Explorer's name
//! for it): what's in it, every drive's, as the shell lists it, each item with the name it had, the
//! folder it was deleted from, when, and its size (a folder's, everything in it), from the `$I` record
//! Windows keeps next to its `$R` file. The window asks before it is emptied. Restoring and
//! deleting for good are file operations on each item's `$R` path (`shell/file_op.rs`).

use crate::fsx::{self, Entry};
use crate::host::async_runtime::spawn_blocking;
use crate::shell;
use glint_model::paths::{into_text, is_device_path};
use glint_win::security::user_sid;
use glint_win::thread::BackgroundMode;
use glint_win::volumes::{DriveLetters, DriveType, drive_type};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

mod by_rename;

pub(crate) use by_rename::{Recycled, by_rename, is_connected, is_shared, rename_back, root_of};
pub use glint_win::shell::recycle_bin::Held;

/// The Recycle Bin's path in Glint, as File Explorer's address bar takes it.
pub const PLACE: &str = "shell:RecycleBinFolder";

/// Glint's mark on an item in the Recycle Bin (Windows uses no attribute this high): it's there to be
/// restored or deleted for good, not opened or changed where it is.
const RECYCLED: u32 = 0x0800_0000;

/// Whether `path` names the Recycle Bin place ([`PLACE`]), ignoring case.
#[must_use]
pub fn is_place(path: &str) -> bool {
    path.eq_ignore_ascii_case(PLACE)
}

/// Whether `path` is where Windows keeps no Recycle Bin, a share, a stick or a phone: what is recycled there is deleted
/// for good, once Windows has asked.
#[must_use]
pub fn has_no_bin(path: &str) -> bool {
    is_device_path(path)
        || fsx::on_other_computer(path)
        || path
            .get(..3)
            .is_some_and(|root| drive_type(Path::new(root)) == DriveType::Removable)
}

/// What a `$I` record says of its item: its size (a folder's is everything in it), when it was
/// deleted (ms since 1970) and the path it was deleted from. Version 1 (Windows Vista to 8.1) keeps
/// the path in 260 characters; version 2 (Windows 10 on) gives its length first.
fn read_info(bytes: &[u8]) -> Option<(u64, i64, PathBuf)> {
    let number = |at: usize| Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?));
    let (version, size, deleted) = (number(0)?, number(8)?, number(16)?);
    let units = match version {
        1 => bytes.get(24..24 + 520)?,
        2 => {
            let count = u32::from_le_bytes(bytes.get(24..28)?.try_into().ok()?) as usize;
            bytes.get(28..28 + count.checked_mul(2)?)?
        }
        _ => return None,
    };
    let wide: Vec<u16> = units
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&u| u != 0)
        .collect();
    let path = PathBuf::from(OsString::from_wide(&wide));
    let ms = glint_win::time::unix_ms_saturating(deleted);
    (!path.as_os_str().is_empty()).then_some((size, ms, path))
}

/// The `$I` record, as [`read_info`] reads it, of an item of `size` bytes deleted from `path` at `deleted` (a
/// `FILETIME`'s ticks): version 2.
fn make_info(size: u64, deleted: u64, path: &Path) -> Vec<u8> {
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let length = u32::try_from(path.len()).unwrap_or(u32::MAX);
    let mut bytes = Vec::with_capacity(28 + path.len() * 2);
    bytes.extend([2, size, deleted].iter().flat_map(|number| number.to_le_bytes()));
    bytes.extend(length.to_le_bytes());
    bytes.extend(path.iter().flat_map(|unit| unit.to_le_bytes()));
    bytes
}

/// Whether `path` is in a drive's Recycle Bin.
pub(crate) fn in_bin(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$recycle.bin"))
}

/// The `$I` record of a `$R` item: the same name with `$I` for `$R`. The rest is the original's extension, which can
/// hold what a String can't.
pub(crate) fn record_of(recycled: &Path) -> Option<PathBuf> {
    let mut name: Vec<u16> = recycled.file_name()?.encode_wide().collect();
    if !name.starts_with(&[u16::from(b'$'), u16::from(b'R')]) {
        return None;
    }
    name[1] = u16::from(b'I');
    Some(recycled.with_file_name(OsString::from_wide(&name)))
}

/// The item a `$R` file (or folder) stands for: its entry, named as it was, with its `$R` path, the
/// date it was deleted as its date and Glint's mark among its attributes; and the folder it was
/// deleted from. None without a readable `$I` record, which File Explorer leaves out too.
fn item(recycled: &Path) -> Option<(Entry, PathBuf)> {
    let (size, deleted, original) = read_info(&std::fs::read(record_of(recycled)?).ok()?)?;
    let found = fsx::stat(recycled)?;
    let entry = Entry {
        name: original.file_name()?.to_os_string(),
        path: Some(recycled.to_path_buf()),
        dir: found.dir,
        size: if found.dir { size } else { found.size },
        modified: deleted,
        attrs: found.attrs | RECYCLED,
        ..Entry::default()
    };
    Some((entry, original.parent()?.to_path_buf()))
}

/// The Recycle Bin as a listing: each item at its own path, with its name and the folder it was deleted from,
/// sorted as a folder's listing is.
///
/// # Errors
///
/// When the shell can't list the Recycle Bin.
pub fn listing(started: Instant) -> Result<fsx::Listing, shell::Error> {
    let mut items: Vec<(Entry, PathBuf)> = imp::recycled()?.iter().filter_map(|path| item(path)).collect();
    items.sort_by_cached_key(|(e, _)| {
        (
            !e.dir,
            fsx::natural_key(&into_text(&e.name).to_lowercase()),
            e.name.clone(),
        )
    });
    let (entries, origins): (Vec<Entry>, Vec<PathBuf>) = items.into_iter().unzip();
    Ok(fsx::Listing::Items {
        location: PLACE.into(),
        entries,
        origins,
        elapsed: fsx::ms_since(started),
    })
}

/// What the bins of some drives held when Windows was last asked, by the drives' roots, each with its [`names_in`] then.
type Known = BTreeMap<String, (Option<u64>, Held)>;

/// What the Recycle Bin holds, on all the drives together. A hard disk that stands still isn't started for this: its bin
/// counts as it was when it was last asked. While that was never the answer is `None`, as the others say too little.
///
/// # Errors
///
/// When the task that asks Windows fails.
pub async fn held() -> Result<Option<Held>, shell::Error> {
    static KNOWN: Mutex<Known> = Mutex::new(BTreeMap::new());
    spawn_blocking(|| {
        shell::in_sta(|| {
            // Windows reads a file for each item, and what the person does on the disk meanwhile goes first.
            let _quiet = BackgroundMode::begin().ok();
            let user = user_sid().ok();
            let names = |root: &str| names_in(&Path::new(root).join("$Recycle.Bin").join(user.as_ref()?));
            let roots = DriveLetters::now().iter().map(|letter| format!("{letter}:\\"));
            let fixed = roots.filter(|root| drive_type(Path::new(root)) == DriveType::Fixed);
            let mut known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
            held_by(fixed, &mut known, fsx::is_awake, names, |root| {
                imp::held(Path::new(root))
            })
        })
    })
    .await?
}

/// The sum of what the bins of the drives at `roots` hold. The bin of a drive that `is_awake` is asked if its `names` have
/// changed, and `known` keeps the answer. Another counts as `known` has it, and where that has nothing there is no sum.
fn held_by(
    roots: impl Iterator<Item = String>,
    known: &mut Known,
    is_awake: impl Fn(&str) -> bool,
    names: impl Fn(&str) -> Option<u64>,
    ask: impl Fn(&str) -> Held,
) -> Option<Held> {
    let mut sum = Held::default();
    for root in roots {
        if is_awake(&root) {
            // Read first: what comes into the bin while it is asked is a change the next time.
            let now = names(&root);
            if now.is_none() || known.get(&root).is_none_or(|(then, _)| *then != now) {
                known.insert(root.clone(), (now, ask(&root)));
            }
        }
        let (_, held) = known.get(&root)?;
        sum.items = sum.items.saturating_add(held.items);
        sum.bytes = sum.bytes.saturating_add(held.bytes);
    }
    Some(sum)
}

/// A number for the names in `folder`, which is another one once something came or went. `None` where the folder can't be
/// listed. Every item in a bin has a name of its own there, and the names are read many times faster than the sizes.
fn names_in(folder: &Path) -> Option<u64> {
    let names = std::fs::read_dir(folder).ok()?.flatten().map(|found| found.file_name());
    let hasher = BuildHasherDefault::<DefaultHasher>::default();
    Some(names.fold(0, |all, name| all ^ hasher.hash_one(name)))
}

/// Empties the Recycle Bin, every drive's, which the person was asked about already: Windows shows its
/// progress. Whether it's empty now (false when they cancelled it).
///
/// # Errors
///
/// When Windows can't empty the Recycle Bin (cancelling isn't an error), or the task fails.
pub async fn recycle_empty(window: crate::host::Window) -> Result<bool, shell::Error> {
    let owner = shell::owner(&window);
    spawn_blocking(move || imp::empty(owner)).await?
}

mod imp {
    use super::Held;
    use crate::shell::{Error, in_sta};
    use glint_win::shell::recycle_bin;
    use glint_win::window::Hwnd;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{E_ABORT, ERROR_CANCELLED};
    // "Cancelled" from the copy engine, which empties the bin.
    use windows::Win32::UI::Shell::COPYENGINE_E_USER_CANCELLED;

    /// The `$R` path of each item in the Recycle Bin, as the shell lists them: on every drive, and where
    /// a folder like Documents is kept elsewhere.
    ///
    /// # Errors
    ///
    /// When the shell can't list the Recycle Bin.
    pub(super) fn recycled() -> Result<Vec<PathBuf>, Error> {
        // On `in_sta`'s thread, where COM is initialized.
        in_sta(|| Ok(recycle_bin::items()?))?
    }

    /// What the bin of the drive at `root` holds: nothing where there is none.
    pub(super) fn held(root: &Path) -> Held {
        recycle_bin::held(Some(root)).unwrap_or_default()
    }

    /// Empties the Recycle Bin, which the person was asked about already: false when they cancelled it while it ran.
    ///
    /// # Errors
    ///
    /// When Windows can't empty it; cancelling is not an error.
    pub(super) fn empty(owner: isize) -> Result<bool, Error> {
        in_sta(move || {
            let emptied = recycle_bin::empty(Some(Hwnd::from_raw(owner)));
            // An empty bin answers with an error of its own: what's left says how it went.
            let left = recycle_bin::held(None);
            match emptied {
                _ if left.is_some_and(|left| left.items == 0) => Ok(true),
                Ok(()) => Ok(false),
                Err(e) if [ERROR_CANCELLED.to_hresult(), E_ABORT, COPYENGINE_E_USER_CANCELLED].contains(&e.code()) => {
                    Ok(false)
                }
                Err(e) => Err(e.into()),
            }
        })?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::cell::RefCell;
    use std::ffi::OsStr;

    /// A `$I` record as Windows writes it: version 1 with 260 characters for the path, version 2 with
    /// its length (NUL included) first.
    fn info(version: u64, size: u64, filetime: u64, path: &str) -> Vec<u8> {
        record(version, size, filetime, OsStr::new(path))
    }

    /// [`info`] for a path that may hold what a String can't.
    fn record(version: u64, size: u64, filetime: u64, path: &OsStr) -> Vec<u8> {
        let mut bytes = [version, size, filetime]
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect::<Vec<u8>>();
        let mut wide: Vec<u16> = path.encode_wide().chain([0]).collect();
        if version == 1 {
            wide.resize(260, 0);
        } else {
            bytes.extend(u32::try_from(wide.len()).unwrap().to_le_bytes());
        }
        bytes.extend(wide.iter().flat_map(|u| u.to_le_bytes()));
        bytes
    }

    #[test]
    fn a_bin_is_asked_once_it_changed_and_on_a_disk_that_stands_still_counts_as_it_was() {
        let held = |items, bytes| Held { items, bytes };
        let mut known = BTreeMap::new();
        // The drives that are awake, their names now, what Windows would answer, and which drives it was asked of.
        let mut sum = |awake: &str, names: u64, answer: Held| {
            let asked = RefCell::new(String::new());
            let sum = held_by(
                ["C", "D"].map(String::from).into_iter(),
                &mut known,
                |root| awake.contains(root),
                |_| Some(names),
                |root| {
                    asked.borrow_mut().push_str(root);
                    answer
                },
            );
            (sum, asked.into_inner())
        };
        assert_eq!(sum("C", 1, held(2, 10)), (None, "C".into()), "nobody knows of D");
        assert_eq!(sum("CD", 1, held(1, 5)), (Some(held(3, 15)), "D".into()));
        assert_eq!(sum("CD", 1, held(9, 9)), (Some(held(3, 15)), String::new()));
        assert_eq!(sum("C", 2, held(0, 0)), (Some(held(1, 5)), "C".into()));
    }

    #[test]
    fn the_names_in_a_folder_tell_whether_something_came_or_went() {
        let folder = Scratch::new("bin-names");
        assert_eq!(names_in(&folder.path().join("nowhere")), None);
        let file = folder.path().join("$IABCDE.txt");
        let empty = names_in(folder.path());
        std::fs::write(&file, "record").unwrap();
        let one = names_in(folder.path());
        assert!(one != empty && names_in(folder.path()) == one);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(names_in(folder.path()), empty);
    }

    #[test]
    fn an_error_from_windows_shows_its_message() {
        let error = windows::core::Error::from_hresult(windows::Win32::Foundation::E_ACCESSDENIED);
        assert_ne!(error.message(), "");
        let message = error.message();
        assert_eq!(shell::Error::from(error).to_string(), message);
    }

    #[test]
    fn reads_both_kinds_of_record() {
        // 2024-06-01 12:00 UTC as a FILETIME.
        let noon = 133_617_168_000_000_000;
        let ms = 1_717_243_200_000;
        assert_eq!(
            read_info(&info(2, 22, noon, "C:\\Users\\me\\Desktop\\notes \u{1F600}.txt")),
            Some((22, ms, "C:\\Users\\me\\Desktop\\notes \u{1F600}.txt".into()))
        );
        let v1 = info(1, 1 << 33, noon, r"D:\Old\folder");
        assert_eq!(v1.len(), 544);
        assert_eq!(read_info(&v1), Some((1 << 33, ms, r"D:\Old\folder".into())));
        // Damaged: cut short, an unknown version, a length past the end, no path.
        let v2 = info(2, 1, noon, r"C:\a.txt");
        assert_eq!(read_info(&v2[..v2.len() - 4]), None);
        assert_eq!(read_info(&info(3, 1, noon, r"C:\a.txt")), None);
        let mut long = v2;
        long[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(read_info(&long), None);
        assert_eq!(read_info(&info(2, 1, noon, "")), None);
        assert_eq!(read_info(b""), None);
    }

    #[test]
    fn writes_the_record_windows_does() {
        let noon = 133_617_168_000_000_000;
        let path = OsString::from_wide(&[u16::from(b'C'), u16::from(b':'), u16::from(b'\\'), 0xD800]);
        for path in [OsStr::new("C:\\notes \u{1F600}.txt"), &path] {
            assert_eq!(make_info(22, noon, Path::new(path)), record(2, 22, noon, path));
        }
    }

    #[test]
    fn names_an_item_as_it_was() {
        let dir = std::env::temp_dir().join(format!("glint-recycle-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("$RFOLDER")).unwrap();
        std::fs::write(dir.join("$RAB12CD.txt"), "hello").unwrap();
        std::fs::write(
            dir.join("$IAB12CD.txt"),
            info(2, 5, 133_617_168_000_000_000, r"C:\Users\me\Desktop\notes.txt"),
        )
        .unwrap();
        std::fs::write(
            dir.join("$IFOLDER"),
            info(2, 4096, 133_617_168_000_000_000, r"C:\Projects\old"),
        )
        .unwrap();
        std::fs::write(dir.join("$RLONELY.txt"), "no record").unwrap();
        let at = |name: &str| dir.join(name);

        let (file, from) = item(&at("$RAB12CD.txt")).unwrap();
        assert_eq!(
            (
                file.name.to_str(),
                file.path.as_deref(),
                file.dir,
                file.size,
                file.modified
            ),
            (
                Some("notes.txt"),
                Some(at("$RAB12CD.txt").as_path()),
                false,
                5,
                1_717_243_200_000
            )
        );
        assert!(file.attrs & RECYCLED != 0);
        assert_eq!(from, Path::new(r"C:\Users\me\Desktop"));
        // A folder's size is its record's: everything in it.
        let (folder, from) = item(&at("$RFOLDER")).unwrap();
        assert_eq!(
            (folder.name.to_str(), folder.dir, folder.size, from.as_path()),
            (Some("old"), true, 4096, Path::new(r"C:\Projects"))
        );
        // Without its record, or not a `$R` name: not an item.
        assert!(item(&at("$RLONELY.txt")).is_none());
        assert!(item(&at("$IAB12CD.txt")).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_an_item_whose_name_is_not_unicode() {
        let dir = std::env::temp_dir().join(format!("glint-recycle-surrogates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let wide = |parts: &[&[u16]]| OsString::from_wide(&parts.concat());
        // The `$R` and `$I` names keep the original's extension.
        let extension = [units(".t"), vec![0xD800], units("t")].concat();
        std::fs::write(dir.join(wide(&[&units("$RAB12CD"), &extension])), "hello").unwrap();
        let folder = wide(&[&units(r"C:\Users\me\dir"), &[0xDC00], &units("x")]);
        let original = Path::new(&folder).join(wide(&[&units("a"), &extension]));
        std::fs::write(
            dir.join(wide(&[&units("$IAB12CD"), &extension])),
            record(2, 5, 133_617_168_000_000_000, original.as_os_str()),
        )
        .unwrap();
        let (file, from) = item(&dir.join(wide(&[&units("$RAB12CD"), &extension]))).unwrap();
        assert_eq!(
            (Some(file.name.as_os_str()), from.as_path()),
            (original.file_name(), Path::new(&folder))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn its_place_is_file_explorers() {
        assert!(is_place("shell:RecycleBinFolder") && is_place("SHELL:recyclebinfolder"));
        assert!(!is_place(r"C:\$Recycle.Bin") && !is_place("shell:Desktop"));
    }
}
