//! A folder's entries, listed with `FindFirstFileExW` without their 8.3 names.

use crate::text::{from_wide, wide_path};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_FLAGS, FIND_FIRST_EX_LARGE_FETCH, FINDEX_SEARCH_OPS, FindClose,
    FindExInfoBasic, FindExSearchLimitToDirectories, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW,
    WIN32_FIND_DATAW,
};
use windows::core::PCWSTR;

/// Which entries a [`Scan`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wanted {
    /// Every entry.
    All,
    /// Folders. Windows takes this as a hint, so other entries may come too.
    Folders,
}

/// A folder's entries, read from Windows in large batches and given one at a time by [`next_entry`](Self::next_entry).
/// The search closes when this is dropped.
#[derive(Debug)]
pub struct Scan {
    handle: FindHandle,
    data: WIN32_FIND_DATAW,
    /// Whether `data` holds an entry not yet given.
    pending: bool,
    /// Whether the last entry, or an error, has been given.
    done: bool,
}

impl Scan {
    /// Starts listing `dir`.
    ///
    /// # Errors
    ///
    /// When `dir` can't be opened or its first entry read. [`found_nothing`](Self::found_nothing) tells a folder
    /// with no entries at all.
    pub fn open(dir: &Path, wanted: Wanted) -> io::Result<Self> {
        let search = match wanted {
            Wanted::All => FindExSearchNameMatch,
            Wanted::Folders => FindExSearchLimitToDirectories,
        };
        Self::start(dir, search, FIND_FIRST_EX_LARGE_FETCH)
    }

    /// Reads `dir`'s first entry only, as a listing of it starts.
    ///
    /// # Errors
    ///
    /// As [`open`](Self::open).
    pub fn first(dir: &Path) -> io::Result<()> {
        Self::start(dir, FindExSearchNameMatch, FIND_FIRST_EX_FLAGS::default()).map(drop)
    }

    /// Whether `error`, from [`open`](Self::open) or [`first`](Self::first), says only that nothing matched. Only a
    /// folder with no entries at all, not even `.` and `..`, gives it, as an empty drive root does.
    #[must_use]
    pub fn found_nothing(error: &io::Error) -> bool {
        error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0.cast_signed())
    }

    /// Opens a search of `dir`'s entries.
    ///
    /// # Errors
    ///
    /// When Windows can't start it.
    fn start(dir: &Path, search: FINDEX_SEARCH_OPS, flags: FIND_FIRST_EX_FLAGS) -> io::Result<Self> {
        let pattern = wide_path(&dir.join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` ends in a zero and outlives the call; `data` is a `WIN32_FIND_DATAW`, the structure
        // `FindExInfoBasic` fills. The handle it gives is owned below.
        let handle = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                (&raw mut data).cast(),
                search,
                None,
                flags,
            )
        }?;
        Ok(Self {
            handle: FindHandle(handle),
            data,
            pending: true,
            done: false,
        })
    }

    /// The next entry: `None` after the last, and after an error.
    pub fn next_entry(&mut self) -> Option<io::Result<Found<'_>>> {
        if self.done {
            return None;
        }
        if !self.pending {
            // SAFETY: the handle is open until `self` is dropped, and `data` is the structure the search fills.
            if let Err(error) = unsafe { FindNextFileW(self.handle.0, &raw mut self.data) } {
                self.done = true;
                return (error.code() != ERROR_NO_MORE_FILES.to_hresult()).then(|| Err(error.into()));
            }
        }
        self.pending = false;
        Some(Ok(Found(&self.data)))
    }
}

/// A search handle from `FindFirstFileExW`, closed when dropped.
#[derive(Debug)]
struct FindHandle(HANDLE);

impl Drop for FindHandle {
    fn drop(&mut self) {
        // SAFETY: the handle came from `FindFirstFileExW` and is closed once, here.
        let _ = unsafe { FindClose(self.0) };
    }
}

/// The entry a [`Scan`] is at.
#[derive(Clone, Copy, Debug)]
pub struct Found<'a>(&'a WIN32_FIND_DATAW);

impl Found<'_> {
    /// The name as Windows lists it, every UTF-16 unit kept.
    #[must_use]
    pub fn units(&self) -> &[u16] {
        let name = &self.0.cFileName;
        &name[..name.iter().position(|&unit| unit == 0).unwrap_or(name.len())]
    }

    /// The name. It may hold an unpaired surrogate, which a `String` can't.
    #[must_use]
    pub fn name(&self) -> OsString {
        from_wide(self.units())
    }

    /// Whether it is `.` or `..`, the folder itself or its parent.
    #[must_use]
    pub fn is_dot(&self) -> bool {
        const DOT: u16 = 0x2E;
        matches!(self.0.cFileName, [DOT, 0, ..] | [DOT, DOT, 0, ..])
    }

    /// Its `FILE_ATTRIBUTE_*` bits.
    #[must_use]
    pub fn attributes(&self) -> u32 {
        self.0.dwFileAttributes
    }

    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.0.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    }

    /// Its size in bytes. A folder lists 0.
    #[must_use]
    pub fn size(&self) -> u64 {
        (u64::from(self.0.nFileSizeHigh) << 32) | u64::from(self.0.nFileSizeLow)
    }

    /// When it was last written, in 100 ns ticks since 1601 (a `FILETIME`). 0 when the file system doesn't say.
    #[must_use]
    pub fn modified(&self) -> u64 {
        let time = self.0.ftLastWriteTime;
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    /// Its reparse point's tag. Windows sets it only when the attributes have `FILE_ATTRIBUTE_REPARSE_POINT`.
    #[must_use]
    pub fn reparse_tag(&self) -> u32 {
        self.0.dwReserved0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;

    /// A new folder for one test, under the temp folder.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glint-win-scan-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a test folder");
        folder
    }

    /// Every entry `scan` gives: its name, whether it is a folder, and its size.
    fn entries(scan: &mut Scan) -> Vec<(OsString, bool, u64)> {
        let mut entries = Vec::new();
        while let Some(found) = scan.next_entry() {
            let found = found.expect("the entry is read");
            if !found.is_dot() {
                entries.push((found.name(), found.is_folder(), found.size()));
            }
        }
        entries.sort();
        entries
    }

    #[test]
    fn a_folder_lists_its_entries_with_their_names_kinds_and_sizes() {
        let dir = folder("entries");
        // An unpaired surrogate, which a `String` couldn't hold.
        let odd = OsString::from_wide(&[0x0061, 0xD800, 0x0062]);
        std::fs::write(dir.join(&odd), b"four").expect("a file");
        std::fs::create_dir(dir.join("sub")).expect("a folder");
        let mut scan = Scan::open(&dir, Wanted::All).expect("the folder is listed");
        assert_eq!(entries(&mut scan), [(odd, false, 4), ("sub".into(), true, 0)]);
        assert!(scan.next_entry().is_none(), "nothing after the last");
        let mut folders = Scan::open(&dir, Wanted::Folders).expect("the folder is listed");
        assert!(
            entries(&mut folders)
                .iter()
                .any(|(name, folder, _)| name == "sub" && *folder)
        );
        drop((scan, folders));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_says_when_it_was_written() {
        let dir = folder("written");
        std::fs::write(dir.join("a.txt"), b"x").expect("a file");
        let mut scan = Scan::open(&dir, Wanted::All).expect("the folder is listed");
        let mut modified = 0;
        while let Some(found) = scan.next_entry() {
            let found = found.expect("the entry is read");
            if found.units() == [0x61, 0x2E, 0x74, 0x78, 0x74] {
                modified = found.modified();
            }
        }
        // 2020-09-13 as a FILETIME: written after it.
        assert!(modified > 132_444_736_000_000_000, "{modified}");
        drop(scan);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_folder_isnt_listed_and_isnt_taken_for_an_empty_one() {
        let missing = std::env::temp_dir().join("glint-win-no-such-folder").join("deeper");
        let error = Scan::open(&missing, Wanted::All).expect_err("a missing folder isn't listed");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!Scan::found_nothing(&error));
        assert!(Scan::first(&missing).is_err());
        let not_found = io::Error::from_raw_os_error(ERROR_FILE_NOT_FOUND.0.cast_signed());
        assert!(Scan::found_nothing(&not_found));
    }

    #[test]
    fn the_first_entry_of_a_folder_is_read() {
        let dir = folder("first");
        assert!(Scan::first(&dir).is_ok(), "an empty folder still has `.`");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
