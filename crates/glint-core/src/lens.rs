//! Cheap answers for the folder head's smart buttons: whether a folder has a history to scrub (Time Machine).
//! Each asks the sources of [`crate::time_machine`] for one hit instead of the whole timeline, and none is meant
//! for the UI thread.

use shadui_index::shadow::Snapshot;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Each drive's shadow copies and when they were listed, by drive.
type Shadows = Mutex<BTreeMap<String, Arc<OnceLock<Listed>>>>;

/// A drive's copies (their tops), as listed at `at`.
struct Listed {
    at: Instant,
    roots: Vec<String>,
}

/// A drive with copies is asked once per session: listing them can take a moment (the service, or VSS itself), and
/// a new one a minute ago isn't worth asking again for. A drive found without any is asked again once that answer is
/// [`EMPTY_KEPT`] old: it may have come from a source that couldn't see them (the service not running yet, VSS given
/// up on), or a restore point may have been made since. A folder asked about while its drive's list is on its way
/// waits for it rather than asking again; a drive first asked about later (unlocked or attached since) is asked then.
static SHADOWS: Shadows = Mutex::new(BTreeMap::new());

/// How long a drive found without shadow copies is taken to have none.
const EMPTY_KEPT: Duration = Duration::from_secs(60);

/// Whether `folder` has something for Time Machine to scrub: a shadow copy that has it. (The change journal isn't
/// asked: it is the slowest source.) A network drive's copies are kept by the server and aren't listed, so it has
/// none here.
pub fn has_history(folder: &str) -> bool {
    let Ok(norm) = crate::fsx::normalize(folder) else {
        return false;
    };
    let Some((drive, rest)) = norm.split_at_checked(2).filter(|(drive, _)| drive.ends_with(':')) else {
        return false;
    };
    if crate::fsx::on_other_computer(&format!("{drive}\\")) {
        return false;
    }
    let rest = rest.trim_start_matches('\\');
    roots(&SHADOWS, drive, EMPTY_KEPT, crate::versions::snapshots)
        .iter()
        .any(|root| crate::fsx::stat(Path::new(&format!("{root}{rest}"))).is_some_and(|s| s.dir))
}

/// The tops of `drive`'s copies, from `list` (every drive's copies) the first time the drive is asked about, and
/// again when it had none `empty_kept` or longer ago. The drive's entry is taken under the lock and listed outside
/// it, so a slow list holds up only that drive.
fn roots(shadows: &Shadows, drive: &str, empty_kept: Duration, list: impl FnOnce() -> Vec<Snapshot>) -> Vec<String> {
    let drive = drive.to_ascii_uppercase();
    let entry = {
        let mut drives = shadows.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = drives.entry(drive.clone()).or_default();
        if entry
            .get()
            .is_some_and(|listed| listed.roots.is_empty() && listed.at.elapsed() >= empty_kept)
        {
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
            Listed {
                at: Instant::now(),
                roots,
            }
        })
        .roots
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const HOUR: Duration = Duration::from_secs(3600);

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
        assert_eq!(roots(&shadows, "c:", HOUR, list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(roots(&shadows, "C:", HOUR, list), [r"\\?\c1\", r"\\?\c2\"]);
        assert_eq!(asked.get(), 1);
        // A drive not asked about yet is listed when it is, not taken from an older list.
        assert_eq!(roots(&shadows, "D:", HOUR, list), [r"\\?\d1\"]);
        assert_eq!(roots(&shadows, "E:", HOUR, list), Vec::<String>::new());
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn a_drive_found_without_copies_is_asked_again_once_that_answer_is_old() {
        let shadows = Shadows::default();
        let asked = Cell::new(0);
        // E: has no copies the first time it is listed, and one from then on.
        let list = || {
            asked.set(asked.get() + 1);
            let mut all = vec![copy("C:", r"\\?\c1\")];
            if asked.get() > 1 {
                all.push(copy("E:", r"\\?\e1\"));
            }
            all
        };
        assert_eq!(roots(&shadows, "E:", HOUR, list), Vec::<String>::new());
        assert_eq!(roots(&shadows, "E:", HOUR, list), Vec::<String>::new());
        assert_eq!(asked.get(), 1);
        assert_eq!(roots(&shadows, "E:", Duration::ZERO, list), [r"\\?\e1\"]);
        assert_eq!(asked.get(), 2);
        // Copies once found are kept, however old the answer.
        assert_eq!(roots(&shadows, "E:", Duration::ZERO, list), [r"\\?\e1\"]);
        assert_eq!(roots(&shadows, "C:", Duration::ZERO, list), [r"\\?\c1\"]);
        assert_eq!(roots(&shadows, "C:", Duration::ZERO, list), [r"\\?\c1\"]);
        assert_eq!(asked.get(), 3);
    }
}
