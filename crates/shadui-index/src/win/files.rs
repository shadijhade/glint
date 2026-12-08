//! Files, folders and drives.

use super::{AlignedBuf, Handle, os_error, wide};
use std::io;
use std::path::Path;
use windows::Win32::Foundation::{FILETIME, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    FILE_INFO_BY_HANDLE_CLASS, FileTimeToLocalFileTime, GetDriveTypeW, GetFileAttributesW,
    GetFileInformationByHandleEx, GetLogicalDrives, GetVolumeInformationW, INVALID_FILE_ATTRIBUTES,
};
use windows::core::PCWSTR;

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
}
