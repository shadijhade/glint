//! A folder's entries with what each takes of its drive, which a [`Scan`](super::Scan) doesn't know, and the same of one
//! file.

use super::streams::bytes_of;
use crate::text::{exact_path, from_wide};
use glint_num::size_u32;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::offset_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_ACCESS_RIGHTS, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAGS_AND_ATTRIBUTES, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_STANDARD_INFO, FileFullDirectoryInfo, FileStandardInfo, GetFileInformationByHandleEx,
};

/// How much of a folder's list is read at a time, in bytes.
const ROOM: usize = 64 << 10;

/// An entry of a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listed<'a> {
    /// The name's UTF-16LE bytes.
    name: &'a [u8],
    /// Its `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    /// Its size in bytes, 0 for a folder.
    pub size: u64,
    /// What it takes of its drive in bytes, 0 for a folder: less than its size for a compressed file, and nothing for one
    /// that is only in the cloud, or so small that NTFS keeps it in its table of files.
    pub on_disk: u64,
    /// Its reparse point's tag. 0 when it has none.
    tag: u32,
}

impl Listed<'_> {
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
        from_wide(&units)
    }

    /// Whether it is a folder.
    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
    }

    /// Whether it stands for another item, as a symbolic link and a junction do. A folder of a cloud drive has a reparse
    /// point too, and is a folder like any other.
    #[must_use]
    pub fn is_link(&self) -> bool {
        /// The bit that Windows' `IsReparseTagNameSurrogate` looks for.
        const NAME_SURROGATE: u32 = 0x2000_0000;
        self.tag & NAME_SURROGATE != 0
    }
}

/// Calls `each` with every entry of `folder`, except for `.` and `..`.
///
/// # Errors
///
/// When `folder` can't be opened, or can't be read to its end.
pub fn each_entry(folder: &Path, mut each: impl FnMut(Listed<'_>)) -> io::Result<()> {
    let folder = open(folder, FILE_LIST_DIRECTORY, FILE_FLAG_BACKUP_SEMANTICS)?;
    let mut room = vec![0u64; ROOM / 8];
    let size = u32::try_from(ROOM).unwrap_or(u32::MAX);
    loop {
        // SAFETY: the handle is open as long as `folder`. `room` has the `size` bytes that the call is told, aligned to 8
        // as an array of `u64`.
        let read = unsafe {
            GetFileInformationByHandleEx(
                HANDLE(folder.as_raw_handle()),
                FileFullDirectoryInfo,
                room.as_mut_ptr().cast(),
                size,
            )
        };
        match read {
            Ok(()) => each_listed(bytes_of(&room), &mut each),
            // An empty drive has no first entry either.
            Err(end)
                if [ERROR_NO_MORE_FILES, ERROR_FILE_NOT_FOUND]
                    .iter()
                    .any(|error| error.to_hresult() == end.code()) =>
            {
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Calls `each` with every entry in `list`, a buffer of `FILE_FULL_DIR_INFO` entries, except for `.` and `..`. One that
/// runs past the end ends it.
fn each_listed(list: &[u8], each: &mut impl FnMut(Listed<'_>)) {
    let mut rest = Some(list);
    while let Some(entry) = rest {
        let (Some(next), Some(size), Some(on_disk), Some(attributes), Some(length), Some(tag)) = (
            u32_at(entry, offset_of!(FILE_FULL_DIR_INFO, NextEntryOffset)),
            i64_at(entry, offset_of!(FILE_FULL_DIR_INFO, EndOfFile)),
            i64_at(entry, offset_of!(FILE_FULL_DIR_INFO, AllocationSize)),
            u32_at(entry, offset_of!(FILE_FULL_DIR_INFO, FileAttributes)),
            u32_at(entry, offset_of!(FILE_FULL_DIR_INFO, FileNameLength)),
            // For an item with a reparse point this isn't the size of its extended attributes.
            u32_at(entry, offset_of!(FILE_FULL_DIR_INFO, EaSize)),
        ) else {
            return;
        };
        let name = entry
            .get(offset_of!(FILE_FULL_DIR_INFO, FileName)..)
            .and_then(|name| name.get(..length as usize));
        let Some(name) = name else { return };
        if name != b".\0" && name != b".\0.\0" {
            let is_folder = attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
            let (size, on_disk) = if is_folder { (0, 0) } else { (size, on_disk) };
            each(Listed {
                name,
                attributes,
                size: size.max(0).cast_unsigned(),
                on_disk: taken(on_disk),
                tag: if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
                    0
                } else {
                    tag
                },
            });
        }
        rest = entry.get(next as usize..).filter(|_| next != 0);
    }
}

/// What a file takes of its drive that has so many bytes `allocated`. A file in the table of files says how much of that it
/// fills, which is less than the smallest part of a drive. Windows' own window says 0 then as well.
fn taken(allocated: i64) -> u64 {
    let allocated = allocated.max(0).cast_unsigned();
    if allocated < 512 { 0 } else { allocated }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..)?.first_chunk().map(|number| u32::from_le_bytes(*number))
}

fn i64_at(bytes: &[u8], at: usize) -> Option<i64> {
    bytes.get(at..)?.first_chunk().map(|number| i64::from_le_bytes(*number))
}

/// What the file at `path` takes of its drive in bytes, as [`Listed::on_disk`]. Asking never downloads a cloud file.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't read it.
pub fn size_on_disk(path: &Path) -> io::Result<u64> {
    let itself = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    let file = open(path, FILE_READ_ATTRIBUTES, itself)?;
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: the handle is open as long as `file`. `info` is a local of the kind that `FileStandardInfo` fills, and the
    // call is told its size.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            size_u32::<FILE_STANDARD_INFO>(),
        )
    }?;
    Ok(taken(info.AllocationSize))
}

/// Opens the file or folder at `path` for `access` only, which others may go on writing, renaming and deleting.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't open it.
fn open(path: &Path, access: FILE_ACCESS_RIGHTS, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access.0)
        .custom_flags(flags.0)
        .open(exact_path(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::process::Command;

    /// A new folder for one test, under the temp folder.
    fn folder(test: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("glint-win-listing-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a test folder");
        folder
    }

    /// Every entry of `folder`: its name, whether it is a folder, its size, and what it takes of the drive.
    fn entries(folder: &Path) -> Vec<(OsString, bool, u64, u64)> {
        let mut entries = Vec::new();
        each_entry(folder, |entry| {
            entries.push((entry.name(), entry.is_folder(), entry.size, entry.on_disk));
        })
        .expect("the folder is read");
        entries.sort();
        entries
    }

    #[test]
    fn a_folder_lists_its_entries_with_what_each_takes_of_the_drive() {
        let dir = folder("entries");
        // An unpaired surrogate, which a `String` couldn't hold.
        let odd = OsString::from_wide(&[0x0061, 0xD800, 0x0062]);
        std::fs::write(dir.join(&odd), vec![1; 70_000]).expect("a file");
        std::fs::create_dir(dir.join("sub")).expect("a folder");
        let found = entries(&dir);
        assert_eq!(found.len(), 2, "{found:?}");
        let (name, is_folder, size, on_disk) = &found[0];
        assert_eq!((name, *is_folder, *size), (&odd, false, 70_000));
        assert!(*on_disk >= 70_000, "whole clusters: {on_disk}");
        assert_eq!(found[1], ("sub".into(), true, 0, 0));
        assert_eq!(size_on_disk(&dir.join(&odd)).expect("the file is known"), *on_disk);
        assert_eq!(entries(&dir.join("sub")), []);
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
    }

    #[test]
    fn a_file_in_the_table_of_files_takes_nothing_more_of_the_drive() {
        assert_eq!([-1, 0, 8, 504, 512, 4096].map(taken), [0, 0, 0, 0, 512, 4096]);
        let dir = folder("small");
        std::fs::write(dir.join("a.txt"), "a note").expect("a file");
        let on_disk = entries(&dir)[0].3;
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
        // A drive without such a table has a part of its own for it.
        assert!(on_disk == 0 || on_disk >= 512, "{on_disk}");
    }

    #[test]
    fn a_junction_is_a_link_and_a_folder_isnt() {
        let dir = folder("links");
        std::fs::create_dir(dir.join("real")).expect("a folder");
        crate::files::make_junction(&dir.join("other"), &dir.join("real")).expect("a junction");
        let mut found = Vec::new();
        each_entry(&dir, |entry| {
            found.push((entry.name(), entry.is_folder(), entry.is_link()));
        })
        .expect("it is read");
        found.sort();
        std::fs::remove_dir(dir.join("other")).expect("the junction is removed");
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
        assert_eq!(found, [("other".into(), true, true), ("real".into(), true, false)]);
    }

    #[test]
    fn a_compressed_file_takes_less_than_its_size() {
        let dir = folder("compressed");
        let file = dir.join("zeros.bin");
        std::fs::write(&file, vec![0; 1 << 20]).expect("a file");
        let compressed = Command::new("compact").arg("/c").arg(&file).output().expect("it runs");
        let (whole, on_disk) = (entries(&dir)[0].2, size_on_disk(&file).expect("the file is known"));
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
        assert_eq!(whole, 1 << 20);
        // A drive that compresses nothing, as a Dev Drive, says so.
        assert!(on_disk < whole || !compressed.status.success(), "{on_disk}");
    }

    #[test]
    fn a_long_list_is_read_in_parts() {
        let dir = folder("long");
        let long = "a".repeat(200);
        for at in 0..400 {
            std::fs::write(dir.join(format!("{at} {long}")), "x").expect("a file");
        }
        assert_eq!(entries(&dir).len(), 400, "more than {ROOM} bytes of names");
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
    }

    #[test]
    fn a_missing_folder_and_a_file_have_no_entries_and_say_so() {
        let dir = folder("missing");
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").expect("a file");
        let missing = each_entry(&dir.join("none"), |_| panic!("nothing is there"));
        assert_eq!(missing.map_err(|e| e.kind()), Err(io::ErrorKind::NotFound));
        assert!(each_entry(&file, |_| panic!("a file has no entries")).is_err());
        assert!(size_on_disk(&dir.join("none")).is_err());
        std::fs::remove_dir_all(&dir).expect("the folder is removed");
    }

    /// The bytes of an entry called `name`, with another one `next` bytes on unless that is 0.
    fn entry(name: &str, next: u32) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut bytes = vec![0; offset_of!(FILE_FULL_DIR_INFO, FileName)];
        bytes[..4].copy_from_slice(&next.to_le_bytes());
        let length = u32::try_from(units.len()).expect("a short name").to_le_bytes();
        bytes[offset_of!(FILE_FULL_DIR_INFO, FileNameLength)..][..4].copy_from_slice(&length);
        bytes.extend(units);
        bytes
    }

    fn names(list: &[u8]) -> Vec<OsString> {
        let mut names = Vec::new();
        each_listed(list, &mut |entry| names.push(entry.name()));
        names
    }

    #[test]
    fn a_list_that_is_cut_short_ends_with_the_last_whole_entry() {
        let mut first = entry("a.txt", 80);
        first.resize(80, 0);
        let list = [first, entry("b.txt", 0)].concat();
        assert_eq!(names(&list), ["a.txt", "b.txt"]);
        assert_eq!(names(&list[..list.len() - 2]), ["a.txt"], "a name past the end");
        assert_eq!(names(&[]).len(), 0);
        assert_eq!(names(&entry("c.txt", u32::MAX)), ["c.txt"], "the next one past the end");
        assert_eq!(names(&entry(".", 0)).len() + names(&entry("..", 0)).len(), 0);
    }
}
