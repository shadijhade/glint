//! A name that's taken where a file goes. The job asks what to do, and Keep both and Replace act on the answer.

use super::{Answer, Job, JobState, tell};
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::time::Duration;

/// "name (2).ext" and on: the first that isn't taken.
pub(crate) fn free_name(path: &Path) -> PathBuf {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return path.to_path_buf();
    };
    let name = name.to_string_lossy();
    (2..10_000)
        .map(|n| parent.join(crate::fsx::numbered(&name, false, n)))
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.to_path_buf())
}

/// Clears the read-only attribute of `path`, leaving the others.
pub(crate) fn clear_read_only(path: &Path) {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    use windows::core::PCWSTR;
    let Ok(meta) = std::fs::metadata(path) else { return };
    let attributes = meta.file_attributes();
    if attributes & FILE_ATTRIBUTE_READONLY.0 != 0 {
        // With the \\?\ prefix a path past MAX_PATH needs, which `fs` adds by itself.
        let wide = glint_win::text::wide_path(path);
        // SAFETY: `wide` ends in a zero and lives through the call.
        let _ = unsafe {
            SetFileAttributesW(
                PCWSTR(wide.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(attributes & !FILE_ATTRIBUTE_READONLY.0),
            )
        };
    }
}

/// What to do with a name taken: the answer for the rest, or the one asked for now (None: cancelled).
pub(super) fn ask(job: &Job, path: &Path) -> Option<Answer> {
    let always = *job.always.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(always) = always {
        return Some(always);
    }
    *job.answer.lock().unwrap_or_else(PoisonError::into_inner) = None;
    job.set(|v| {
        v.state = JobState::Asking;
        v.conflict = Some(path.to_string_lossy().into_owned());
    });
    tell(true);
    let mut woken = job.woken.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if job.stop() {
            return None;
        }
        let answer = *job.answer.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(answer) = answer {
            drop(woken);
            job.set(|v| {
                v.state = JobState::Copying;
                v.conflict = None;
            });
            return Some(answer);
        }
        woken = job
            .wake
            .wait_timeout(woken, Duration::from_millis(250))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}
