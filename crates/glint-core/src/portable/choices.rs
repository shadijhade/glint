//! What a portable copy does to Windows, PC by PC.
//!
//! Such a copy goes from one PC to the next, and what it was told on one of them, such as to start with Windows, is for
//! that one. So those choices aren't with the settings, which go along: `pcs.json` in the data folder has them under
//! what tells the PC and the person from others. A PC that puts its system drive back as it was at every start is the
//! same one.

use super::{data, volume};
use crate::fsx::{lowercase, write_whole};
use crate::media_tools::seahash;
use crate::verbs::Entries;
use glint_win::shell::KnownFolder;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::{fs, io};

const FILE: &str = "pcs.json";

/// What was last read or written, and the data folder it is in.
static KNOWN: Mutex<Option<(PathBuf, Choices)>> = Mutex::new(None);

/// What the person turned on for one PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Choices {
    /// What Glint takes over from File Explorer while it runs.
    pub file_explorer: Entries,
    /// Glint starts when the person signs in.
    pub start_with_windows: bool,
    /// Passwords stay in Windows Credential Manager once the person has signed out.
    pub keep_passwords: bool,
}

/// What this copy does on this PC. Nothing where it isn't portable.
#[must_use]
pub fn choices() -> Choices {
    let Some(data) = data() else {
        return Choices::default();
    };
    let choices = this_pc().and_then(|pc| all(data).remove(&pc)).unwrap_or_default();
    know(data, choices);
    choices
}

/// [`choices`] as this Glint last read or changed them, for the window, which asks as it draws.
#[must_use]
pub fn known_choices() -> Choices {
    let Some(data) = data() else {
        return Choices::default();
    };
    let known = KNOWN.lock().unwrap_or_else(PoisonError::into_inner).clone();
    known
        .filter(|(of, _)| of == data)
        .map_or_else(choices, |(_, known)| known)
}

fn know(data: &Path, choices: Choices) {
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some((data.to_path_buf(), choices));
}

/// Changes what this copy does on this PC, and nothing of what it does on others.
///
/// # Errors
///
/// When this copy isn't portable, or its data folder can't be written.
pub fn choose(change: impl FnOnce(&mut Choices)) -> io::Result<()> {
    /// The file is read and written by one thread at a time.
    static CHANGING: Mutex<()> = Mutex::new(());
    let (Some(data), Some(pc)) = (data(), this_pc()) else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    let _alone = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut all = all(data);
    let before = all.get(&pc).copied().unwrap_or_default();
    let mut now = before;
    change(&mut now);
    if now == before {
        return Ok(());
    }
    all.insert(pc, now);
    // A PC on which nothing is on needs no entry.
    all.retain(|_, choices| *choices != Choices::default());
    fs::create_dir_all(data)?;
    write_whole(&data.join(FILE), &serde_json::to_vec_pretty(&all)?)?;
    know(data, now);
    Ok(())
}

/// The choices of every PC, in the data folder `data`.
fn all(data: &Path) -> BTreeMap<String, Choices> {
    fs::read(data.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// What tells this PC and the person signed in from others: the folder of the person's own, and the volume that has it.
/// As a digest, since the file goes to other people's PCs.
fn this_pc() -> Option<String> {
    let home = KnownFolder::Profile.path().ok()?;
    let mut both = lowercase(home.as_os_str());
    if let Some(volume) = volume(&home) {
        both.push("|");
        both.push(volume.id);
    }
    Some(format!("{:016x}", seahash(both.as_encoded_bytes())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portable::testing::as_portable;

    #[test]
    fn a_choice_is_for_the_pc_it_was_made_on() {
        let folder = std::env::temp_dir().join(format!("glint-choices-{}", std::process::id()));
        let file = folder.join("data").join(FILE);
        assert!(choose(|_| ()).is_err(), "an installed copy has no such choices");
        let _pretended = as_portable(&folder);
        assert_eq!(choices(), Choices::default());
        choose(|_| ()).unwrap();
        assert!(!file.exists(), "nothing was chosen");

        choose(|choices| choices.start_with_windows = true).unwrap();
        // The same copy on another PC, where it does something else.
        let there = r#""0123": {"fileExplorer": {"menu": true}, "laterThing": 1}"#;
        let here = fs::read_to_string(&file).unwrap();
        fs::write(&file, here.replacen('{', &format!("{{{there},"), 1)).unwrap();
        assert!(choices().start_with_windows && !choices().file_explorer.menu);
        choose(|choices| choices.keep_passwords = true).unwrap();
        assert!(choices().start_with_windows && choices().keep_passwords);
        assert!(all(&folder.join("data"))["0123"].file_explorer.menu);

        assert!(known_choices().keep_passwords);
        choose(|choices| *choices = Choices::default()).unwrap();
        assert_eq!(known_choices(), Choices::default());
        assert_eq!(all(&folder.join("data")).into_keys().collect::<Vec<_>>(), ["0123"]);
        fs::write(&file, "not the file").unwrap();
        assert_eq!(choices(), Choices::default());
        fs::remove_dir_all(&folder).unwrap();
    }
}
