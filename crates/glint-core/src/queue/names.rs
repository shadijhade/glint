//! A name that's taken where a file goes. The job asks what to do, and Keep both and Replace act on the answer.

use super::{Answer, Job, JobState, tell};
use glint_model::paths::into_text;
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

/// "name (2).ext" and on: the first that neither the disk nor `planned` (the names this job has handed out, as
/// `key` makes them) holds. None when every numbered name is taken.
pub(crate) fn free_name(path: &Path, planned: &HashSet<String>) -> Option<PathBuf> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return None;
    };
    (2..10_000)
        .map(|n| parent.join(crate::fsx::numbered(name, crate::fsx::NewItem::File, n)))
        .find(|p| !exact_path(p).exists() && !planned.contains(&key(p)))
}

/// A path as the job compares names: lowercased, since Windows compares them without case.
pub(crate) fn key(path: &Path) -> String {
    into_text(path).to_lowercase()
}

/// Clears what keeps a copy from going over the file at `path`: that it is read-only, hidden or a system file.
pub(super) fn clear_for_replacing(path: &Path) {
    use glint_model::entries::attr::{HIDDEN, READONLY, SYSTEM};
    clear(path, READONLY | HIDDEN | SYSTEM);
}

/// Clears the read-only attribute of `path`, leaving the others.
pub(crate) fn clear_read_only(path: &Path) {
    clear(path, glint_model::entries::attr::READONLY);
}

/// Clears those of `unwanted` that are among the attributes of `path`, leaving the others.
fn clear(path: &Path, unwanted: u32) {
    use std::os::windows::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(exact_path(path)) else {
        return;
    };
    let attributes = meta.file_attributes();
    if attributes & unwanted != 0 {
        crate::fsx::unreported(
            glint_win::files::set_attributes(path, attributes & !unwanted),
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
