//! Network shares: the folders a server shares, and the share a drive letter is mapped to.

use crate::text::{until_zero, wide};
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NERR_Success, NetApiBufferFree};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
use windows::core::{PCWSTR, PWSTR};

/// A folder that a server shares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    /// The name that `\\server\name` opens it by.
    pub name: OsString,
    /// Whether File Explorer leaves it out: an administrative share such as `C$` or `ADMIN$`, or another whose name ends
    /// in `$`.
    pub hidden: bool,
}

/// The folders `server` shares, without its printers and other devices.
///
/// # Errors
///
/// When Windows can't list the server's shares. The error's code is the one `NetShareEnum` gave, a Win32 error or a
/// network one (`NERR_*`).
pub fn shares(server: &str) -> io::Result<Vec<Share>> {
    const ERROR_MORE_DATA: u32 = 234;
    let name = wide(format!(r"\\{server}"));
    let mut buffer: *mut SHARE_INFO_1 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: `name` ends in a zero and outlives the call, and the out-parameters are locals. The buffer it fills in is
    // owned below.
    let status = unsafe {
        NetShareEnum(
            PCWSTR(name.as_ptr()),
            1,
            (&raw mut buffer).cast(),
            MAX_PREFERRED_LENGTH,
            &raw mut read,
            &raw mut total,
            None,
        )
    };
    let buffer = NetBuffer(buffer);
    if status != NERR_Success && status != ERROR_MORE_DATA {
        return Err(io::Error::from_raw_os_error(status.cast_signed()));
    }
    let infos = if buffer.0.is_null() {
        &[][..]
    } else {
        // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records, and their names, until `buffer` is dropped
        // after the last use of them below.
        unsafe { std::slice::from_raw_parts(buffer.0, read as usize) }
    };
    Ok(infos
        .iter()
        .filter_map(|info| {
            // SAFETY: the name is a string ending in a zero inside the buffer, which outlives this.
            let name = unsafe { info.shi1_netname.as_wide() };
            folder_share(info.shi1_type.0, name).map(|hidden| Share {
                name: OsString::from_wide(name),
                hidden,
            })
        })
        .collect())
}

/// Whether a share of type `kind` named `name` is hidden from File Explorer. `None` for a share that isn't a folder,
/// such as a printer.
fn folder_share(kind: u32, name: &[u16]) -> Option<bool> {
    (kind & STYPE_MASK.0 == STYPE_DISKTREE.0)
        .then(|| kind & STYPE_SPECIAL.0 != 0 || name.last() == Some(&u16::from(b'$')))
}

/// A buffer that a network call allocated, freed when dropped.
struct NetBuffer<T>(*mut T);

impl<T> Drop for NetBuffer<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: the buffer is one a network call allocated, and it is freed once, here.
            unsafe { NetApiBufferFree(Some(self.0.cast_const().cast())) };
        }
    }
}

/// The share that the drive `letter` is mapped to, such as `\\server\projects`. `None` for a drive that isn't mapped,
/// or a share whose name doesn't fit in 512 units.
#[must_use]
pub fn mapped_share(letter: char) -> Option<OsString> {
    let local = wide(format!("{letter}:"));
    let mut remote = [0u16; 512];
    let mut len = u32::try_from(remote.len()).unwrap_or(u32::MAX);
    // SAFETY: `local` ends in a zero and outlives the call; `remote` is `len` units long.
    let status = unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(PWSTR(remote.as_mut_ptr())), &raw mut len) };
    status.is_ok().then(|| OsString::from_wide(until_zero(&remote)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn only_folders_are_shares_and_administrative_ones_are_hidden() {
        const STYPE_PRINTQ: u32 = 1;
        assert_eq!(folder_share(STYPE_DISKTREE.0, &units("Projects")), Some(false));
        assert_eq!(
            folder_share(STYPE_DISKTREE.0 | STYPE_SPECIAL.0, &units("ADMIN$")),
            Some(true)
        );
        assert_eq!(
            folder_share(STYPE_DISKTREE.0, &units("Backups$")),
            Some(true),
            "named to be hidden"
        );
        assert_eq!(folder_share(STYPE_PRINTQ, &units("Printer")), None);
        assert_eq!(folder_share(STYPE_PRINTQ | STYPE_SPECIAL.0, &units("PRINT$")), None);
    }

    #[test]
    fn a_drive_that_isnt_mapped_has_no_share() {
        let windows = std::env::var_os("SystemDrive").expect("SystemDrive is set");
        let letter = windows.to_string_lossy().chars().next().expect("a letter");
        assert_eq!(mapped_share(letter), None);
    }
}
