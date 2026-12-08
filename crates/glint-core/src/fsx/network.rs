//! Whether a path is on another computer, the server a path names on its own, and the folders a server shares.

use super::Entry;
use glint_model::paths::nul_terminated;
use std::io;

/// On a network share or a mapped network drive: that computer decides who may open what.
#[must_use]
pub fn on_other_computer(path: &str) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;
    const DRIVE_REMOTE: u32 = 4;
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    path.get(..3)
        // SAFETY: the wide string is NUL-terminated, and the temporary that holds it lives until the call has returned.
        .is_some_and(|root| unsafe { GetDriveTypeW(PCWSTR(nul_terminated(root).as_ptr())) } == DRIVE_REMOTE)
}

/// The server `path` names on its own (`\\nas`, as File Explorer opens it to show its shares); None
/// for a share or anything below one, and for `\\?\` and `\\.\` paths.
pub(super) fn server_of(path: &str) -> Option<&str> {
    let server = path.strip_prefix(r"\\")?.trim_end_matches(['\\', '/']);
    (!server.is_empty() && !server.contains(['\\', '/']) && server != "?" && server != ".").then_some(server)
}

/// The folders `server` shares, as File Explorer lists them; its administrative ones (C$, ADMIN$) are
/// marked hidden, and show with hidden files.
///
/// # Errors
///
/// When Windows can't list the server's shares.
pub(super) fn shares(server: &str) -> io::Result<Vec<Entry>> {
    use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NERR_Success, NetApiBufferFree};
    use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
    use windows::core::PCWSTR;
    const ERROR_MORE_DATA: u32 = 234;
    let name = nul_terminated(format!(r"\\{server}"));
    let mut buffer: *mut SHARE_INFO_1 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: the out-parameters live through the call; what it fills in is freed below.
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
    let entries = if status == NERR_Success || status == ERROR_MORE_DATA {
        let infos = if buffer.is_null() {
            &[][..]
        } else {
            // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records, their names in it too, until it is
            // freed below.
            unsafe { std::slice::from_raw_parts(buffer, read as usize) }
        };
        Ok(infos
            .iter()
            .filter(|s| s.shi1_type.0 & STYPE_MASK.0 == STYPE_DISKTREE.0)
            .map(|s| {
                // SAFETY: the name is a NUL-terminated string inside the buffer `NetShareEnum` filled, which is freed
                // only after this.
                let units = unsafe { s.shi1_netname.as_wide() };
                let admin = s.shi1_type.0 & STYPE_SPECIAL.0 != 0 || units.last() == Some(&u16::from(b'$'));
                Entry {
                    name: std::os::windows::ffi::OsStringExt::from_wide(units),
                    path: None,
                    dir: true,
                    size: 0,
                    modified: 0,
                    attrs: if admin { 0x2 } else { 0 },
                }
            })
            .collect())
    } else {
        Err(io::Error::from_raw_os_error(status.cast_signed()))
    };
    if !buffer.is_null() {
        // SAFETY: `buffer` is the allocation `NetShareEnum` returned, not null; it is freed once, after the last use of
        // what it holds (`entries` owns its strings).
        unsafe { NetApiBufferFree(Some(buffer.cast_const().cast())) };
    }
    entries
}
