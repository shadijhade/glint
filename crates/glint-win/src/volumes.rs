//! Drives and their volumes: the letters in use, what kind of drive each is, a volume's names, serial, space and
//! whether it keeps named streams or has to seek, and disc images attached as drives.
//!
//! A call that reads a volume fails with an `io::Error`, as the file calls do.

use crate::error::{CallError, Named};
use crate::text::{until_zero, wide, wide_path};
use glint_num::size_u32;
use std::ffi::{OsStr, OsString};
use std::io;
use std::marker::PhantomData;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDiskFreeSpaceExW, GetDriveTypeW,
    GetLogicalDrives, GetVolumeInformationByHandleW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
    OPEN_EXISTING,
};
use windows::Win32::Storage::Vhd::{
    ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY, ATTACH_VIRTUAL_DISK_PARAMETERS,
    ATTACH_VIRTUAL_DISK_VERSION_1, AttachVirtualDisk, OPEN_VIRTUAL_DISK_FLAG_NONE, OpenVirtualDisk,
    VIRTUAL_DISK_ACCESS_READ, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
    VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
};
use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode, THREAD_ERROR_MODE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY,
    StorageDeviceSeekPenaltyProperty,
};
use windows::Win32::System::Power::GetDevicePowerState;
use windows::core::{BOOL, PCWSTR};

/// The drive letters in use at one moment, as `GetLogicalDrives` gives them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DriveLetters(u32);

impl DriveLetters {
    /// The letters in use now: none when Windows can't tell.
    #[must_use]
    pub fn now() -> Self {
        // SAFETY: the call takes nothing and returns a bit mask.
        Self(unsafe { GetLogicalDrives() })
    }

    /// Whether `letter`, from A to Z in either case, is in use.
    #[must_use]
    pub fn contains(self, letter: char) -> bool {
        let letter = letter.to_ascii_uppercase();
        letter.is_ascii_uppercase() && self.0 & (1 << (u32::from(letter) - u32::from('A'))) != 0
    }

    /// The letters in use here that aren't in `before`.
    #[must_use]
    pub fn added_since(self, before: Self) -> Self {
        Self(self.0 & !before.0)
    }

    /// The letters in use, from A to Z, as capitals.
    pub fn iter(self) -> impl Iterator<Item = char> {
        (0..26u8)
            .filter(move |i| self.0 & (1 << i) != 0)
            .map(|i| char::from(b'A' + i))
    }
}

/// What kind of drive a root is, as `GetDriveTypeW` tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveType {
    /// Windows can't tell.
    Unknown,
    /// The path isn't the root of a mounted volume.
    NoRoot,
    /// A USB stick, a memory card or a floppy disk.
    Removable,
    /// A disk in the PC. A USB hard drive is one too.
    Fixed,
    /// A share on another computer, mapped to a letter.
    Remote,
    /// A CD, DVD or Blu-ray drive, or a mounted disc image.
    CdRom,
    /// A RAM disk.
    RamDisk,
}

impl DriveType {
    /// The type that a `DRIVE_*` value names.
    fn from_raw(value: u32) -> Self {
        match value {
            1 => Self::NoRoot,
            2 => Self::Removable,
            3 => Self::Fixed,
            4 => Self::Remote,
            5 => Self::CdRom,
            6 => Self::RamDisk,
            _ => Self::Unknown,
        }
    }
}

/// What kind of drive `root` is the root of. A root ends in a backslash, as `C:\` does.
#[must_use]
pub fn drive_type(root: &Path) -> DriveType {
    let root = wide_path(root);
    // SAFETY: `root` ends in a zero and outlives the call.
    DriveType::from_raw(unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) })
}

/// A volume's label and the name of its file system, such as `Data` and `NTFS`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VolumeNames {
    /// The label: empty when the volume has none.
    pub label: OsString,
    /// The file system's name.
    pub file_system: OsString,
}

/// The names of the volume at `root`, such as `C:\`.
///
/// # Errors
///
/// When no volume can be read there, as when a card reader is empty.
pub fn volume_names(root: &Path) -> io::Result<VolumeNames> {
    // MAX_PATH + 1, the most either name takes.
    let mut label = [0u16; 261];
    let mut file_system = [0u16; 261];
    let root = wide_path(root);
    // SAFETY: `root` ends in a zero and outlives the call; the two buffers go as slices, with their lengths.
    unsafe {
        GetVolumeInformationW(
            PCWSTR(root.as_ptr()),
            Some(&mut label),
            None,
            None,
            None,
            Some(&mut file_system),
        )
    }?;
    Ok(VolumeNames {
        label: OsString::from_wide(until_zero(&label)),
        file_system: OsString::from_wide(until_zero(&file_system)),
    })
}

/// The serial number of the volume at `root`, such as `D:\`.
///
/// # Errors
///
/// When no volume can be read there, as when a card reader is empty.
pub fn volume_serial(root: &Path) -> io::Result<u32> {
    let root = wide_path(root);
    let mut serial = 0;
    // SAFETY: `root` ends in a zero and outlives the call, and `serial` is a local the call writes.
    unsafe { GetVolumeInformationW(PCWSTR(root.as_ptr()), None, Some(&raw mut serial), None, None, None) }?;
    Ok(serial)
}

/// The GUID of the volume at `root`, such as `C:\`, in braces, as the registry names volumes.
///
/// # Errors
///
/// When no volume is mounted there, as when the letter stands for a share or a folder.
#[expect(clippy::disallowed_methods, reason = "a GUID is written in ASCII")]
pub fn volume_guid(root: &Path) -> io::Result<String> {
    // The length of `\\?\Volume{…}\` and its zero.
    let mut name = [0u16; 50];
    let root = wide_path(root);
    // SAFETY: `root` ends in a zero and outlives the call, and the buffer goes as a slice, with its length.
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()), &mut name) }?;
    let name = String::from_utf16_lossy(until_zero(&name));
    Ok(name
        .trim_start_matches(r"\\?\Volume")
        .trim_end_matches('\\')
        .to_string())
}

/// Whether the volume that the open file or folder `file` is on keeps named streams, as NTFS does.
///
/// # Errors
///
/// When Windows can't ask the volume.
pub fn keeps_named_streams(file: &impl AsHandle) -> io::Result<bool> {
    // winnt.h's flag for a file system with named streams.
    const FILE_NAMED_STREAMS: u32 = 0x0004_0000;
    let mut flags = 0;
    // SAFETY: the handle is open while `file` is borrowed, which lasts through the call, and `flags` is a local the
    // call writes.
    unsafe {
        GetVolumeInformationByHandleW(
            HANDLE(file.as_handle().as_raw_handle()),
            None,
            None,
            None,
            Some(&raw mut flags),
            None,
        )
    }?;
    Ok(flags & FILE_NAMED_STREAMS != 0)
}

/// The drive at `root`, such as `C:\`, opened to ask it about itself: nothing on it can be read by the handle.
///
/// # Errors
///
/// When `root` is no drive letter's, or Windows doesn't open the drive.
pub(crate) fn open_drive(root: &Path) -> io::Result<OwnedHandle> {
    // Without the backslash at its end it names the volume, and with it the folder at its root.
    let root = root.as_os_str().encode_wide().filter(|unit| *unit != u16::from(b'\\'));
    let name: OsString = OsString::from_wide(&r"\\.\".encode_utf16().chain(root).collect::<Vec<u16>>());
    open_device(&name)
}

/// The device called `name`, such as `\\.\C:`, opened to ask it about itself.
///
/// # Errors
///
/// When Windows doesn't open it.
pub(crate) fn open_device(name: &OsStr) -> io::Result<OwnedHandle> {
    let name = wide(name);
    // SAFETY: `name` ends in a zero and outlives the call. No access is asked for, which needs no administrator.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    }?;
    // SAFETY: CreateFileW just returned this handle, and nothing else owns or closes it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// Whether the disk of the drive at `root`, such as `C:\`, is awake: false for a hard disk that stands still because it
/// wasn't used for a while. Asking doesn't start it.
///
/// # Errors
///
/// When `root` is no drive letter's, or the drive can't tell.
pub fn is_awake(root: &Path) -> io::Result<bool> {
    let drive = open_drive(root)?;
    let mut on = BOOL::default();
    // SAFETY: the handle is open through the call, and `on` is a local the call writes.
    unsafe { GetDevicePowerState(HANDLE(drive.as_raw_handle()), &raw mut on) }.ok()?;
    Ok(on.as_bool())
}

/// Whether the drive at `root`, such as `C:\`, has to seek, as a hard disk does and an SSD doesn't.
///
/// # Errors
///
/// When `root` is no drive letter's, or the drive can't tell, as a USB stick or a volume across several disks can't.
pub fn seeks(root: &Path) -> io::Result<bool> {
    let handle = open_drive(root)?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut written = 0;
    // SAFETY: the handle is open, `query` and `answer` are live locals of the sizes passed, and the call is synchronous
    // (no OVERLAPPED).
    unsafe {
        DeviceIoControl(
            HANDLE(handle.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_u32::<STORAGE_PROPERTY_QUERY>(),
            Some((&raw mut answer).cast()),
            size_u32::<DEVICE_SEEK_PENALTY_DESCRIPTOR>(),
            Some(&raw mut written),
            None,
        )
    }?;
    if written < size_u32::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(answer.IncursSeekPenalty != 0)
}

/// Whether a volume can be read at `root`, as when a disc is in the drive or a card in the reader.
#[must_use]
pub fn has_volume(root: &Path) -> bool {
    let root = wide_path(root);
    // SAFETY: `root` ends in a zero and outlives the call, and nothing is asked back.
    unsafe { GetVolumeInformationW(PCWSTR(root.as_ptr()), None, None, None, None, None) }.is_ok()
}

/// The size of a volume and its free space, both as far as the calling thread's user may use them under a quota.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Space {
    /// The bytes the user can still write.
    pub available: u64,
    /// The volume's size in bytes.
    pub total: u64,
}

/// The space on the volume that the folder `path` is on.
///
/// # Errors
///
/// When there is no folder at `path`, or Windows can't read its volume.
pub fn space(path: &Path) -> io::Result<Space> {
    let path = wide_path(path);
    let (mut available, mut total) = (0u64, 0u64);
    // SAFETY: `path` ends in a zero and outlives the call; `available` and `total` are locals the call writes.
    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(path.as_ptr()),
            Some(&raw mut available),
            Some(&raw mut total),
            None,
        )
    }?;
    Ok(Space { available, total })
}

/// Windows' critical-error dialogs, such as "There is no disk in the drive", kept from the calling thread until this is
/// dropped. A call that would show one fails instead.
#[derive(Debug)]
pub struct NoDiskDialogs {
    /// The thread's mode before, to put back. `None` when it wasn't changed.
    before: Option<THREAD_ERROR_MODE>,
    /// The mode is the calling thread's, so this stays on it.
    thread: PhantomData<*const ()>,
}

impl NoDiskDialogs {
    /// Keeps the dialogs from the calling thread.
    #[must_use]
    pub fn on_this_thread() -> Self {
        let mut before = THREAD_ERROR_MODE::default();
        // SAFETY: the mode goes by value, and `before` is a local the call writes.
        let changed = unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, Some(&raw mut before)) }.is_ok();
        Self {
            before: changed.then_some(before),
            thread: PhantomData,
        }
    }
}

impl Drop for NoDiskDialogs {
    fn drop(&mut self) {
        if let Some(before) = self.before {
            // SAFETY: the mode goes by value, and the one it replaces isn't asked back.
            let _ = unsafe { SetThreadErrorMode(before, None) };
        }
    }
}

/// Attaches the disc image at `path`, an ISO or a CD's `.img`, read-only as File Explorer's Mount does, without an
/// administrator. It stays a drive until it is ejected.
///
/// # Errors
///
/// When the image can't be opened or attached.
pub fn attach_disc_image(path: &Path) -> Result<(), CallError> {
    let storage = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };
    let path = wide_path(path);
    let mut disk = HANDLE::default();
    // SAFETY: `storage` is a local, `path` ends in a zero and lives until the call returns, and `disk` is a local the
    // call writes. The handle it gives is owned below.
    unsafe {
        OpenVirtualDisk(
            &raw const storage,
            PCWSTR(path.as_ptr()),
            VIRTUAL_DISK_ACCESS_READ,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            None,
            &raw mut disk,
        )
    }
    .ok()
    .named("OpenVirtualDisk")?;
    // SAFETY: `OpenVirtualDisk` succeeded, so `disk` is an open handle that nothing else owns. Dropping it doesn't
    // detach the disk, which is attached to outlive the handle.
    let disk = unsafe { OwnedHandle::from_raw_handle(disk.0) };
    let parameters = ATTACH_VIRTUAL_DISK_PARAMETERS {
        Version: ATTACH_VIRTUAL_DISK_VERSION_1,
        ..Default::default()
    };
    let flags = ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME;
    // SAFETY: `disk` is open until it is dropped below; `parameters` is a local with its version set, and no security
    // descriptor or `OVERLAPPED` is passed.
    unsafe {
        AttachVirtualDisk(
            HANDLE(disk.as_raw_handle()),
            None,
            flags,
            0,
            Some(&raw const parameters),
            None,
        )
    }
    .ok()
    .named("AttachVirtualDisk")
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;

    #[test]
    fn letters_are_read_from_their_bits() {
        let letters = DriveLetters(0b101);
        assert_eq!(letters.iter().collect::<String>(), "AC");
        assert!(letters.contains('a') && letters.contains('C') && !letters.contains('B'));
        assert!(!letters.contains('1') && !letters.contains('é'));
        assert_eq!(DriveLetters(0b111).added_since(letters).iter().collect::<String>(), "B");
        // Bits past Z name no letter.
        assert_eq!(DriveLetters(1 << 26).iter().next(), None);
    }

    #[test]
    fn drive_types_are_read_from_their_values() {
        let types = (0..8).map(DriveType::from_raw).collect::<Vec<_>>();
        assert_eq!(
            types,
            [
                DriveType::Unknown,
                DriveType::NoRoot,
                DriveType::Removable,
                DriveType::Fixed,
                DriveType::Remote,
                DriveType::CdRom,
                DriveType::RamDisk,
                DriveType::Unknown,
            ]
        );
    }

    #[test]
    fn the_system_drive_is_a_fixed_volume_with_space() {
        let windows = std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let root = windows.ancestors().last().expect("a root").to_path_buf();
        assert!(DriveLetters::now().contains(root.to_string_lossy().chars().next().expect("a letter")));
        assert_eq!(drive_type(&root), DriveType::Fixed);
        let _dialogs = NoDiskDialogs::on_this_thread();
        assert!(has_volume(&root));
        assert!(is_awake(&root).expect("the state of its disk"), "Windows runs from it");
        assert!(!volume_names(&root).expect("the names").file_system.is_empty());
        let space = space(&windows).expect("the space");
        assert!(space.total > 0 && space.available <= space.total);
        let guid = volume_guid(&root).expect("the volume's GUID");
        assert!(
            guid.len() == 38 && guid.starts_with('{') && guid.ends_with('}'),
            "{guid}"
        );
        assert!(volume_guid(&windows).is_err(), "no volume is mounted there");
    }

    #[test]
    fn a_disc_image_past_max_path_is_looked_for_where_it_is() {
        let folder = std::env::temp_dir().join(format!("glint-win-volumes-long-{}", std::process::id()));
        let deep = folder.join("a".repeat(120)).join("b".repeat(120));
        std::fs::create_dir_all(&deep).expect("the folders are made");
        // No image is there, so nothing is attached.
        let missing = attach_disc_image(&deep.join("missing.iso"));
        std::fs::remove_dir_all(&folder).expect("the folders are removed");
        let error = missing.expect_err("there is no image");
        assert_eq!(
            (error.call(), error.code()),
            ("OpenVirtualDisk", ERROR_FILE_NOT_FOUND.to_hresult())
        );
    }

    #[test]
    fn a_files_volume_has_its_serial_and_keeps_named_streams() {
        let dir = std::env::temp_dir().join(format!("glint-win-volume-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let path = dir.join("file.txt");
        std::fs::write(&path, b"x").expect("a file");
        let file = std::fs::File::open(&path).expect("the file opens");
        let root = dir.ancestors().last().expect("the temp folder's root");
        let serial = volume_serial(root).expect("its volume's serial");
        let streams = keeps_named_streams(&file);
        let identity = crate::files::identity(&file).expect("the file's identity");
        drop(file);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(serial, identity.volume_serial, "the serial its files report");
        assert!(streams.expect("the volume is asked"), "the temp folder is on NTFS");
        assert!(volume_serial(Path::new("glint-no-such-root")).is_err());
    }
}
