//! Cheap answers for the folder head's smart buttons: whether a folder has a history to scrub (Time Machine).
//! Each asks the sources of [`crate::time_machine`] for one hit instead of the whole timeline, and none is meant
//! for the UI thread.

use glint_index::shadow::Snapshot;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Each drive's shadow copies, by drive.
type Shadows = Mutex<BTreeMap<String, Arc<OnceLock<Listed>>>>;

/// A drive's copies (their tops), and the shadow copy devices Windows had when they were listed.
struct Listed {
    devices: Vec<String>,
    roots: Vec<String>,
}

/// A drive's copies are listed the first time it is asked about, and again once Windows' shadow copy devices aren't
/// the ones it had then (a copy made or deleted since): listing them can take a moment (the service), while the
/// devices are one cheap read. A folder asked about while its drive's list is on its way waits for it rather than
/// asking again; a drive first asked about later (unlocked or attached since) is asked then.
static SHADOWS: Shadows = Mutex::new(BTreeMap::new());

/// Whether `folder` has something for Time Machine to scrub: a shadow copy that has it. (The change journal isn't
/// asked: it is the slowest source.) A network drive's copies are kept by the server and aren't listed, so it has
/// none here.
pub fn has_history(folder: &str) -> bool {
    let Ok(norm) = crate::fsx::normalize_exact(folder) else {
        return false;
    };
    let Some((drive, rest)) = norm.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':')) else {
        return false;
    };
    if crate::fsx::on_other_computer(&format!("{drive}\\")) {
        return false;
    }
    let rest = rest.trim_start_matches('\\');
    roots(&SHADOWS, drive, glint_index::shadow::devices(), copies)
        .iter()
        .any(|root| crate::fsx::stat(Path::new(&format!("{root}{rest}"))).is_some_and(|s| s.dir))
}

/// Every drive's copies: the service's list, or found by name. VSS isn't asked in this process: the button needs no
/// exact times, and Time Machine or Previous versions opened while it lists would be given copies found by name.
fn copies() -> Vec<Snapshot> {
    glint_index::client::snapshots().unwrap_or_else(|_| glint_index::shadow::probe())
}

/// The tops of `drive`'s copies, from `list` (every drive's copies) the first time the drive is asked about, and
/// again when `devices` (Windows' shadow copy devices now) differ from those of that list. The drive's entry is taken
/// under the lock and listed outside it, so a slow list holds up only that drive.
fn roots(shadows: &Shadows, drive: &str, devices: Vec<String>, list: impl FnOnce() -> Vec<Snapshot>) -> Vec<String> {
    let drive = drive.to_ascii_uppercase();
    let entry = {
        let mut drives = shadows.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = drives.entry(drive.clone()).or_default();
        if entry.get().is_some_and(|listed| listed.devices != devices) {
            *entry = Arc::default();
        }
        Arc::clone(entry)
    };
    entry
        .get_or_init(|| {
            let roots = list()
                .into_iter()
                .filter(|copy| copy.drive.eq_ignore_ascii_case(&drive))
                .map(|copy| copy.root)
                .collect();
            Listed { devices, roots }
        })
        .roots
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn copy(drive: &str, root: &str) -> Snapshot {
        Snapshot {
            root: root.into(),
            drive: drive.into(),
            created: 0,
            exact: true,
        }
    }

    fn devices(numbers: &[u32]) -> Vec<String> {
        numbers.iter().map(|n| format!("HarddiskVolumeShadowCopy{n}")).collect()
    }

    #[test]
    fn each_drive_is_listed_the_first_time_its_asked_about() {
        let shadows = Shadows::default();
        let asked = Cell::new(0);
        let list = || {
            asked.set(asked.get() + 1);
            vec![copy("C:", r"\\?\c1\"), copy("D:", r"\\?\d1\"), copy("C:", r"\\?\c2\")]
        };
        assert_eq!(
            roots(&shadows, "c:", devices(&[1, 2, 3]), list),
            [r"\\?\c1\", r"\\?\c2\"]
        );
        assert_eq!(
            roots(&shadows, "C:", devices(&[1, 2, 3]), list),
            [r"\\?\c1\", r"\\?\c2\"]
        );
        assert_eq!(asked.get(), 1);
        // A drive not asked about yet is listed when it is, not taken from an older list.
        assert_eq!(roots(&shadows, "D:", devices(&[1, 2, 3]), list), [r"\\?\d1\"]);
        assert_eq!(roots(&shadows, "E:", devices(&[1, 2, 3]), list), Vec::<String>::new());
        assert_eq!(roots(&shadows, "E:", devices(&[1, 2, 3]), list), Vec::<String>::new());
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn a_drive_is_listed_again_once_windows_copies_change() {
        let shadows = Shadows::default();
        let asked = Cell::new(0);
        // C:'s copy 1 is there the first time, then copy 2 is made, then copy 1 deleted.
        let list = || {
            asked.set(asked.get() + 1);
            match asked.get() {
                1 => vec![copy("C:", r"\\?\c1\")],
                2 => vec![copy("C:", r"\\?\c1\"), copy("C:", r"\\?\c2\")],
                _ => vec![copy("C:", r"\\?\c2\")],
            }
        };
        assert_eq!(roots(&shadows, "C:", devices(&[1]), list), [r"\\?\c1\"]);
        assert_eq!(roots(&shadows, "C:", devices(&[1]), list), [r"\\?\c1\"]);
        assert_eq!(asked.get(), 1);
        assert_eq!(roots(&shadows, "C:", devices(&[1, 2]), list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(roots(&shadows, "C:", devices(&[1, 2]), list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(asked.get(), 2);
        // As many devices as before, but not the same ones.
        assert_eq!(roots(&shadows, "C:", devices(&[2, 3]), list), [r"\\?\c2\"]);
        assert_eq!(asked.get(), 3);
    }
}
