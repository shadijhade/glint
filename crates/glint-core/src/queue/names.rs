//! A name that's taken where a file goes. The job asks what to do, and Keep both and Replace act on the answer.

use super::{Answer, Job, JobState, tell};
use glint_model::paths::into_text;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

/// "name (2).ext" and on: the first that isn't taken.
pub(crate) fn free_name(path: &Path) -> PathBuf {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return path.to_path_buf();
    };
    (2..10_000)
        .map(|n| parent.join(crate::fsx::numbered(name, crate::fsx::NewItem::File, n)))
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Clears the read-only attribute of `path`, leaving the others.
pub(crate) fn clear_read_only(path: &Path) {
    use glint_model::entries::attr::READONLY;
    use std::os::windows::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(path) else { return };
    let attributes = meta.file_attributes();
    if attributes & READONLY != 0 {
        crate::fsx::unreported(
            glint_win::files::set_attributes(path, attributes & !READONLY),
            crate::fsx::Unreported::NextStepReports,
        );
    }
}

/// What to do with a name taken: the answer for the rest, or the one asked for now (None: cancelled).
pub(super) fn ask(job: &Job, path: &Path) -> Option<Answer> {
    let always = *job.always.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(always) = always {
        return Some(always);
    }
    job.steer(|control| control.answer = None);
    job.set(|v| {
        v.state = JobState::Asking;
        v.conflict = Some(into_text(path));
    });
    tell(true);
    let answer = job.answer()?;
    job.set(|v| {
        v.state = JobState::Copying;
        v.conflict = None;
    });
    Some(answer)
}
