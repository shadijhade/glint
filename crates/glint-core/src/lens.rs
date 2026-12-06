//! Cheap answers for the folder head's smart buttons: whether a folder has a history to scrub (Time Machine).
//! Each asks the sources of [`crate::time_machine`] for one hit instead of the whole timeline, and none is meant
//! for the UI thread.

use shadui_index::shadow::Snapshot;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Each drive's shadow copies (their tops), by drive.
type Shadows = Mutex<BTreeMap<String, Arc<OnceLock<Vec<String>>>>>;

/// Asked once per drive per session: listing the copies can take a moment (the service, or VSS itself), and a new
/// one a minute ago isn't worth asking again for. A folder asked about while its drive's list is on its way waits for
/// it rather than asking again; a drive first asked about later (unlocked or attached since) is asked then.
static SHADOWS: Shadows = Mutex::new(BTreeMap::new());

/// Whether `folder` has something for Time Machine to scrub: a shadow copy that has it. (The change journal isn't
/// asked: it is the slowest source.)
pub fn has_history(folder: &str) -> bool {
    let Ok(norm) = crate::fsx::normalize(folder) else {
        return false;
    };
    let Some((drive, rest)) = norm.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':')) else {
        return false;
    };
    let rest = rest.trim_start_matches('\\');
    roots(&SHADOWS, drive, crate::versions::snapshots)
        .iter()
        .any(|root| crate::fsx::stat(Path::new(&format!("{root}{rest}"))).is_some_and(|s| s.dir))
}

/// The tops of `drive`'s copies, from `list` (every drive's copies) the first time the drive is asked about. The
/// drive's entry is taken under the lock and listed outside it, so a slow list holds up only that drive.
fn roots(shadows: &Shadows, drive: &str, list: impl FnOnce() -> Vec<Snapshot>) -> Vec<String> {
    let drive = drive.to_ascii_uppercase();
    let entry = Arc::clone(
        shadows
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(drive.clone())
            .or_default(),
    );
    entry
        .get_or_init(|| {
            list()
                .into_iter()
                .filter(|copy| copy.drive.eq_ignore_ascii_case(&drive))
                .map(|copy| copy.root)
                .collect()
        })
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

    #[test]
    fn each_drive_is_listed_the_first_time_its_asked_about() {
        let shadows = Shadows::default();
        let asked = Cell::new(0);
        let list = || {
            asked.set(asked.get() + 1);
            vec![copy("C:", r"\\?\c1\"), copy("D:", r"\\?\d1\"), copy("C:", r"\\?\c2\")]
        };
        assert_eq!(roots(&shadows, "c:", list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(roots(&shadows, "C:", list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(asked.get(), 1);
        // A drive not asked about yet is listed when it is, not taken from an older list.
        assert_eq!(roots(&shadows, "D:", list), [r"\\?\d1\"]);
        assert_eq!(roots(&shadows, "E:", list), Vec::<String>::new());
        assert_eq!(asked.get(), 3);
    }
}
