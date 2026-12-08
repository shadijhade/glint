//! Passwords for archives, kept in memory once one opens what it was given for.

use super::copies::head_of;
use super::open::{enter, spot};
use super::read::ItemIndex;
use super::{Error, Failure, Spot, guarded, state};
use crate::host::async_runtime::spawn_blocking;

/// Keeps `password` for the archive `path` goes into, once it opens what's there: the archive's list
/// of files when that's encrypted, or the password-protected file `path` is. One that doesn't is
/// forgotten again. Passwords stay in memory, until Glint closes.
///
/// # Errors
///
/// When `path` isn't in an archive, or `password` doesn't open what it's kept for.
pub async fn archive_unlock(path: String, password: String) -> Result<(), Error> {
    Ok(spawn_blocking(move || guarded(|| unlock(&path, &password))).await??)
}

/// Keeps `password` for the archive that locks `path`, when it opens what's there.
///
/// # Errors
///
/// When `path` isn't in an archive, or `password` doesn't open it.
pub(super) fn unlock(path: &str, password: &str) -> Result<(), Failure> {
    let archive = match spot(path).ok_or(Failure::NotFound)? {
        Err(Failure::EncryptedList(archive) | Failure::WrongPassword(archive)) if !archive.is_empty() => archive,
        Err(e) => return Err(e),
        Ok(spot) => match locked_by(&spot) {
            Some(archive) => archive,
            None => return Ok(()),
        },
    };
    let key = archive.to_lowercase();
    let before = state().passwords.insert(key.clone(), password.to_string());
    forget(&key);
    if spot(path)
        .ok_or(Failure::NotFound)?
        .and_then(|spot| opens(&spot, &key))
        .is_err()
    {
        match before {
            Some(before) => state().passwords.insert(key.clone(), before),
            None => state().passwords.remove(&key),
        };
        forget(&key);
        return Err(Failure::WrongPassword(String::new()));
    }
    Ok(())
}

/// The archive (as the UI writes it) whose password opens the file at `spot`, if one is wanted: the
/// archive it's in, when it's password-protected there and that archive has no password yet; the
/// archive it is, when its list of files is; or the archive it's in, whose password isn't this file's.
fn locked_by(spot: &Spot) -> Option<String> {
    let node = spot.node();
    if node.dir {
        return None;
    }
    let item = node.item as ItemIndex;
    if matches!(spot.archive.source.problem(item), Some(Failure::Encrypted)) {
        return Some(spot.archive.path.clone());
    }
    if let Err(Failure::EncryptedList(archive) | Failure::WrongPassword(archive)) = enter(&spot.archive, spot.node)
        && !archive.is_empty()
    {
        return Some(archive);
    }
    spot.archive.source.encrypted(item).then(|| spot.archive.path.clone())
}

/// Whether, with the password now kept for the archive `key` (lowercase), what `spot` is opens: its list
/// of files (read to get to a folder), a file's first byte when the password is for the archive it's in,
/// or else the list of files of the archive the file is.
///
/// # Errors
///
/// When what `spot` is can't be opened with the password.
fn opens(spot: &Spot, key: &str) -> Result<(), Failure> {
    if spot.node().dir {
        Ok(())
    } else if spot.archive.path.to_lowercase() == key {
        head_of(&spot.archive, spot.node, 1).map(|_| ())
    } else {
        enter(&spot.archive, spot.node).map(|_| ())
    }
}

/// Drops the archive at `key` (lowercase), and archives in it, from memory: they're read again, with
/// the password they have now.
fn forget(key: &str) {
    let inside = format!("{key}\\");
    state().opened.retain(|o| {
        let path = o.path.to_lowercase();
        path != key && !path.starts_with(&inside)
    });
}
