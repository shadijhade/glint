//! Drives ejected, and disc and disk images mounted, as their right-click menus do.

use super::super::Error;
use super::{context_verb, in_sta};
use crate::fsx::external_disk;
use glint_model::paths::into_text;
use glint_win::disks::{self, Stays};
use glint_win::shell::associations;
use glint_win::volumes::{self, DriveLetters};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
/// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
/// open) in a message of its own; this waits for the drive, or its disc, to go. A USB hard disk goes with all the drives
/// on it, and what keeps it is in the error.
///
/// # Errors
///
/// When the drive can't be ejected: Windows says why (a file on it is open, say). [`Error::RunsFromHere`] for the one
/// this Glint runs from, which Windows isn't asked for.
pub(crate) fn eject_drive(owner: isize, path: &Path) -> Result<(), Error> {
    let letter = letter_of(path).ok_or(Error::NotADrive)?;
    let root = root_of(letter);
    let disk = external_disk(Path::new(&root));
    let letters = disk.map_or_else(|| vec![letter], letters_on);
    if std::env::current_exe().is_ok_and(|exe| letter_of(&exe).is_some_and(|its| letters.contains(&its))) {
        return Err(Error::RunsFromHere);
    }
    let _unwatched: Vec<_> = letters
        .iter()
        .map(|&letter| crate::watch::let_go_on(&root_of(letter)))
        .collect();
    if let Some(disk) = disk {
        take_out(|| disks::take_out(disk), TRIES_AFTER)?;
    } else {
        let item = PathBuf::from(root.clone());
        in_sta(move || context_verb(owner, &[item], c"eject", true))??;
    }
    for _ in 0..50 {
        let there = DriveLetters::now().contains(char::from(letter)) && volumes::has_volume(Path::new(&root));
        if !there {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::NotEjected)
}

/// How long a disk is given before each time it is asked for again: what a virus scanner or the search index has open is
/// closed soon.
const TRIES_AFTER: [Duration; 3] = [
    Duration::from_millis(300),
    Duration::from_millis(700),
    Duration::from_millis(1500),
];

/// Takes a disk out by `ask`, once more after each of `waits` while something on it is open.
///
/// # Errors
///
/// When it stays, with what keeps it.
fn take_out(
    mut ask: impl FnMut() -> Result<(), Stays>,
    waits: impl IntoIterator<Item = Duration>,
) -> Result<(), Error> {
    let mut answer = ask();
    for wait in waits {
        if !matches!(answer, Err(Stays::InUse)) {
            break;
        }
        std::thread::sleep(wait);
        answer = ask();
    }
    answer.map_err(|stays| match stays {
        Stays::InUse => Error::DiskInUse,
        Stays::KeptBy(name) => Error::DiskKeptBy(into_text(name)),
        Stays::NotAllowed => Error::EjectNotAllowed,
        Stays::Failed(error) => Error::DiskStays(error),
    })
}

/// The letters of the drives on the disk with this number.
fn letters_on(disk: u32) -> Vec<u8> {
    let on_it = |letter: &u8| disks::number(Path::new(&root_of(*letter))).is_ok_and(|number| number == disk);
    let letters = DriveLetters::now()
        .iter()
        .filter_map(|letter| u8::try_from(letter).ok());
    letters.filter(on_it).collect()
}

/// The root of the drive with this letter, such as `E:\`.
fn root_of(letter: u8) -> String {
    format!("{}:\\", char::from(letter))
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
    fn a_disk_is_asked_for_again_while_something_on_it_is_open() {
        type Answer = fn() -> Result<(), Stays>;
        let asked = |answers: &[Answer]| {
            let mut times = 0;
            let ask = || {
                times += 1;
                answers.get(times - 1).map_or(Ok(()), |answer| answer())
            };
            let result = take_out(ask, [Duration::ZERO; 3]);
            (times, result)
        };
        let in_use: Answer = || Err(Stays::InUse);
        assert!(matches!(asked(&[|| Ok(())]), (1, Ok(()))));
        assert!(matches!(asked(&[in_use, in_use]), (3, Ok(()))));
        assert!(matches!(asked(&[in_use; 9]), (4, Err(Error::DiskInUse))));
        // Nothing of this ends by itself.
        let kept: Answer = || Err(Stays::KeptBy("Player.exe".into()));
        assert!(matches!(asked(&[kept; 9]), (1, Err(Error::DiskKeptBy(name))) if name == "Player.exe"));
        assert!(matches!(
            asked(&[|| Err(Stays::NotAllowed)]),
            (1, Err(Error::EjectNotAllowed))
        ));
    }

    #[test]
    fn the_drives_of_a_disk_are_found_by_its_number() {
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let letter = letter_of(Path::new(&windows)).expect("its letter");
        let disk = disks::number(Path::new(&root_of(letter))).expect("its disk");
        assert!(letters_on(disk).contains(&letter));
        assert_eq!(letters_on(u32::MAX), Vec::<u8>::new());
    }

    #[test]
    fn a_drive_goes_by_its_letter_in_any_case() {
        assert_eq!(letter_of(Path::new(r"e:\Glint\Glint.exe")), Some(b'E'));
        assert_eq!(letter_of(Path::new("E:")), Some(b'E'));
        for other in [r"\\nas\photos", r"\\?\E:\a", "Glint.exe", ""] {
            assert_eq!(letter_of(Path::new(other)), None, "{other}");
        }
    }
}
