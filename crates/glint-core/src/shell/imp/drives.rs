//! Drives ejected, and disc and disk images mounted, as their right-click menus do.

use super::super::Error;
use super::{context_verb, in_sta};
use glint_win::shell::associations;
use glint_win::volumes::{self, DriveLetters};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
/// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
/// open) in a message of its own; this waits for the drive, or its disc, to go.
///
/// # Errors
///
/// When the drive can't be ejected: Windows says why (a file on it is open, say). [`Error::RunsFromHere`] for the one
/// this Glint runs from, which Windows isn't asked for.
pub(crate) fn eject_drive(owner: isize, path: &Path) -> Result<(), Error> {
    let letter = letter_of(path).ok_or(Error::NotADrive)?;
    if std::env::current_exe().is_ok_and(|exe| letter_of(&exe) == Some(letter)) {
        return Err(Error::RunsFromHere);
    }
    let root = format!("{}:\\", letter as char);
    let item = PathBuf::from(root.clone());
    let _unwatched = crate::watch::let_go_on(&root);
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

/// The letter of the drive `path` is on, as a capital. None for a path that doesn't start with one.
fn letter_of(path: &Path) -> Option<u8> {
    let path = path.as_os_str().as_encoded_bytes();
    path.first()
        .filter(|letter| letter.is_ascii_alphabetic() && path.get(1) == Some(&b':'))
        .map(u8::to_ascii_uppercase)
}

/// Whether Windows' own Mount is what opening `path` (a disc or disk image) does, rather than
/// another app the user chose for it (7-Zip, a disc burner…).
pub(crate) fn mounts_by_default(path: &Path) -> bool {
    let Some(ext) = path.extension() else {
        return false;
    };
    let mut dotted = OsString::from(".");
    dotted.push(ext);
    associations::prog_id(&dotted).is_some_and(|progid| {
        ["Windows.IsoFile", "Windows.VhdFile"]
            .iter()
            .any(|own| progid.eq_ignore_ascii_case(own))
    })
}

/// Mounts a disc or disk image and returns its drive (`"F:\"`), if one shows up. A disc image is
/// attached read-only the way File Explorer's Mount does it (no administrator needed), without the
/// File Explorer window Mount opens; a VHD goes through Windows' own Mount, which asks for one.
///
/// # Errors
///
/// When the image can't be attached or Windows can't mount it.
pub(crate) fn mount_disk_image(owner: isize, path: &Path) -> Result<Option<String>, Error> {
    let before = DriveLetters::now();
    let disc = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("iso") || ext.eq_ignore_ascii_case("img"));
    if disc {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_goes_by_its_letter_in_any_case() {
        assert_eq!(letter_of(Path::new(r"e:\Glint\Glint.exe")), Some(b'E'));
        assert_eq!(letter_of(Path::new("E:")), Some(b'E'));
        for other in [r"\\nas\photos", r"\\?\E:\a", "Glint.exe", ""] {
            assert_eq!(letter_of(Path::new(other)), None, "{other}");
        }
    }
}
