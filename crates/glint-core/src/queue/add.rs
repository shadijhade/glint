//! Adding a job to the queue, once its folders are reachable and this account may change them.

use super::{Error, Job, JobKind, JobState, JobView, queue, tell, work};
use crate::host::AppHandle;
use crate::host::async_runtime::spawn_blocking;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// Adds a copy or a move of `sources` into `dest`: its id. It starts when the ones before it are done.
/// Off the UI thread: a sleeping network share can take seconds to say it's a folder.
///
/// # Errors
///
/// When a source or the destination can't be reached, `dest` isn't a folder, or a folder would be copied into itself.
pub async fn queue_add(
    app: AppHandle,
    kind: JobKind,
    sources: Vec<String>,
    dest: String,
    verify: bool,
) -> Result<u64, Error> {
    spawn_blocking(move || add(app, kind, sources, dest, verify)).await?
}

/// Adds a copy or move of `sources` into `dest` to the queue: its id.
///
/// # Errors
///
/// When a source or the destination can't be reached, `dest` isn't a folder, a folder would be copied into itself, or
/// this account may not change `dest` or what a move takes away.
fn add(app: AppHandle, kind: JobKind, sources: Vec<String>, dest: String, verify: bool) -> Result<u64, Error> {
    // A Windows share Glint has a connection for is signed in to first (remote/smb.rs).
    crate::remote::smb::ensure_all(sources.iter().map(String::as_str).chain([dest.as_str()]))?;
    if !Path::new(&dest).is_dir() {
        return Err(Error::NotAFolder(dest));
    }
    for source in &sources {
        if under(Path::new(&dest), Path::new(source)) {
            return Err(Error::IntoItself(source.clone()));
        }
    }
    if let Some(kept) = protected(kind, &sources, &dest) {
        return Err(Error::Protected(kept));
    }
    let start = {
        let mut q = queue();
        q.app = Some(app);
        q.next += 1;
        let id = q.next;
        let view = JobView {
            id,
            kind,
            sources,
            dest,
            verify,
            state: JobState::Waiting,
            ..Default::default()
        };
        q.jobs.push(Arc::new(Job::new(view)));
        q.waiting.push_back(id);
        let start = !q.worker;
        q.worker = true;
        (start, id)
    };
    if start.0 {
        crate::named_thread("queue", work);
    }
    tell(true);
    Ok(start.1)
}

/// How many of a move's folders are asked whether their items may be taken away: a long list from many folders (a
/// search's results) isn't opened one by one before the job is even added.
const FOLDERS_ASKED: usize = 16;

/// What this account may not change, which a job would fail on file by file: `dest`, where it can't make files and
/// folders, or for a move an item it can't take away. File Explorer asks for an administrator's rights there, so
/// such a copy is Windows' own to do.
pub(super) fn protected(kind: JobKind, sources: &[String], dest: &str) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    if refused(Path::new(dest), (FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY).0, 0) {
        return Some(dest.to_string());
    }
    if kind != JobKind::Move {
        return None;
    }
    // One item stands for its folder's: they mostly share what the folder allows. A link is asked about itself, as
    // it's the link that moves.
    let mut folders = std::collections::HashSet::new();
    sources
        .iter()
        .filter(|&source| folders.insert(Path::new(source).parent()))
        .take(FOLDERS_ASKED)
        .find(|source| refused(Path::new(source), DELETE.0, FILE_FLAG_OPEN_REPARSE_POINT.0))
        .cloned()
}

/// Whether Windows refuses this account `access` to `path`, asked by opening it for that alone (nothing is read or
/// changed). Anything else in the way (it's gone, a program holds it) isn't a refusal: the job says those file by
/// file.
fn refused(path: &Path, access: u32, flags: u32) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };
    std::fs::OpenOptions::new()
        .access_mode(access)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        // A folder opens only with backup semantics.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | flags)
        .open(path)
        .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

/// Whether `path` is `root` or inside it, as Windows compares paths: part by part, any case.
fn under(path: &Path, root: &Path) -> bool {
    let mut path = path.components();
    root.components().all(|part| {
        path.next()
            .is_some_and(|next| next.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
    })
}

#[cfg(test)]
mod tests {
    use super::under;
    use std::path::Path;

    #[test]
    fn a_folder_is_inside_another_whatever_the_case() {
        assert!(under(Path::new(r"c:\data\sub"), Path::new(r"C:\Data")));
        assert!(under(Path::new(r"C:\DATA"), Path::new(r"c:\data")));
        assert!(!under(Path::new(r"C:\data2"), Path::new(r"C:\data")));
        assert!(!under(Path::new(r"C:\other"), Path::new(r"C:\data")));
    }
}
