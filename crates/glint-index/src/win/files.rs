//! Files, folders and drives.

use super::{AlignedBuf, Handle, SyncHandle, os_error, wide};
use crate::num;
use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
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
    FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetDiskFreeSpaceW, GetDriveTypeW, GetFileAttributesW,
    GetFileInformationByHandleEx, GetLogicalDrives, GetVolumeInformationW, GetVolumePathNamesForVolumeNameW,
    INVALID_FILE_ATTRIBUTES, OpenFileById, QueryDosDeviceW, SYNCHRONIZE,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
#[cfg(test)]
use windows::Win32::System::IO::OVERLAPPED;
#[cfg(test)]
use windows::Win32::System::Ioctl::{REQUEST_OPLOCK_INPUT_BUFFER, REQUEST_OPLOCK_OUTPUT_BUFFER};
use windows::core::{PCWSTR, PWSTR};

/// Fills `buf` with the information that `class` names about an open file.
///
/// # Errors
///
/// Any error from Windows for `class` on `file`.
pub(crate) fn file_information(
    file: &Handle,
    class: FILE_INFO_BY_HANDLE_CLASS,
    buf: &mut AlignedBuf,
) -> windows::core::Result<()> {
    // SAFETY: `file` is open, and `buf` is passed with its length. It is aligned for every class.
    unsafe {
        GetFileInformationByHandleEx(
            file.raw(),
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
pub(crate) fn open_by_id(volume: &Handle, id: u128, access: u32) -> windows::core::Result<SyncHandle> {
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
    // attributes are passed. The flags leave out `FILE_FLAG_OVERLAPPED`, so the new handle is synchronous.
    let file = unsafe {
        OpenFileById(
            volume.raw(),
            &raw const descriptor,
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
        )
    }?;
    // SAFETY: `OpenFileById` just opened this handle, which nothing else owns or closes.
    Ok(SyncHandle(unsafe { Handle::from_raw(file) }))
}

/// Opens the entry `name` of `folder` to read its attributes, as itself (a link isn't followed).
///
/// # Errors
///
/// Any error from `NtCreateFile`, such as that the entry is gone, and `STATUS_NAME_TOO_LONG` for a name longer than
/// a `UNICODE_STRING` holds.
pub(crate) fn open_in(folder: &Handle, name: &OsStr) -> windows::core::Result<Handle> {
    let mut units: Vec<u16> = name.encode_wide().collect();
    let bytes = u16::try_from(units.len() * 2).map_err(|_| windows::core::Error::from(STATUS_NAME_TOO_LONG))?;
    let object = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(units.as_mut_ptr()),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: num::size_u32::<OBJECT_ATTRIBUTES>(),
        RootDirectory: folder.raw(),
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
    // SAFETY: `NtCreateFile` just opened this handle, which nothing else owns or closes.
    Ok(unsafe { Handle::from_raw(handle) })
}

/// What `open_by_reference` gives back when the open itself works.
pub(crate) enum ByReference {
    File(SyncHandle),
    /// Another program holds the file with an oplock, which Windows has started to break. The handle is closed
    /// rather than wait for the program to let go.
    OplockBreaking,
}

/// Opens the file or folder with the NTFS file reference `reference` on the volume that `root` is open on, with
/// `access`. No path is used, a link is opened as itself, every share mode is allowed, nothing is fetched for a file
/// whose data is kept somewhere else (a cloud folder's), and the open doesn't wait for a program that holds the
/// file with an oplock.
///
/// # Errors
///
/// Any error from `NtCreateFile`, such as that no file has the reference or that the caller may not open it.
pub(crate) fn open_by_reference(root: &Handle, reference: u64, access: u32) -> windows::core::Result<ByReference> {
    // The reference's 8 bytes are the name, as `FILE_OPEN_BY_FILE_ID` wants.
    let mut id = reference;
    let name = UNICODE_STRING {
        Length: 8,
        MaximumLength: 8,
        Buffer: PWSTR((&raw mut id).cast()),
    };
    let attributes = OBJECT_ATTRIBUTES {
        Length: num::size_u32::<OBJECT_ATTRIBUTES>(),
        RootDirectory: root.raw(),
        ObjectName: &raw const name,
        Attributes: OBJECT_ATTRIBUTE_FLAGS(0),
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status_block = IO_STATUS_BLOCK::default();
    // SAFETY: `id`, `name` and `attributes` live through the call, `root` is an open handle, and the two outputs are
    // ours. `FILE_SYNCHRONOUS_IO_NONALERT` with `SYNCHRONIZE` access makes the new handle synchronous.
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
    // SAFETY: `NtCreateFile` just opened this handle, which nothing else owns or closes.
    let handle = SyncHandle(unsafe { Handle::from_raw(handle) });
    if status == STATUS_OPLOCK_BREAK_IN_PROGRESS {
        return Ok(ByReference::OplockBreaking);
    }
    Ok(ByReference::File(handle))
}

/// What `GetDriveTypeW` returns for a fixed drive and for a network drive.
pub(super) const DRIVE_FIXED: u32 = 3;
pub(crate) const DRIVE_REMOTE: u32 = 4;

/// The type of the drive whose root folder is `root`, such as `C:\`.
pub(crate) fn drive_type(root: &str) -> u32 {
    let root = wide(root);
    // SAFETY: `root` ends in a NUL and outlives the call.
    unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }
}

/// Whether the drive whose root folder is `root`, such as `C:\`, leads to a device of its own, rather than
/// being a substitution to a folder anywhere (`subst`) that sends every path under it wherever its maker chose.
pub(crate) fn drive_is_real(root: &str) -> bool {
    let name = wide(root.trim_end_matches('\\'));
    let mut target = [0u16; 256];
    // SAFETY: `name` ends in a NUL and outlives the call; `target` is the buffer the call writes, as long as it
    // is told it is.
    let len = unsafe { QueryDosDeviceW(PCWSTR(name.as_ptr()), Some(&mut target)) };
    if len == 0 {
        return false;
    }
    let read = usize::try_from(len).unwrap_or(usize::MAX).min(target.len());
    // A volume is `\Device\HarddiskVolumeN` (or a network's `\Device\Mup\…`); a substitution is `\??\C:\…`.
    let volume: Vec<u16> = r"\Device\".encode_utf16().collect();
    target[..read].starts_with(&volume)
}

/// The letters of the fixed drives.
pub(crate) fn fixed_drives() -> impl Iterator<Item = char> {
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
#[expect(clippy::disallowed_methods, reason = "a volume's label is text to show")]
pub(crate) fn volume_information(root: &str) -> io::Result<(u32, String)> {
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

/// The length of a cluster of the volume whose root folder is `root`, in bytes.
///
/// # Errors
///
/// Any error from Windows for the volume `root`.
pub(crate) fn cluster_size(root: &str) -> io::Result<u32> {
    let root = wide(root);
    let (mut sectors, mut bytes) = (0, 0);
    // SAFETY: `root` ends in a NUL and outlives the call. `sectors` and `bytes` are locals.
    unsafe {
        GetDiskFreeSpaceW(
            PCWSTR(root.as_ptr()),
            Some(&raw mut sectors),
            Some(&raw mut bytes),
            None,
            None,
        )
    }
    .map_err(os_error)?;
    Ok(sectors.saturating_mul(bytes))
}

/// Every volume's name (\\?\Volume{…}\).
#[expect(
    clippy::disallowed_methods,
    reason = "a volume's name is a GUID path, which is ASCII"
)]
pub(crate) fn volume_names() -> Vec<String> {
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
#[expect(
    clippy::disallowed_methods,
    reason = "only a drive's path such as `C:` is looked for among them, and it is ASCII"
)]
pub(crate) fn volume_mount_paths(volume: &str) -> windows::core::Result<Vec<String>> {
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
pub(crate) fn file_attributes(path: &Path) -> io::Result<u32> {
    let path = wide(path);
    // SAFETY: `path` ends in a NUL and outlives the call.
    let attributes = unsafe { GetFileAttributesW(PCWSTR(path.as_ptr())) };
    if attributes == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }
    Ok(attributes)
}

/// `utc`, a Windows file time (100 ns ticks since 1601), in this PC's time zone; None when Windows can't convert it.
pub(crate) fn local_file_time(utc: i64) -> Option<i64> {
    let [l0, l1, l2, l3, h0, h1, h2, h3] = utc.to_le_bytes();
    let at = FILETIME {
        dwLowDateTime: u32::from_le_bytes([l0, l1, l2, l3]),
        dwHighDateTime: u32::from_le_bytes([h0, h1, h2, h3]),
    };
    let mut local = FILETIME::default();
    // SAFETY: the call reads one local structure and writes another.
    unsafe { FileTimeToLocalFileTime(&raw const at, &raw mut local) }.ok()?;
    Some((i64::from(local.dwHighDateTime) << 32) | i64::from(local.dwLowDateTime))
}

/// A file held as a program that caches it holds it, with a read, write and handle oplock on an overlapped handle.
/// The break that another open brings stays pending until this is dropped.
#[cfg(test)]
pub(crate) struct Oplock {
    file: Option<Handle>,
    event: Handle,
    request: Option<Box<OplockRequest>>,
}

/// What a pending oplock request reads, and what Windows writes when it completes.
#[cfg(test)]
struct OplockRequest {
    over: OVERLAPPED,
    input: REQUEST_OPLOCK_INPUT_BUFFER,
    output: REQUEST_OPLOCK_OUTPUT_BUFFER,
}

#[cfg(test)]
impl Oplock {
    /// Opens the file at `path` and takes the oplock on it. `None` when the oplock isn't granted, as when another
    /// program has the file or the drive can't.
    pub(crate) fn hold(path: &str) -> Option<Oplock> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Foundation::ERROR_IO_PENDING;
        use windows::Win32::Storage::FileSystem::FILE_FLAG_OVERLAPPED;
        use windows::Win32::System::IO::DeviceIoControl;
        use windows::Win32::System::Ioctl::{
            FSCTL_REQUEST_OPLOCK, OPLOCK_LEVEL_CACHE_HANDLE, OPLOCK_LEVEL_CACHE_READ, OPLOCK_LEVEL_CACHE_WRITE,
            REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
        };
        use windows::Win32::System::Threading::CreateEventW;
        let file = std::fs::OpenOptions::new()
            .read(true)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .open(path)
            .ok()?;
        let file = Handle::from(file);
        // SAFETY: the call takes no pointers.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.ok()?;
        // SAFETY: `CreateEventW` just returned this handle, which nothing else owns or closes.
        let event = unsafe { Handle::from_raw(event) };
        let mut request = Box::new(OplockRequest {
            over: OVERLAPPED {
                hEvent: event.raw(),
                ..Default::default()
            },
            input: REQUEST_OPLOCK_INPUT_BUFFER {
                StructureVersion: 1,
                StructureLength: u16::try_from(size_of::<REQUEST_OPLOCK_INPUT_BUFFER>()).unwrap(),
                RequestedOplockLevel: OPLOCK_LEVEL_CACHE_READ | OPLOCK_LEVEL_CACHE_WRITE | OPLOCK_LEVEL_CACHE_HANDLE,
                Flags: REQUEST_OPLOCK_INPUT_FLAG_REQUEST,
            },
            output: REQUEST_OPLOCK_OUTPUT_BUFFER {
                StructureVersion: 1,
                StructureLength: u16::try_from(size_of::<REQUEST_OPLOCK_OUTPUT_BUFFER>()).unwrap(),
                ..Default::default()
            },
        });
        // SAFETY: the file and the event are open. The request is boxed, and the box lives until Windows is done with
        // it. A call that completes at once is done when it returns, and a pending one once the drop sees it complete.
        let sent = unsafe {
            DeviceIoControl(
                file.raw(),
                FSCTL_REQUEST_OPLOCK,
                Some((&raw const request.input).cast()),
                num::size_u32::<REQUEST_OPLOCK_INPUT_BUFFER>(),
                Some((&raw mut request.output).cast()),
                num::size_u32::<REQUEST_OPLOCK_OUTPUT_BUFFER>(),
                None,
                Some(&raw mut request.over),
            )
        };
        // A granted oplock leaves the request pending. Any other answer has completed it, with no oplock held.
        sent.is_err_and(|e| e.code() == ERROR_IO_PENDING.to_hresult())
            .then(|| Oplock {
                file: Some(file),
                event,
                request: Some(request),
            })
    }
}

#[cfg(test)]
impl Drop for Oplock {
    fn drop(&mut self) {
        use windows::Win32::Foundation::WAIT_OBJECT_0;
        use windows::Win32::System::Threading::WaitForSingleObject;
        // Closing the handle completes the request.
        self.file = None;
        // SAFETY: the event is open, and nothing is passed by address.
        let completed = unsafe { WaitForSingleObject(self.event.raw(), 5000) } == WAIT_OBJECT_0;
        if !completed {
            // Windows may still write to the request, so it is never freed.
            std::mem::forget(self.request.take());
        }
    }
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
    fn reads_how_long_a_volumes_clusters_are() {
        let temp = std::env::temp_dir();
        let root = temp.ancestors().last().and_then(Path::to_str).unwrap();
        let length = cluster_size(root).unwrap();
        assert!(length.is_power_of_two() && length >= 512, "{length}");
        cluster_size(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\").unwrap_err();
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
