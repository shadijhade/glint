//! Files, folders and drives.

use super::{AlignedBuf, Handle, os_error, wide};
use crate::num;
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{
    FILE_COMPLETE_IF_OPLOCKED, FILE_OPEN, FILE_OPEN_BY_FILE_ID, FILE_OPEN_FOR_BACKUP_INTENT, FILE_OPEN_NO_RECALL,
    FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
};
use windows::Win32::Foundation::{
    FILETIME, HANDLE, MAX_PATH, OBJ_CASE_INSENSITIVE, OBJECT_ATTRIBUTE_FLAGS, STATUS_NAME_TOO_LONG,
    STATUS_OPLOCK_BREAK_IN_PROGRESS, UNICODE_STRING,
};
use windows::Win32::Storage::FileSystem::{
    ExtendedFileIdType, FILE_ACCESS_RIGHTS, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_FLAGS_AND_ATTRIBUTES, FILE_ID_128, FILE_ID_DESCRIPTOR, FILE_ID_DESCRIPTOR_0, FILE_INFO_BY_HANDLE_CLASS,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FileTimeToLocalFileTime,
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetDriveTypeW, GetFileAttributesW,
    GetFileInformationByHandleEx, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNamesForVolumeNameW,
    INVALID_FILE_ATTRIBUTES, OpenFileById, SYNCHRONIZE,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::core::{PCWSTR, PWSTR};

/// Fills `buf` with the information that `class` names about an open file.
///
/// # Errors
///
/// Any error from Windows for `class` on `file`.
pub fn file_information(
    file: &Handle,
    class: FILE_INFO_BY_HANDLE_CLASS,
    buf: &mut AlignedBuf,
) -> windows::core::Result<()> {
    // SAFETY: `file` is open, and `buf` is passed with its length. It is aligned for every class.
    unsafe {
        GetFileInformationByHandleEx(
            file.0,
            class,
            buf.as_mut_ptr().cast(),
            u32::try_from(buf.len()).unwrap_or(u32::MAX),
        )
    }
}

/// Opens the file with id `id` on the volume of `volume`, an open handle on any file of it, with `access`. A
/// junction or link is opened as itself. Without `FILE_FLAG_OPEN_REPARSE_POINT` a junction's open fails as if it
/// were gone. No path is followed, so nothing renamed or replaced since the id was read can lead elsewhere.
///
/// # Errors
///
/// Any error from `OpenFileById`, such as that the file is gone.
pub fn open_by_id(volume: &Handle, id: u128, access: u32) -> windows::core::Result<File> {
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: num::size_u32::<FILE_ID_DESCRIPTOR>(),
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            ExtendedFileId: FILE_ID_128 {
                Identifier: id.to_le_bytes(),
            },
        },
    };
    // SAFETY: `volume` is the caller's open handle, `descriptor` is a local with its size set, and no security
    // attributes are passed. Only the `File` owns the new handle.
    unsafe {
        OpenFileById(
            volume.0,
            &raw const descriptor,
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
        .map(|file| File::from_raw_handle(file.0))
    }
}

/// Opens the entry `name` of `folder` to read its attributes, as itself (a link isn't followed).
///
/// # Errors
///
/// Any error from `NtCreateFile`, such as that the entry is gone, and `STATUS_NAME_TOO_LONG` for a name longer than
/// a `UNICODE_STRING` holds.
pub fn open_in(folder: &Handle, name: &OsStr) -> windows::core::Result<Handle> {
    let mut units: Vec<u16> = name.encode_wide().collect();
    let bytes = u16::try_from(units.len() * 2).map_err(|_| windows::core::Error::from(STATUS_NAME_TOO_LONG))?;
    let object = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(units.as_mut_ptr()),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: num::size_u32::<OBJECT_ATTRIBUTES>(),
        RootDirectory: folder.0,
        ObjectName: &raw const object,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: `units`, `object` and `attributes` live through the call, `folder` is an open handle, and the two
    // outputs are ours.
    let status = unsafe {
        NtCreateFile(
            &raw mut handle,
            FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &raw const attributes,
            &raw mut status_block,
            None,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_OPEN_REPARSE_POINT | FILE_OPEN_FOR_BACKUP_INTENT | FILE_SYNCHRONOUS_IO_NONALERT,
            None,
            0,
        )
    };
    status.ok()?;
    Ok(Handle(handle))
}

/// What `open_by_reference` gives back when the open itself works.
pub enum ByReference {
    File(Handle),
    /// Another program holds the file with an oplock, which Windows has started to break. The handle is closed
    /// rather than wait for the program to let go.
    OplockBreaking,
}

/// Opens the file or folder with the NTFS file reference `reference` on the volume that `root` is open on, with
/// `access`: no path, a link opened as itself, every share mode, nothing fetched for a file whose data is kept
/// somewhere else (a cloud folder's), and no waiting for a program that holds it with an oplock.
///
/// # Errors
///
/// Any error from `NtCreateFile`, such as that no file has the reference or that the caller may not open it.
pub fn open_by_reference(root: &Handle, reference: u64, access: u32) -> windows::core::Result<ByReference> {
    // The reference's 8 bytes are the name, as `FILE_OPEN_BY_FILE_ID` wants.
    let mut id = reference;
    let name = UNICODE_STRING {
        Length: 8,
        MaximumLength: 8,
        Buffer: PWSTR((&raw mut id).cast()),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: num::size_u32::<OBJECT_ATTRIBUTES>(),
        RootDirectory: root.0,
        ObjectName: &raw const name,
        Attributes: OBJECT_ATTRIBUTE_FLAGS(0),
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: `id`, `name` and `attributes` live through the call, `root` is an open handle, and the two outputs are
    // ours.
    let status = unsafe {
        NtCreateFile(
            &raw mut handle,
            FILE_ACCESS_RIGHTS(access) | SYNCHRONIZE,
            &raw const attributes,
            &raw mut status_block,
            None,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_OPEN_BY_FILE_ID
                | FILE_COMPLETE_IF_OPLOCKED
                | FILE_OPEN_REPARSE_POINT
                | FILE_OPEN_NO_RECALL
                | FILE_OPEN_FOR_BACKUP_INTENT
                | FILE_SYNCHRONOUS_IO_NONALERT,
            None,
            0,
        )
    };
    status.ok()?;
    let handle = Handle(handle);
    if status == STATUS_OPLOCK_BREAK_IN_PROGRESS {
        return Ok(ByReference::OplockBreaking);
    }
    Ok(ByReference::File(handle))
}

/// What `GetDriveTypeW` returns for a fixed drive and for a network drive.
pub const DRIVE_FIXED: u32 = 3;
pub const DRIVE_REMOTE: u32 = 4;

/// The type of the drive whose root folder is `root`, such as `C:\`.
pub fn drive_type(root: &str) -> u32 {
    let root = wide(root);
    // SAFETY: `root` ends in a NUL and outlives the call.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }
}

/// The letters of the fixed drives.
pub fn fixed_drives() -> impl Iterator<Item = char> {
    // SAFETY: the call takes nothing and returns a bit mask.
    let letters = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(move |(i, _)| letters & (1 << i) != 0)
        .map(|(_, letter)| letter)
        .filter(|letter| drive_type(&format!(r"{letter}:\")) == DRIVE_FIXED)
}

/// The serial number and file system ("NTFS") of the volume whose root folder is `root`.
///
/// # Errors
///
/// Any error from Windows for the volume `root`.
pub fn volume_information(root: &str) -> io::Result<(u32, String)> {
    let root = wide(root);
    let mut serial = 0;
    let mut name = [0u16; MAX_PATH as usize + 1];
    // SAFETY: `root` ends in a NUL and outlives the call. `serial` is a local, and `name` is passed with its length.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            None,
            Some(&raw mut serial),
            None,
            None,
            Some(&mut name),
        )
    }
    .map_err(os_error)?;
    let name = name.split(|&unit| unit == 0).next().unwrap_or_default();
    Ok((serial, String::from_utf16_lossy(name)))
}

/// Every volume's name (\\?\Volume{…}\).
pub fn volume_names() -> Vec<String> {
    let mut out = Vec::new();
    let mut name = [0u16; 80];
    // SAFETY: the name buffer goes as a slice, with its length.
    let Ok(search) = unsafe { FindFirstVolumeW(&mut name) }.map(VolumeSearch) else {
        return out;
    };
    loop {
        out.push(String::from_utf16_lossy(
            &name[..name.iter().position(|&c| c == 0).unwrap_or(name.len())],
        ));
        // SAFETY: `search` is open, and the name buffer goes as a slice, with its length.
        if unsafe { FindNextVolumeW(search.0, &mut name) }.is_err() {
            break;
        }
    }
    out
}

/// A search of the volumes, from `FindFirstVolumeW`, closed when dropped.
struct VolumeSearch(HANDLE);

impl Drop for VolumeSearch {
    fn drop(&mut self) {
        // A close that fails leaves nothing to undo, as the search is over either way.
        // SAFETY: the search is open, and nothing uses it after this.
        let _ = unsafe { FindVolumeClose(self.0) };
    }
}

/// The paths where the volume `volume` (\\?\Volume{…}\) is mounted, such as `C:\`.
///
/// # Errors
///
/// Any error from Windows for the volume, such as `ERROR_MORE_DATA` when its paths take more than 1024 characters.
pub fn volume_mount_paths(volume: &str) -> windows::core::Result<Vec<String>> {
    let mut paths = [0u16; 1024];
    let mut len = 0u32;
    let name = wide(volume);
    // SAFETY: `name` ends in a NUL and outlives the call; the buffer goes as a slice and `len` is a local.
    unsafe { GetVolumePathNamesForVolumeNameW(PCWSTR(name.as_ptr()), Some(&mut paths), &raw mut len) }?;
    // Zero-ended paths, then an empty one.
    Ok(paths
        .split(|&c| c == 0)
        .filter(|path| !path.is_empty())
        .map(String::from_utf16_lossy)
        .collect())
}

/// The attributes of the file or folder at `path`.
///
/// # Errors
///
/// Any error from Windows for `path`, such as that nothing is there.
pub fn file_attributes(path: &Path) -> io::Result<u32> {
    let path = wide(path);
    // SAFETY: `path` ends in a NUL and outlives the call.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(path.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }
    Ok(attributes)
}

/// `utc`, a Windows file time (100 ns ticks since 1601), in this PC's time zone; None when Windows can't convert it.
pub fn local_file_time(utc: i64) -> Option<i64> {
    let [l0, l1, l2, l3, h0, h1, h2, h3] = utc.to_le_bytes();
    let at = FILETIME {
        dwLowDateTime: u32::from_le_bytes([l0, l1, l2, l3]),
        dwHighDateTime: u32::from_le_bytes([h0, h1, h2, h3]),
    };
    let mut local = FILETIME::default();
    // SAFETY: the call reads one local structure and writes another.
    unsafe { FileTimeToLocalFileTime(&raw const at, &raw mut local) }.ok()?;
    Some(i64::from(local.dwHighDateTime) << 32 | i64::from(local.dwLowDateTime))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Foundation::STATUS_OBJECT_NAME_NOT_FOUND;
    use windows::Win32::Storage::FileSystem::FILE_LIST_DIRECTORY;

    #[test]
    fn opens_an_entry_of_a_folder_and_says_why_it_cant() {
        let dir = std::env::temp_dir().join(format!("glint-open-in-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        let folder: Handle = std::fs::OpenOptions::new()
            .access_mode((FILE_LIST_DIRECTORY | SYNCHRONIZE).0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(&dir)
            .unwrap()
            .into();
        let found = open_in(&folder, OsStr::new("a.txt")).map(drop);
        let missing = open_in(&folder, OsStr::new("b.txt")).map(drop);
        let too_long = open_in(&folder, OsStr::new(&"n".repeat(40_000))).map(drop);
        drop(folder);
        std::fs::remove_dir_all(&dir).unwrap();
        found.unwrap();
        assert_eq!(missing.unwrap_err().code(), STATUS_OBJECT_NAME_NOT_FOUND.to_hresult());
        assert_eq!(too_long.unwrap_err().code(), STATUS_NAME_TOO_LONG.to_hresult());
    }

    #[test]
    fn reads_the_attributes_of_a_folder_and_says_when_nothing_is_there() {
        let attributes = file_attributes(&std::env::temp_dir()).unwrap();
        assert_ne!(
            attributes & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY.0,
            0
        );
        let missing = std::env::temp_dir().join(format!("glint-no-such-{}", std::process::id()));
        assert_eq!(file_attributes(&missing).unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_file_time_in_local_time_is_within_a_day_of_utc() {
        // 2024-06-15 12:00:00 UTC.
        let utc = 133_629_648_000_000_000;
        let local = local_file_time(utc).unwrap();
        assert!((local - utc).abs() <= 14 * 3600 * 10_000_000, "{}", local - utc);
    }

    #[test]
    fn finds_the_volume_the_system_drive_is_mounted_from() {
        let root = format!(r"{}\", std::env::var("SystemDrive").unwrap());
        let mounted: Vec<Vec<String>> = volume_names()
            .iter()
            .map(|volume| volume_mount_paths(volume).unwrap_or_default())
            .collect();
        assert!(
            mounted.iter().any(|paths| paths.contains(&root)),
            "{root} in {mounted:?}"
        );
    }
}
