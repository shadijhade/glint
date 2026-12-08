//! The Recycle Bin, a place Glint opens like a folder (`shell:RecycleBinFolder`, File Explorer's name
//! for it): what's in it, every drive's, as the shell lists it, each item with the name it had, the
//! folder it was deleted from, when, and its size (a folder's, everything in it), from the `$I` record
//! Windows keeps next to its `$R` file. Emptying it asks first, as File Explorer does. Restoring and
//! deleting for good are file operations on each item's `$R` path (`shell/file_op.rs`).

use crate::fsx::{self, Entry};
use crate::host::async_runtime::spawn_blocking;
use crate::shell;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// The Recycle Bin's path in Glint, as File Explorer's address bar takes it.
pub const PLACE: &str = "shell:RecycleBinFolder";

/// Glint's mark on an item in the Recycle Bin (Windows uses no attribute this high): it's there to be
/// restored or deleted for good, not opened or changed where it is.
const RECYCLED: u32 = 0x0800_0000;

#[must_use]
pub fn is_place(path: &str) -> bool {
    path.eq_ignore_ascii_case(PLACE)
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
    // A FILETIME: 100 ns since 1601.
    let ms = deleted.cast_signed().saturating_sub(116_444_736_000_000_000) / 10_000;
    (!path.as_os_str().is_empty()).then_some((size, ms.max(0), path))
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
            fsx::natural_key(&e.name.to_string_lossy().to_lowercase()),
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

/// Empties the Recycle Bin, every drive's, as File Explorer does: Windows asks first, then shows its
/// progress. Whether it's empty now (false when the person said no).
///
/// # Errors
///
/// When Windows can't empty the Recycle Bin (saying no isn't an error), or the task fails.
pub async fn recycle_empty(window: crate::host::Window) -> Result<bool, shell::Error> {
    let owner = shell::owner(&window);
    spawn_blocking(move || imp::empty(owner)).await?
}

mod imp {
    use crate::shell::{Error, in_sta};
    use glint_model::num::size_u32;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use windows::Win32::Foundation::{E_ABORT, ERROR_CANCELLED, HWND};
    use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx};
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_RecycleBinFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHEmptyRecycleBinW,
        SHGetKnownFolderItem, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH,
    };
    use windows::core::{HRESULT, PCWSTR};

    /// "Cancelled" from the copy engine, which empties the bin.
    const COPYENGINE_E_USER_CANCELLED: HRESULT = HRESULT(0x8027_0000u32.cast_signed());

    /// The `$R` path of each item in the Recycle Bin, as the shell lists them: on every drive, and where
    /// a folder like Documents is kept elsewhere.
    ///
    /// # Errors
    ///
    /// When the shell can't list the Recycle Bin.
    pub fn recycled() -> Result<Vec<PathBuf>, Error> {
        // SAFETY: this runs on `in_sta`'s thread, where COM is initialized. `batch` goes as a slice, so `Next` fills no
        // more than it holds; each name is a NUL-terminated string Windows allocated, copied and then freed once with
        // `CoTaskMemFree`.
        in_sta(|| unsafe {
            let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            let items: IEnumShellItems = bin.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems)?;
            let mut paths = Vec::new();
            loop {
                let mut batch: [Option<IShellItem>; 32] = Default::default();
                let mut fetched = 0u32;
                items.Next(&mut batch, Some(&raw mut fetched))?;
                if fetched == 0 {
                    break;
                }
                for item in batch.iter().take(fetched as usize).flatten() {
                    if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                        paths.push(PathBuf::from(OsString::from_wide(name.as_wide())));
                        CoTaskMemFree(Some(name.0 as *const _));
                    }
                }
            }
            Ok(paths)
        })?
    }

    /// How many items the Recycle Bin holds, every drive's.
    fn count() -> i64 {
        // SAFETY: `info` is a live local with its size set, as SHQueryRecycleBinW asks.
        unsafe {
            let mut info = SHQUERYRBINFO {
                cbSize: size_u32::<SHQUERYRBINFO>(),
                ..Default::default()
            };
            if SHQueryRecycleBinW(PCWSTR::null(), &raw mut info).is_ok() {
                info.i64NumItems
            } else {
                -1
            }
        }
    }

    /// Empties the Recycle Bin: false when the person said no.
    ///
    /// # Errors
    ///
    /// When Windows can't empty it; declining is not an error.
    pub fn empty(owner: isize) -> Result<bool, Error> {
        // SAFETY: this runs on `in_sta`'s thread; the owner window goes by value (one that is gone only leaves the
        // dialog without a parent), and a null root means every drive.
        in_sta(move || unsafe {
            let emptied = SHEmptyRecycleBinW(Some(HWND(owner as *mut _)), PCWSTR::null(), 0);
            // An empty bin answers with an error of its own: what's left says how it went.
            let left = count();
            match emptied {
                _ if left == 0 => Ok(true),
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
