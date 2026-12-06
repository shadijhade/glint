//! Cheap answers for the folder head's smart buttons: whether a folder has a history to scrub (Time Machine).
//! Each asks the sources of [`crate::time_machine`] for one hit instead of the whole timeline, and none is meant
//! for the UI thread.

use shadui_index::shadow::Snapshot;
use std::path::Path;
use std::sync::OnceLock;

/// Every drive's shadow copies, asked once per session: listing them can take a moment (the service, or VSS
/// itself), and a new one a minute ago isn't worth asking again for. A folder asked about while the list is on its
/// way waits for it rather than asking again.
static SHADOWS: OnceLock<Vec<Snapshot>> = OnceLock::new();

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
    SHADOWS
        .get_or_init(crate::versions::snapshots)
        .iter()
        .filter(|copy| copy.drive.eq_ignore_ascii_case(drive))
        .any(|copy| crate::fsx::stat(Path::new(&format!("{}{rest}", copy.root))).is_some_and(|s| s.dir))
}
