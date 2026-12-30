//! What files take up on the disk: a folder's entries listed with it, and that of a single file. `FindFirstFileExW`, which
//! [`Scan`](super::Scan) lists with, doesn't say it.

use super::streams::bytes_of;
use crate::text::wide_path;
use glint_num::size_u32;
use std::ffi::OsString;
use std::io;
use std::mem::offset_of;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, GetLastError, HANDLE, NO_ERROR};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
    FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SPARSE_FILE,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_FULL_DIR_INFO,
    FILE_ID_EXTD_DIR_INFO, FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileFullDirectoryInfo, FileFullDirectoryRestartInfo,
    FileIdExtdDirectoryInfo, FileIdExtdDirectoryRestartInfo, FileStandardInfo, GetCompressedFileSizeW,
    GetFileInformationByHandleEx, INVALID_FILE_SIZE, OPEN_EXISTING,
};
use windows::core::PCWSTR;

/// How many bytes of entries are read at once: the most that a server gives an old client.
const BATCH: usize = 64 * 1024;

/// What a file with bytes in it, but none on the disk, has set where that is right: its bytes are in the cloud or somewhere
/// else, or they were left out because they are zeros.
const ELSEWHERE: u32 = FILE_ATTRIBUTE_SPARSE_FILE.0
    | FILE_ATTRIBUTE_REPARSE_POINT.0
    | FILE_ATTRIBUTE_OFFLINE.0
    | FILE_ATTRIBUTE_RECALL_ON_OPEN.0
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0;

/// What a file of `size` bytes takes up that Windows says has so many bytes `allocated`. For a small file that NTFS keeps in
/// its table of files, that is the room it has in the table: its size to the next 8 bytes. It takes up nothing beside the
/// table, and Windows' own window says 0 for it too.
///
/// On a disk with clusters under 4 KB, which few are, a file that fills its clusters to the last 8 bytes looks the same.
fn beside_the_table(size: u64, allocated: u64) -> u64 {
    /// The longest record that a file has in that table, in bytes.
    const RECORD: u64 = 4096;
    if allocated < RECORD && size.checked_next_multiple_of(8) == Some(allocated) {
        0
    } else {
        allocated
    }
}

/// How Windows lays the entries out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// `FILE_ID_EXTD_DIR_INFO`, with each file's number on its volume.
    Numbered,
    /// `FILE_FULL_DIR_INFO`, without it. Every file system has this one.
    Plain,
}

impl Layout {
    /// What is asked for the first batch of a folder, or for the next one.
    const fn class(self, first: bool) -> FILE_INFO_BY_HANDLE_CLASS {
        match (self, first) {
            (Self::Numbered, true) => FileIdExtdDirectoryRestartInfo,
            (Self::Numbered, false) => FileIdExtdDirectoryInfo,
            (Self::Plain, true) => FileFullDirectoryRestartInfo,
            (Self::Plain, false) => FileFullDirectoryInfo,
        }
    }
}

/// A folder's entries with what each file takes up on the disk, read from Windows in large batches and given one at a time
/// by [`next_entry`](Self::next_entry).
#[derive(Debug)]
pub struct SizedScan {
    dir: PathBuf,
    folder: OwnedHandle,
    layout: Layout,
    /// The batch read last, as `u64`s for the alignment that its entries have.
    batch: Vec<u64>,
    /// Where the next entry is in the batch. `None` once each was given.
    next: Option<usize>,
    /// Whether the folder was read to its end, or an error was given.
    done: bool,
}

impl SizedScan {
    /// Starts listing `dir`.
    ///
    /// # Errors
    ///
    /// When `dir` can't be opened, or its first entries can't be read.
    pub fn open(dir: &Path) -> io::Result<Self> {
        let mut scan = Self {
            folder: open(dir, FILE_LIST_DIRECTORY.0, FILE_FLAG_BACKUP_SEMANTICS)?,
            dir: dir.to_path_buf(),
            layout: Layout::Numbered,
            batch: vec![0; BATCH / size_of::<u64>()],
            next: None,
            done: false,
        };
        if scan.read(true).is_err() {
            // FAT and many a server don't number their files.
            scan.layout = Layout::Plain;
            scan.read(true)?;
        }
        Ok(scan)
    }

    /// Reads the folder's `first` batch, or the next one.
    ///
    /// # Errors
    ///
    /// When Windows can't list the folder, or not in this layout.
    fn read(&mut self, first: bool) -> io::Result<()> {
        let size = u32::try_from(size_of_val(self.batch.as_slice())).unwrap_or(u32::MAX);
        // SAFETY: the handle is open as long as `self` lives, and `batch` has the `size` bytes that the call is told,
        // aligned to 8 as its entries are.
        let read = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(self.folder.as_raw_handle()),
                self.layout.class(first),
                self.batch.as_mut_ptr().cast(),
                size,
            )
        };
        match read {
            Ok(()) => self.next = Some(0),
            // The root of an empty drive doesn't even have `.` and `..`: nothing is found in it.
            Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() || e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                self.done = true;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    /// The next entry: `None` after the last, and after an error.
    pub fn next_entry(&mut self) -> Option<io::Result<SizedEntry<'_>>> {
        if self.next.is_none()
            && !self.done
            && let Err(error) = self.read(false)
        {
            self.done = true;
            return Some(Err(error));
        }
        let at = self.next.take()?;
        let entry = bytes_of(&self.batch).get(at..)?;
        self.next = u32_at(entry, 0)
            .filter(|&length| length != 0)
            .map(|length| at + length as usize);
        let mut entry = SizedEntry::read(entry, self.layout)?;
        if entry.on_disk == 0 && entry.size > 0 && entry.attributes & (ELSEWHERE | FILE_ATTRIBUTE_DIRECTORY.0) == 0 {
            // A file compressed by `compact /exe`, as Windows does with its own on a small disk, lists like any other. What
            // it takes up is only said when it is asked for itself.
            entry.on_disk = compressed_size(&self.dir.join(entry.name())).unwrap_or(0);
        }
        entry.on_disk = beside_the_table(entry.size, entry.on_disk);
        Some(Ok(entry))
    }
}

/// The entry a [`SizedScan`] is at.
#[derive(Clone, Copy, Debug)]
pub struct SizedEntry<'a> {
    /// The name's UTF-16 units, as their bytes.
    name: &'a [u8],
    attributes: u32,
    size: u64,
    on_disk: u64,
    modified: u64,
    reparse_tag: u32,
    number: Option<u128>,
}

impl<'a> SizedEntry<'a> {
    /// The entry that `bytes` starts with. `None` when it runs past their end.
    fn read(bytes: &'a [u8], layout: Layout) -> Option<Self> {
        // The two layouts are the same up to the length of the name.
        let length = u32_at(bytes, offset_of!(FILE_FULL_DIR_INFO, FileNameLength))? as usize;
        let (tag, name, number) = match layout {
            Layout::Numbered => (
                offset_of!(FILE_ID_EXTD_DIR_INFO, ReparsePointTag),
                offset_of!(FILE_ID_EXTD_DIR_INFO, FileName),
                bytes
                    .get(offset_of!(FILE_ID_EXTD_DIR_INFO, FileId)..)?
                    .first_chunk()
                    .map(|number| u128::from_le_bytes(*number))
                    // A file system that doesn't number its files has this for each.
                    .filter(|&number| number != 0),
            ),
            // For a reparse point this says its tag, and else how long its extended attributes are.
            Layout::Plain => (
                offset_of!(FILE_FULL_DIR_INFO, EaSize),
                offset_of!(FILE_FULL_DIR_INFO, FileName),
                None,
            ),
        };
        let attributes = u32_at(bytes, offset_of!(FILE_FULL_DIR_INFO, FileAttributes))?;
        let is_reparse_point = attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0;
        Some(Self {
            name: bytes.get(name..name + length)?,
            attributes,
            size: u64_at(bytes, offset_of!(FILE_FULL_DIR_INFO, EndOfFile))?,
            on_disk: u64_at(bytes, offset_of!(FILE_FULL_DIR_INFO, AllocationSize))?,
            modified: u64_at(bytes, offset_of!(FILE_FULL_DIR_INFO, LastWriteTime))?,
            reparse_tag: if is_reparse_point { u32_at(bytes, tag)? } else { 0 },
            number,
        })
    }

    /// The name. It may hold an unpaired surrogate, which a `String` can't.
    #[must_use]
    pub fn name(&self) -> OsString {
        let units: Vec<u16> = self
            .name
            .as_chunks::<2>()
            .0
            .iter()
            .map(|unit| u16::from_le_bytes(*unit))
            .collect();
        OsString::from_wide(&units)
    }

    /// Whether it is `.` or `..`, the folder itself or its parent.
    #[must_use]
    pub fn is_dot(&self) -> bool {
        matches!(self.name, [b'.', 0] | [b'.', 0, b'.', 0])
    }

    /// Its `FILE_ATTRIBUTE_*` bits.
    #[must_use]
    pub const fn attributes(&self) -> u32 {
        self.attributes
    }

    /// Whether it is a folder.
    #[must_use]
    pub const fn is_folder(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    }

    /// Its size in bytes. A folder lists 0.
    #[must_use]
    pub const fn size(&self) -> u64 {
        self.size
    }

    /// What it takes up on the disk in bytes: whole clusters. A compressed or a sparse file takes up less than its size, and
    /// nothing one that is only in the cloud, or so small that NTFS keeps it in its table of files.
    #[must_use]
    pub const fn on_disk(&self) -> u64 {
        self.on_disk
    }

    /// When it was last written, in 100 ns ticks since 1601 (a `FILETIME`). 0 when the file system doesn't say.
    #[must_use]
    pub const fn modified(&self) -> u64 {
        self.modified
    }

    /// Its reparse point's tag. 0 for one that is no reparse point.
    #[must_use]
    pub const fn reparse_tag(&self) -> u32 {
        self.reparse_tag
    }

    /// Whether it stands for another item, as a symbolic link and a junction do. A folder of a cloud drive has a reparse
    /// point too, and is a folder like any other.
    #[must_use]
    pub const fn is_link(&self) -> bool {
        /// The bit that Windows' `IsReparseTagNameSurrogate` looks for.
        const NAME_SURROGATE: u32 = 0x2000_0000;
        self.reparse_tag & NAME_SURROGATE != 0
    }

    /// The file's number on its volume, which all names of one file have. `None` where the file system has no such numbers.
    #[must_use]
    pub const fn number(&self) -> Option<u128> {
        self.number
    }
}

/// The number at `at` in `bytes`.
fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..)?.first_chunk().map(|number| u32::from_le_bytes(*number))
}

/// The number at `at` in `bytes`, which Windows never has below 0.
fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let number = bytes
        .get(at..)?
        .first_chunk()
        .map(|number| i64::from_le_bytes(*number))?;
    Some(number.max(0).cast_unsigned())
}

/// Opens what is at `path`.
///
/// # Errors
///
/// When Windows doesn't open it.
fn open(path: &Path, access: u32, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<OwnedHandle> {
    let wide = wide_path(path);
    // SAFETY: `wide` ends in a zero and outlives the call.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            flags,
            None,
        )
    }?;
    // SAFETY: CreateFileW just returned this handle, and nothing else owns or closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// What the file at `path` takes up on the disk, as [`SizedEntry::on_disk`] says it. Only what is known of the file is read,
/// not the file, and a link is asked itself.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't say.
pub fn on_disk(path: &Path) -> io::Result<u64> {
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let file = open(path, FILE_READ_ATTRIBUTES.0, flags)?;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: the handle is open, and `info` is a local of the kind that `FileStandardInfo` fills, with its size.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            size_u32::<FILE_STANDARD_INFO>(),
        )
    }?;
    let [size, allocated] = [info.EndOfFile, info.AllocationSize].map(|bytes| bytes.max(0).cast_unsigned());
    Ok(beside_the_table(size, allocated))
}

/// What the compressed or sparse file at `path` takes up on the disk. Of any other file this is its size.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't say.
fn compressed_size(path: &Path) -> io::Result<u64> {
    let wide = wide_path(path);
    let mut high = 0;
    // SAFETY: `wide` ends in a zero and outlives the call, and `high` is a local the call writes.
    let low = unsafe { GetCompressedFileSizeW(PCWSTR(wide.as_ptr()), Some(&raw mut high)) };
    if low == INVALID_FILE_SIZE {
        // It is also the lower half of some sizes.
        // SAFETY: reads this thread's last error, which the call above set.
        let error = unsafe { GetLastError() };
        if error != NO_ERROR {
            return Err(io::Error::from_raw_os_error(error.0.cast_signed()));
        }
    }
    Ok((u64::from(high) << 32) | u64::from(low))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// A new folder for one test, under the temp folder.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glint-win-on-disk-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a test folder");
        folder
    }

    /// What a scan of `dir` says of each entry but `.` and `..`, by name.
    fn listed<T>(dir: &Path, of: impl Fn(&SizedEntry<'_>) -> T) -> Vec<(OsString, T)> {
        let mut scan = SizedScan::open(dir).expect("the folder is listed");
        let mut entries = Vec::new();
        while let Some(entry) = scan.next_entry() {
            let entry = entry.expect("the entry is read");
            if !entry.is_dot() {
                entries.push((entry.name(), of(&entry)));
            }
        }
        assert!(scan.next_entry().is_none(), "nothing after the last");
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    #[test]
    fn a_folder_lists_what_its_files_take_up_beside_what_the_other_listing_says() {
        // The name ends in a dot, which Windows' calls drop from a path without the prefix.
        let dir = folder("entries").join("dotted.");
        let verbatim = PathBuf::from(OsString::from_wide(&wide_path(&dir)[..wide_path(&dir).len() - 1]));
        std::fs::create_dir(&verbatim).expect("a folder");
        // An unpaired surrogate, which a `String` couldn't hold.
        let odd = OsString::from_wide(&[0x0061, 0xD800, 0x0062]);
        std::fs::write(verbatim.join(&odd), vec![7; 100_000]).expect("a file");
        std::fs::write(verbatim.join("empty"), []).expect("an empty file");
        std::fs::create_dir(verbatim.join("sub")).expect("a folder");
        let mut other = super::super::Scan::open(&dir, super::super::Wanted::All).expect("the folder is listed");
        let mut wanted = Vec::new();
        while let Some(found) = other.next_entry() {
            let found = found.expect("the entry is read");
            if !found.is_dot() {
                let said = (found.is_folder(), found.attributes(), found.size(), found.modified());
                wanted.push((found.name(), said));
            }
        }
        wanted.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(wanted.len(), 3);
        let said = listed(&dir, |e| (e.is_folder(), e.attributes(), e.size(), e.modified()));
        assert_eq!(said, wanted);
        for (name, (size, taken)) in listed(&dir, |entry| (entry.size(), entry.on_disk())) {
            let itself = on_disk(&dir.join(&name)).expect("it is asked itself");
            assert_eq!(taken, itself, "{name:?}");
            // No disk's clusters are larger than 2 MB.
            assert!(
                (size..=size.next_multiple_of(1 << 21)).contains(&taken),
                "{name:?}: {taken}"
            );
        }
        let _ = std::fs::remove_dir_all(folder("entries"));
    }

    #[test]
    fn a_file_in_the_table_of_files_takes_up_nothing_beside_it() {
        // As Windows gave them for files of these sizes: in the table, and in clusters of 4 KB and of 512 bytes.
        for (size, allocated) in [
            (0, 0),
            (1, 8),
            (267, 272),
            (504, 504),
            (505, 512),
            (720, 720),
            (3500, 3504),
        ] {
            assert_eq!(beside_the_table(size, allocated), 0, "{size} in {allocated}");
        }
        for (size, allocated) in [
            (1000, 4096),
            (4090, 4096),
            (4096, 4096),
            (300, 512),
            (9, 77_824),
            (u64::MAX, 8),
        ] {
            assert_eq!(beside_the_table(size, allocated), allocated, "{size} in {allocated}");
        }
        let dir = folder("small");
        for size in [6, 508, 512] {
            let file = dir.join("a.txt");
            std::fs::write(&file, vec![7; size]).expect("a file");
            let (listed_size, taken) = listed(&dir, |entry| (entry.size(), entry.on_disk()))[0].1;
            assert_eq!(listed_size, size as u64);
            assert_eq!(taken, on_disk(&file).expect("it is asked itself"));
            // A disk without such a table has a cluster for it.
            assert!(taken == 0 || taken >= 512, "{size}: {taken}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_junction_is_a_link_and_a_folder_isnt() {
        let dir = folder("links");
        std::fs::create_dir(dir.join("real")).expect("a folder");
        crate::files::make_junction(&dir.join("other"), &dir.join("real")).expect("a junction");
        let found = listed(&dir, |entry| (entry.is_folder(), entry.is_link()));
        std::fs::remove_dir(dir.join("other")).expect("the junction is removed");
        assert_eq!(found, [("other".into(), (true, true)), ("real".into(), (true, false))]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_entry_that_runs_past_the_end_is_none() {
        for (layout, name) in [
            (Layout::Plain, offset_of!(FILE_FULL_DIR_INFO, FileName)),
            (Layout::Numbered, offset_of!(FILE_ID_EXTD_DIR_INFO, FileName)),
        ] {
            let mut bytes = vec![0; name];
            bytes[offset_of!(FILE_FULL_DIR_INFO, FileNameLength)] = 10;
            bytes.extend("a.txt".encode_utf16().flat_map(u16::to_le_bytes));
            let read = |bytes| SizedEntry::read(bytes, layout).map(|entry| entry.name());
            assert_eq!(read(&bytes), Some("a.txt".into()));
            assert_eq!(read(&bytes[..bytes.len() - 2]), None, "a name past the end");
            assert_eq!(read(&bytes[..8]), None);
        }
    }

    #[test]
    fn the_names_of_one_file_have_one_number() {
        let dir = folder("numbers");
        std::fs::write(dir.join("a"), b"one file").expect("a file");
        std::fs::write(dir.join("b"), b"one file").expect("another");
        if std::fs::hard_link(dir.join("a"), dir.join("c")).is_ok() {
            let numbers = listed(&dir, |entry| (entry.size(), entry.number()));
            let [(_, (8, a)), (_, (8, b)), (_, (8, c))] = numbers.as_slice() else {
                panic!("three names of 8 bytes: {numbers:?}");
            };
            assert!(a.is_some() && a == c, "{numbers:?}");
            assert_ne!(a, b);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_of_more_than_one_batch_is_listed_to_its_end() {
        let dir = folder("batches");
        let names: Vec<OsString> = (0..700)
            .map(|n| format!("a file with a longer name {n:04}").into())
            .collect();
        for name in &names {
            std::fs::write(dir.join(name), []).expect("a file");
        }
        let listed: Vec<OsString> = listed(&dir, |_| ()).into_iter().map(|(name, ())| name).collect();
        assert_eq!(listed, names);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `compact` compresses a file in two ways: as NTFS does, and as Windows does with its own files, which then list like
    /// any other and seem to take up nothing.
    #[test]
    fn a_compressed_file_takes_up_less_than_its_size_either_way() {
        let dir = folder("compressed");
        for (name, how) in [("by the file system", None), ("by the system", Some("/exe:xpress4k"))] {
            let file = dir.join(name);
            std::fs::write(&file, b"many words alike ".repeat(40_000)).expect("a file");
            let compact = Command::new("compact.exe").arg("/c").args(how).arg(&file).output();
            if !compact.is_ok_and(|done| done.status.success()) {
                // Only NTFS can.
                continue;
            }
            let entries = listed(&dir, |entry| (entry.size(), entry.on_disk()));
            let (size, taken) = entries
                .iter()
                .find(|(listed, _)| listed == name)
                .expect("it is listed")
                .1;
            assert_eq!(size, 680_000);
            // One that wouldn't get any smaller is left as it is, and it has more than its size then.
            assert!((1..size).contains(&taken), "{name}: {taken} of {size}");
            assert_eq!(taken, on_disk(&file).expect("it is asked itself"), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_isnt_there_has_no_size() {
        let missing = std::env::temp_dir().join("glint-win-no-such-folder").join("deeper");
        assert_eq!(
            SizedScan::open(&missing).map(drop).map_err(|e| e.kind()),
            Err(io::ErrorKind::NotFound)
        );
        assert!(on_disk(&missing).is_err() && compressed_size(&missing).is_err());
    }
}
