//! A file's or folder's attributes, size and dates, read and set by path without opening it so that asking never
//! downloads a cloud file, and the identity and dates of an open one.

use crate::text::wide_path;
use glint_num::size_u32;
use std::io;
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::path::Path;
use windows::Win32::Foundation::{FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_INFO, FILE_TYPE_DISK, FileIdInfo,
    GetFileAttributesExW, GetFileAttributesW, GetFileExInfoStandard, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetFileTime, GetFileType, INVALID_FILE_ATTRIBUTES, SetFileAttributesW, SetFileTime,
    WIN32_FILE_ATTRIBUTE_DATA,
};
use windows::core::PCWSTR;

/// A file's or folder's attributes, size and dates, as `GetFileAttributesExW` gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metadata {
    /// Its `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    /// Its size in bytes. For a folder, the size of its own entry: its index of names.
    pub size: u64,
    /// When it was made, in 100 ns ticks since 1601 (a `FILETIME`). 0 when the file system doesn't say.
    pub created: u64,
    /// When it was last written, in the same ticks.
    pub modified: u64,
    /// When it was last read, in the same ticks. Windows may be set not to keep this up to date.
    pub accessed: u64,
}

/// What Windows knows of `path` without opening it.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't read it.
pub fn metadata(path: &Path) -> io::Result<Metadata> {
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    let wide = wide_path(path);
    // SAFETY: `wide` ends in a zero and outlives the call; `data` is a `WIN32_FILE_ATTRIBUTE_DATA`, the structure
    // `GetFileExInfoStandard` fills.
    unsafe { GetFileAttributesExW(PCWSTR(wide.as_ptr()), GetFileExInfoStandard, (&raw mut data).cast()) }?;
    let ticks = |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
    Ok(Metadata {
        attributes: data.dwFileAttributes,
        size: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
        created: ticks(data.ftCreationTime),
        modified: ticks(data.ftLastWriteTime),
        accessed: ticks(data.ftLastAccessTime),
    })
}

/// The `FILE_ATTRIBUTE_*` bits of the file or folder at `path`.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't read it.
pub fn attributes(path: &Path) -> io::Result<u32> {
    let wide = wide_path(path);
    // SAFETY: `wide` ends in a zero and outlives the call.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        Err(io::Error::last_os_error())
    } else {
        Ok(attributes)
    }
}

/// Sets every `FILE_ATTRIBUTE_*` bit of the file or folder at `path` to the one in `attributes`.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows won't change it.
pub fn set_attributes(path: &Path, attributes: u32) -> io::Result<()> {
    let wide = wide_path(path);
    // SAFETY: `wide` ends in a zero and outlives the call.
    unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }?;
    Ok(())
}

/// The serial number of a file's volume and the file's index there, which tell it from every other file. Two hard links
/// to one file have one identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Identity {
    /// The serial number of the volume the file is on.
    pub volume_serial: u32,
    /// The file's index on its volume, which is 0 where the file system has none.
    pub file_index: u64,
}

/// The identity of the open file or folder `file`.
///
/// # Errors
///
/// When Windows can't read it, as when the handle wasn't opened with the right to read attributes.
pub fn identity(file: &impl AsHandle) -> io::Result<Identity> {
    let info = information(file)?;
    Ok(Identity {
        volume_serial: info.dwVolumeSerialNumber,
        file_index: (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    })
}

/// How many names the open file or folder `file` has on its volume: one, and one more for each other hard link to it.
///
/// # Errors
///
/// As [`identity`].
pub fn links(file: &impl AsHandle) -> io::Result<u32> {
    information(file).map(|info| info.nNumberOfLinks)
}

/// What Windows knows of the open file or folder `file`.
///
/// # Errors
///
/// As [`identity`].
fn information(file: &impl AsHandle) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call; `info` is a local the call
    // fills.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_handle().as_raw_handle()), &raw mut info) }?;
    Ok(info)
}

/// An [`Identity`] with all of the file's number on its volume. ReFS, which a Dev Drive has, numbers files with 128 bits,
/// and doesn't promise that half of them tell one from another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LongIdentity {
    /// The serial number of the volume the file is on.
    pub volume_serial: u64,
    /// The file's number on its volume.
    pub file_id: u128,
}

/// The identity of the open file or folder `file`, with all of its number.
///
/// # Errors
///
/// When Windows can't read it, or the file system has no such numbers, as FAT and many a server don't.
pub fn long_identity(file: &impl AsHandle) -> io::Result<LongIdentity> {
    let mut info = FILE_ID_INFO::default();
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call; `info` is a local of the kind
    // that `FileIdInfo` fills, and the call is told its size.
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_handle().as_raw_handle()),
            FileIdInfo,
            (&raw mut info).cast(),
            size_u32::<FILE_ID_INFO>(),
        )
    }?;
    Ok(LongIdentity {
        volume_serial: info.VolumeSerialNumber,
        file_id: u128::from_le_bytes(info.FileId.Identifier),
    })
}

/// Whether the open `file` is one of a disk or a share. A link can lead to a pipe too, which may never come to an end for
/// whoever reads it.
#[must_use]
pub fn is_on_disk(file: &impl AsHandle) -> bool {
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call.
    unsafe { GetFileType(HANDLE(file.as_handle().as_raw_handle())) == FILE_TYPE_DISK }
}

/// The three dates of a file or folder, as Windows keeps them, to give back unchanged. Unlike std's `FileTimes`, a
/// date of 0 goes back as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dates {
    created: FILETIME,
    accessed: FILETIME,
    written: FILETIME,
}

/// The dates of the open file or folder `file`.
///
/// # Errors
///
/// When Windows can't read them, as when the handle wasn't opened with the right to read attributes.
pub fn dates(file: &impl AsHandle) -> io::Result<Dates> {
    let mut dates = Dates {
        created: FILETIME::default(),
        accessed: FILETIME::default(),
        written: FILETIME::default(),
    };
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call, and the three dates are
    // fields of a local the call writes.
    unsafe {
        GetFileTime(
            HANDLE(file.as_handle().as_raw_handle()),
            Some(&raw mut dates.created),
            Some(&raw mut dates.accessed),
            Some(&raw mut dates.written),
        )
    }?;
    Ok(dates)
}

/// Gives the open file or folder `file` the dates `dates`.
///
/// # Errors
///
/// When Windows can't set them, as when the handle wasn't opened with the right to write attributes.
pub fn set_dates(file: &impl AsHandle, dates: &Dates) -> io::Result<()> {
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call, and the call only reads the
    // three dates.
    unsafe {
        SetFileTime(
            HANDLE(file.as_handle().as_raw_handle()),
            Some(&raw const dates.created),
            Some(&raw const dates.accessed),
            Some(&raw const dates.written),
        )
    }?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

    #[test]
    fn a_file_and_a_folder_are_known_without_opening_them() {
        let dir = std::env::temp_dir().join(format!("glint-win-metadata-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let file = dir.join("five.txt");
        std::fs::write(&file, b"hello").expect("a file");
        let found = metadata(&file).expect("the file is known");
        assert_eq!((found.size, found.attributes & FILE_ATTRIBUTE_DIRECTORY.0), (5, 0));
        assert!(found.created > 0 && found.modified >= found.created && found.accessed >= found.created);
        let folder = metadata(&dir).expect("the folder is known");
        assert_ne!(folder.attributes & FILE_ATTRIBUTE_DIRECTORY.0, 0);
        assert_eq!(
            metadata(&dir.join("missing")).map_err(|e| e.kind()),
            Err(io::ErrorKind::NotFound)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn attributes_are_set_and_read_and_a_hard_link_has_its_files_identity() {
        use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY};
        let dir = std::env::temp_dir().join(format!("glint-win-attributes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a test folder");
        let file = dir.join("file.txt");
        std::fs::write(&file, b"kept").expect("a file");
        let both = FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_READONLY.0;
        set_attributes(&file, both).expect("attributes set");
        assert_eq!(attributes(&file).expect("the attributes") & both, both);
        set_attributes(&file, FILE_ATTRIBUTE_HIDDEN.0).expect("read-only cleared");
        assert_eq!(
            attributes(&file).expect("the attributes") & both,
            FILE_ATTRIBUTE_HIDDEN.0
        );
        assert_eq!(
            attributes(&dir.join("missing")).map_err(|e| e.kind()),
            Err(io::ErrorKind::NotFound)
        );
        let (link, other) = (dir.join("link.txt"), dir.join("other.txt"));
        std::fs::hard_link(&file, &link).expect("a hard link");
        std::fs::write(&other, b"other").expect("another file");
        let identities_of = |path: &Path| {
            let file = std::fs::File::open(path).expect("an open file");
            let short = identity(&file).expect("an identity");
            let long = long_identity(&file).expect("a long one");
            ((short, long), links(&file).expect("the links"))
        };
        assert_eq!(identities_of(&file), identities_of(&link));
        assert_ne!(identities_of(&file).0, identities_of(&other).0);
        assert_eq!((identities_of(&file).1, identities_of(&other).1), (2, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_files_dates_go_back_after_a_write() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("glint-win-dates-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let path = dir.join("dated.txt");
        std::fs::write(&path, b"first").expect("a file");
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .expect("the file opens to write");
        let before = dates(&file).expect("its dates");
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_hours(24))
            .expect("another date");
        file.write_all(b" and more").expect("a write");
        let moved = dates(&file).expect("its dates after");
        set_dates(&file, &before).expect("the dates go back");
        let after = dates(&file).expect("its dates at the end");
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_ne!(moved, before, "the date moved");
        assert_eq!(after, before);
    }
}
