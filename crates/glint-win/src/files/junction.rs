//! A folder junction: a folder that Windows sends to another one, made by its own reparse point call (no
//! `cmd`, so nothing in a path is expanded and a failure is Windows' error, not a console's text).

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows::Win32::Foundation::{GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::core::PCWSTR;

/// `IO_REPARSE_TAG_MOUNT_POINT`: a junction or a volume mount point.
const MOUNT_POINT: u32 = 0xA000_0003;
/// `FSCTL_SET_REPARSE_POINT`, which is `CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 41, METHOD_BUFFERED, FILE_WRITE_DATA)`.
const SET_REPARSE_POINT: u32 = 0x0009_00A4;

/// The `REPARSE_DATA_BUFFER` of a mount point at `target`: the tag, the lengths of the two names, then the
/// name Windows resolves (in its NT form) and the one shown to people, each ended by a NUL.
///
/// # Errors
///
/// When a path is longer than a reparse buffer's lengths can say.
fn mount_point_data(target: &Path) -> io::Result<Vec<u8>> {
    let wide = |text: &OsStr| text.encode_wide().collect::<Vec<u16>>();
    let substitute: Vec<u16> = wide(OsStr::new(r"\??\"))
        .into_iter()
        .chain(target.as_os_str().encode_wide())
        .collect();
    let print: Vec<u16> = target.as_os_str().encode_wide().collect();
    let (substitute_bytes, print_bytes) = (substitute.len() * 2, print.len() * 2);
    // The four lengths and offsets, then both names, each with its NUL.
    let data_length = 8 + substitute_bytes + 2 + print_bytes + 2;
    let short = |units: usize| {
        u16::try_from(units).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the path is too long"))
    };
    let mut data = Vec::with_capacity(8 + data_length);
    data.extend_from_slice(&MOUNT_POINT.to_le_bytes());
    data.extend_from_slice(&short(data_length)?.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&0u16.to_le_bytes());
    data.extend_from_slice(&short(substitute_bytes)?.to_le_bytes());
    data.extend_from_slice(&short(substitute_bytes + 2)?.to_le_bytes());
    data.extend_from_slice(&short(print_bytes)?.to_le_bytes());
    for unit in substitute.into_iter().chain([0]).chain(print).chain([0]) {
        data.extend_from_slice(&unit.to_le_bytes());
    }
    Ok(data)
}

/// Makes `link`, which must not exist, a junction pointing at the folder `target`: no administrator rights are
/// needed, and removing the junction with `remove_dir` leaves `target` as it is.
///
/// # Errors
///
/// When `link` can't be made, or the volume doesn't keep reparse points (FAT and exFAT don't) or Windows
/// refuses one there. The folder made is removed again.
pub fn make_junction(link: &Path, target: &Path) -> io::Result<()> {
    let data = mount_point_data(target)?;
    std::fs::create_dir(link)?;
    let set = set_mount_point(link, &data);
    if set.is_err() {
        let _ = std::fs::remove_dir(link);
    }
    set
}

/// Sets the mount point `data` on the folder `link`.
///
/// # Errors
///
/// When `link` can't be opened or Windows refuses the reparse point.
fn set_mount_point(link: &Path, data: &[u8]) -> io::Result<()> {
    let wide = crate::text::wide_path(link);
    // SAFETY: `wide` ends in a NUL and outlives the call; no security attributes and no template are passed.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    };
    let Ok(handle) = opened else {
        return Err(io::Error::last_os_error());
    };
    // SAFETY: CreateFileW just returned this handle, and nothing else owns or closes it.
    let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
    let len =
        u32::try_from(data.len()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "the path is too long"))?;
    // SAFETY: `handle` is an open folder, `data` is `len` readable bytes that outlive the call, no output buffer
    // is asked for, and the call is synchronous (no OVERLAPPED).
    let set = unsafe {
        DeviceIoControl(
            HANDLE(handle.as_raw_handle()),
            SET_REPARSE_POINT,
            Some(data.as_ptr().cast()),
            len,
            None,
            0,
            None,
            None,
        )
    };
    set.map_err(|_| io::Error::last_os_error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mount_point_buffer_names_the_target_twice_in_windows_order() {
        let data = mount_point_data(Path::new(r"C:\some folder")).unwrap();
        let u16_at = |at: usize| u16::from_le_bytes([data[at], data[at + 1]]);
        let u32_at = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        assert_eq!(u32_at(0), MOUNT_POINT);
        assert_eq!(u16_at(8), 0, "the substitute name starts the buffer");
        let substitute = u16_at(10) as usize;
        assert_eq!(u16_at(12) as usize, substitute + 2, "then the print name");
        let print = u16_at(14) as usize;
        assert_eq!(u16_at(4) as usize, 8 + substitute + 2 + print + 2);
        let name = |at: usize, units: usize| (0..units).map(|i| u16_at(at + i * 2)).collect::<Vec<u16>>();
        assert_eq!(
            name(16, substitute / 2),
            r"\??\C:\some folder".encode_utf16().collect::<Vec<u16>>()
        );
        assert_eq!(
            name(16 + substitute + 2, print / 2),
            r"C:\some folder".encode_utf16().collect::<Vec<u16>>()
        );
    }

    #[test]
    fn a_made_junction_leads_to_its_target_and_gives_it_back() {
        let top = std::env::temp_dir().join(format!("glint-win-junction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let target = top.join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::write(target.join("one.txt"), b"1").unwrap();
        let link = top.join("link");
        make_junction(&link, &target).expect("NTFS keeps a junction");
        assert_eq!(std::fs::read_to_string(link.join("one.txt")).unwrap(), "1");
        // Removing the junction removes the link only.
        std::fs::remove_dir(&link).unwrap();
        assert!(std::fs::symlink_metadata(&link).is_err());
        assert_eq!(std::fs::read_to_string(target.join("one.txt")).unwrap(), "1");
        let _ = std::fs::remove_dir_all(&top);
    }
}
