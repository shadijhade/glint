//! What the dock's end notices about the folder shown: it is changing now, files in it changed since it was last open, or
//! its drive is nearly full.
//!
//! Only what is known is said: no pulse, no "Changing now"; no drive found for the folder, no word about
//! space.

use crate::explorer::{Drive, DriveKind};
use glint_model::format::{Dated, dated, plural_sentence};
use glint_model::since::ChangedSince;

/// Something worth saying about the folder shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Insight {
    /// Files are being written or removed in the folder shown: its last minute.
    Changing([u8; 30]),
    /// This many files in the folder changed since it was last open, in Unix milliseconds.
    Since {
        /// How many.
        files: usize,
        /// When it was last open.
        last: i64,
    },
    /// The folder's drive is nearly full: its root, as "C:".
    NearlyFull(String),
}

/// What to say about `folder`, if anything (an empty `folder` is a place that has nothing to say).
#[must_use]
pub fn insight(
    folder: &str,
    pulse: Option<[u8; 30]>,
    changed: Option<&ChangedSince>,
    drives: &[Drive],
) -> Option<Insight> {
    if folder.is_empty() {
        return None;
    }
    if let Some(pulse) = pulse {
        return Some(Insight::Changing(pulse));
    }
    if let Some(changed) = changed {
        return Some(Insight::Since {
            files: changed.files.len(),
            last: changed.last,
        });
    }
    let lower = folder.to_lowercase();
    let drive = drives.iter().find(|drive| {
        let root = drive.path.to_lowercase();
        !root.is_empty() && lower.starts_with(&root)
    })?;
    (drive.kind == DriveKind::Fixed && nearly_full(drive))
        .then(|| Insight::NearlyFull(drive.path.trim_end_matches(['\\', '/']).to_string()))
}

/// "3 files changed since 9:12 AM": how many files changed since the folder was `last` open, as it is said at `now`.
pub(super) fn since_words(files: usize, last: i64, now: i64) -> String {
    let (yesterday, when) = match dated(last, now) {
        Some(Dated::Yesterday(time)) => (true, time),
        Some(Dated::Today(when) | Dated::Other(when)) => (false, when),
        None => (false, String::new()),
    };
    let when = [("when", when.as_str())];
    if yesterday {
        // For translators: "{when}" is a time of day: "9:12 AM".
        plural_sentence(
            files,
            "{n} file changed since yesterday {when}",
            "{n} files changed since yesterday {when}",
            &when,
        )
    } else {
        // For translators: "{when}" is a time of day, "9:12 AM", or a date and a time, "Oct 3, 2026 4:15 PM".
        plural_sentence(
            files,
            "{n} file changed since {when}",
            "{n} files changed since {when}",
            &when,
        )
    }
}

/// A drive is nearly full: under a tenth and under 15 GB free (a big drive with 100 GB left is fine).
fn nearly_full(drive: &Drive) -> bool {
    drive.total > 0 && drive.free.saturating_mul(10) < drive.total && drive.free < 15 << 30
}
