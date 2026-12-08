//! Drives ejected, and disc and disk images mounted, as their right-click menus do.

use super::super::Error;
use super::{context_verb, in_sta};
use glint_win::volumes::{self, DriveLetters};
use std::path::{Path, PathBuf};
use std::time::Duration;
use windows::core::{HSTRING, PCWSTR};

/// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
/// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
/// open) in a message of its own; this waits for the drive, or its disc, to go.
///
/// # Errors
///
/// When the drive can't be ejected: Windows says why (a file on it is open, say).
pub fn eject_drive(owner: isize, path: &Path) -> Result<(), Error> {
    let path = path.to_string_lossy();
    let letter = path
        .as_bytes()
        .first()
        .copied()
        .filter(|l| l.is_ascii_alphabetic() && path.as_bytes().get(1) == Some(&b':'));
    let letter = letter.ok_or(Error::NotADrive)?.to_ascii_uppercase();
    let root = format!("{}:\\", letter as char);
    let item = PathBuf::from(root.clone());
    in_sta(move || context_verb(owner, &[item], c"eject", true))??;
    for _ in 0..50 {
        let there = DriveLetters::now().contains(char::from(letter)) && volumes::has_volume(Path::new(&root));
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
    let before = DriveLetters::now();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "iso" || ext == "img" {
        volumes::attach_disc_image(path)?;
    } else {
        let item = path.to_path_buf();
        in_sta(move || context_verb(owner, &[item], c"mount", true))??;
    }
    for _ in 0..40 {
        if let Some(letter) = DriveLetters::now().added_since(before).iter().next() {
            return Ok(Some(format!("{letter}:\\")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}
