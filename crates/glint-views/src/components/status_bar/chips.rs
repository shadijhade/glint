//! What the dock's end notices about the folder shown: it is changing now, or its drive is nearly full.
//!
//! Only what is known is said: no pulse, no "Changing now"; no drive found for the folder, no word about
//! space.

use crate::explorer::{Drive, DriveKind};

/// Something worth saying about the folder shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Insight {
    /// Files are being written or removed in the folder shown: its last minute.
    Changing([u8; 30]),
    /// The folder's drive is nearly full: its root, as "C:".
    NearlyFull(String),
}

/// What to say about `folder`, if anything (an empty `folder` is a place that has nothing to say).
#[must_use]
pub fn insight(folder: &str, changing: bool, pulse: Option<[u8; 30]>, drives: &[Drive]) -> Option<Insight> {
    if folder.is_empty() {
        return None;
    }
    if changing && let Some(pulse) = pulse {
        return Some(Insight::Changing(pulse));
    }
    let lower = folder.to_lowercase();
    let drive = drives.iter().find(|drive| {
        let root = drive.path.to_lowercase();
        !root.is_empty() && lower.starts_with(&root)
    })?;
    (drive.kind == DriveKind::Fixed && nearly_full(drive))
        .then(|| Insight::NearlyFull(drive.path.trim_end_matches(['\\', '/']).to_string()))
}

/// A drive is nearly full: under a tenth and under 15 GB free (a big drive with 100 GB left is fine).
fn nearly_full(drive: &Drive) -> bool {
    drive.total > 0 && drive.free.saturating_mul(10) < drive.total && drive.free < 15 << 30
}
