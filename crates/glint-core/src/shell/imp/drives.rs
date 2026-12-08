//! Drives ejected, and disc and disk images mounted, as their right-click menus do.

use super::super::Error;
use super::{context_verb, in_sta};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::Win32::Foundation::HANDLE;
use windows::core::{HSTRING, PCWSTR};

/// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
/// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
/// open) in a message of its own; this waits for the drive, or its disc, to go.
///
/// # Errors
///
/// When the drive can't be ejected: Windows says why (a file on it is open, say).
pub fn eject_drive(owner: isize, path: &Path) -> Result<(), Error> {
    use windows::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW};

    let path = path.to_string_lossy();
    let letter = path
        .as_bytes()
        .first()
        .copied()
        .filter(|l| l.is_ascii_alphabetic() && path.as_bytes().get(1) == Some(&b':'));
    let letter = letter.ok_or(Error::NotADrive)?.to_ascii_uppercase();
    let root = format!("{}:\\", letter as char);
    let item = PathBuf::from(root.clone());
    // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
    // caller's window or zero.
    in_sta(move || unsafe { context_verb(owner, &[item], c"eject", true) })??;
    let bit = 1u32 << (letter - b'A');
    let wide = HSTRING::from(root.as_str());
    for _ in 0..50 {
        // SAFETY: the call takes nothing and returns a bit mask.
        let there = unsafe { GetLogicalDrives() } & bit != 0
            // SAFETY: `wide` is a NUL-terminated `HSTRING` that outlives the call, and nothing is asked back.
            && unsafe { GetVolumeInformationW(&wide, None, None, None, None, None) }.is_ok();
        if !there {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::NotEjected)
}

/// Whether Windows' own Mount is what opening `path` (a disc or disk image) does, rather than
/// another app the user chose for it (7-Zip, a disc burner…).
pub fn mounts_by_default(path: &Path) -> bool {
    use windows::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW};
    use windows::core::PWSTR;

    let Some(ext) = path.extension() else {
        return false;
    };
    let ext = HSTRING::from(format!(".{}", ext.to_string_lossy()));
    let mut buf = [0u16; 128];
    let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    // SAFETY: `ext` is a NUL-terminated `HSTRING` that outlives the call; `buf` is 128 units long and `len` says
    // so.
    if unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            &ext,
            PCWSTR::null(),
            Some(PWSTR(buf.as_mut_ptr())),
            &raw mut len,
        )
    }
    .is_err()
    {
        return false;
    }
    let progid = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1).min(buf.len())]);
    ["Windows.IsoFile", "Windows.VhdFile"]
        .iter()
        .any(|own| progid.eq_ignore_ascii_case(own))
}

/// Mounts a disc or disk image and returns its drive (`"F:\"`), if one shows up. A disc image is
/// attached read-only the way File Explorer's Mount does it (no administrator needed), without the
/// File Explorer window Mount opens; a VHD goes through Windows' own Mount, which asks for one.
///
/// # Errors
///
/// When the image can't be attached or Windows can't mount it.
pub fn mount_disk_image(owner: isize, path: &Path) -> Result<Option<String>, Error> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;

    // SAFETY: the call takes nothing and returns a bit mask.
    let before = unsafe { GetLogicalDrives() };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "iso" || ext == "img" {
        attach_disc_image(path)?;
    } else {
        let item = path.to_path_buf();
        // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is
        // the caller's window or zero.
        in_sta(move || unsafe { context_verb(owner, &[item], c"mount", true) })??;
    }
    for _ in 0..40 {
        // SAFETY: the call takes nothing and returns a bit mask.
        let added = unsafe { GetLogicalDrives() } & !before;
        if added != 0 && added.trailing_zeros() < 26 {
            return Ok(Some(format!(
                "{}:\\",
                char::from(b'A' + added.trailing_zeros().to_le_bytes()[0])
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}

/// Attaches an ISO (or a CD .img) read-only, for good: it stays mounted until it's ejected.
///
/// # Errors
///
/// When the disk can't be opened or attached.
fn attach_disc_image(path: &Path) -> Result<(), Error> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::Vhd::{
        ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY,
        ATTACH_VIRTUAL_DISK_PARAMETERS, ATTACH_VIRTUAL_DISK_VERSION_1, AttachVirtualDisk, OPEN_VIRTUAL_DISK_FLAG_NONE,
        OpenVirtualDisk, VIRTUAL_DISK_ACCESS_READ, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };

    let storage = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };
    let mut disk = HANDLE::default();
    // SAFETY: `storage` is a local, the path a NUL-terminated `HSTRING` that lives until the call returns, and
    // `disk` a local the call writes.
    unsafe {
        OpenVirtualDisk(
            &raw const storage,
            &HSTRING::from(path.as_os_str()),
            VIRTUAL_DISK_ACCESS_READ,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            None,
            &raw mut disk,
        )
    }
    .ok()?;
    let parameters = ATTACH_VIRTUAL_DISK_PARAMETERS {
        Version: ATTACH_VIRTUAL_DISK_VERSION_1,
        ..Default::default()
    };
    let flags = ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME;
    // SAFETY: `disk` was just opened by `OpenVirtualDisk`; `parameters` is a local with its version set, and no
    // security descriptor or `OVERLAPPED` is passed.
    let attached = unsafe { AttachVirtualDisk(disk, None, flags, 0, Some(&raw const parameters), None) }.ok();
    // SAFETY: `disk` was opened above and is closed once, here (the disk stays attached: it was asked to outlive
    // the handle).
    let _ = unsafe { CloseHandle(disk) };
    Ok(attached?)
}
