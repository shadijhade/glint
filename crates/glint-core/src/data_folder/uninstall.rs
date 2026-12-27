//! What the uninstaller asks of Glint about its data (`crates/glint/installer/installer.nsi`), when the person doesn't
//! want to keep it. The uninstaller deletes the two usual folders itself. Which folder the person chose instead, and
//! what in there is Glint's, only Glint knows.

use super::copying::erase;
use super::home::Home;
use super::lock::take;
use super::{Error, Place, is_there, own_home};
use crate::remote::secrets;
use glint_model::paths::into_text;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

/// How long what the uninstaller has just closed is waited for: a Glint, and the tools it ran from the folder.
const PATIENCE: Duration = Duration::from_secs(2);

/// Answers `Glint.exe data-folder where <file>` with the folders that the person chose, and does
/// `Glint.exe data-folder remove <file>`, which answers with what is still there and why. The answer goes into that
/// file as UTF-16, which NSIS reads, and is empty when there is nothing to say. None for any other command line.
pub(crate) fn cli() -> Option<i32> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let [about, asked, file] = args.as_slice() else {
        return None;
    };
    if about != "data-folder" {
        return None;
    }
    let home = own_home();
    let said = if asked == "where" {
        home.map_or_else(Vec::new, |home| home.chosen().into_iter().map(into_text).collect())
    } else if asked == "remove" {
        let passwords = secrets::delete_all().err().map(|error| error.to_string());
        let data = home.map_or_else(Vec::new, |home| home.remove());
        data.into_iter().chain(passwords).collect()
    } else {
        return Some(2);
    };
    let said: Vec<u8> = said.join("\r\n").encode_utf16().flat_map(u16::to_le_bytes).collect();
    Some(i32::from(std::fs::write(file, said).is_err()))
}

impl Home {
    /// The folders that the person chose: the one with the data, and the one that still has what the last move left.
    pub(super) fn chosen(&self) -> Vec<PathBuf> {
        let entry = self.read();
        let folder = |place| match place {
            Place::Chosen(folder) => Some(folder),
            Place::Usual => None,
        };
        // The person can have deleted what was left.
        let left = entry.left.and_then(folder).filter(|left| is_there(left));
        folder(entry.place).into_iter().chain(left).collect()
    }

    /// Deletes the data for good that is in folders that the person chose, and forgets those. Says of each one that
    /// still has its data why.
    pub(super) fn remove(&self) -> Vec<String> {
        // A copy that waits for the next start goes first.
        let called_off = self.call_off().err().map(|error| error.to_string());
        let stays = |folder: PathBuf| {
            let error = remove_from(&folder).err()?;
            Some(format!("{}: {error}", into_text(folder)))
        };
        let said = self.chosen().into_iter().filter_map(stays).chain(called_off).collect();
        self.forget();
        said
    }
}

/// Deletes the data in `folder` for good.
///
/// # Errors
///
/// When it isn't there, another Glint uses it, or Windows doesn't delete it.
fn remove_from(folder: &Path) -> Result<(), Error> {
    if !is_there(folder) {
        return Err(Error::Gone);
    }
    if matches!(take(folder, PATIENCE), Ok(None)) {
        return Err(Error::InUse);
    }
    let start = Instant::now();
    loop {
        let erased = erase(folder);
        if erased.is_ok() || start.elapsed() > PATIENCE {
            return erased;
        }
        sleep(PATIENCE / 10);
    }
}
