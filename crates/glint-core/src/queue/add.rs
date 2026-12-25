//! Adding a job to the queue, once its folders are reachable and this account may change them.

use super::{Error, Job, JobKind, JobState, JobView, queue, tell, work};
use crate::host::AppHandle;
use crate::host::async_runtime::spawn_blocking;
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::{base_name, into_text};
use glint_win::text::exact_path;
use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

/// Adds a copy or a move of `sources` into `dest`: its id. It starts when the ones before it are done.
/// Off the UI thread: a sleeping network share can take seconds to say it's a folder.
///
/// The paths are the ones the caller has, not text: a name may hold an unpaired surrogate, which text can't.
///
/// # Errors
///
/// When a source or the destination can't be reached, `dest` isn't a folder, or a folder would be copied into itself.
pub async fn queue_add(
    app: AppHandle,
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    verify: bool,
) -> Result<u64, Error> {
    spawn_blocking(move || add(app, kind, sources, dest, verify)).await?
}

/// Adds a copy or move of `sources` into `dest` to the queue: its id.
///
/// # Errors
///
/// When a source or the destination can't be reached, `dest` isn't a folder or is a server's list of shares, a folder
/// would be copied into itself, an item is in `dest` already, a share would itself be moved, or this account may not change
/// `dest` or what a move takes away.
fn add(app: AppHandle, kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf, verify: bool) -> Result<u64, Error> {
    let mut sources = without_marks(sources);
    if kind == JobKind::Move {
        sources = crate::fsx::outermost(sources);
    }
    // A Windows share Glint has a connection for is signed in to first (remote/smb.rs). It reads the share from the
    // path as text, which a name with an unpaired surrogate below the share doesn't change.
    let texts: Vec<String> = sources.iter().map(into_text).chain([into_text(&dest)]).collect();
    crate::remote::smb::ensure_all(texts.iter().map(String::as_str))?;
    let leaving = if kind == JobKind::Move {
        texts.get(..sources.len())
    } else {
        None
    };
    if let Some(server) = crate::fsx::server_that_must(&texts, leaving.unwrap_or_default()) {
        return Err(Error::OnlyOnServer(server.to_owned()));
    }
    if !exact_path(&dest).is_dir() {
        return Err(Error::NotAFolder(into_text(dest)));
    }
    goes(&sources, &dest)?;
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
            sources: sources.iter().map(into_text).collect(),
            dest: into_text(&dest),
            verify,
            state: JobState::Waiting,
            ..Default::default()
        };
        q.jobs.push(Arc::new(Job::new(view, sources, dest)));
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

/// Leaves out of `sources` each `.glint-marks` that others of its folder go with. Each of them takes its own marks along
/// (`marks::carry`), and the file would go over the one there, which has those of what is there.
fn without_marks(mut sources: Vec<PathBuf>) -> Vec<PathBuf> {
    let has_marks = |path: &Path| {
        path.file_name()
            .is_some_and(|name| name.eq_ignore_ascii_case(BESIDE_NAME))
            && exact_path(path).is_file()
    };
    let files: HashSet<PathBuf> = sources.iter().filter(|path| has_marks(path)).cloned().collect();
    if !files.is_empty() {
        let others = sources.iter().filter(|path| !files.contains(*path));
        let folders: HashSet<PathBuf> = others.filter_map(|path| Some(path.parent()?.to_path_buf())).collect();
        let goes_along = |path: &Path| path.parent().is_some_and(|folder| folders.contains(folder));
        sources.retain(|path| !(files.contains(path) && goes_along(path)));
    }
    sources
}

/// Checks that `sources` can go into the folder `dest`.
///
/// # Errors
///
/// When a folder would go into itself, or an item is there already, by whatever path: the job would ask whether to replace
/// the item with itself, and a move would take an empty folder away for good.
fn goes(sources: &[PathBuf], dest: &Path) -> Result<(), Error> {
    let resolve = |path: &Path| std::fs::canonicalize(exact_path(path)).ok();
    // The destination is resolved once for every source, not once per source.
    let resolved_dest = resolve(dest);
    // The items of one folder are all there, or none.
    let mut folders = HashSet::new();
    for source in sources {
        if under(dest, source, resolved_dest.as_deref()) {
            return Err(Error::IntoItself(into_text(source)));
        }
        if let Some(folder) = source.parent()
            && folders.insert(folder)
            && under(dest, folder, resolved_dest.as_deref())
            && under(folder, dest, resolve(folder).as_deref())
        {
            return Err(Error::InPlace(base_name(&into_text(source)).to_owned()));
        }
    }
    Ok(())
}

/// How many of a move's folders are asked whether their items may be taken away: a long list from many folders (a
/// search's results) isn't opened one by one before the job is even added.
const FOLDERS_ASKED: usize = 16;

/// What this account may not change, which a job would fail on file by file: `dest`, where it can't make files and
/// folders, or for a move an item it can't take away. File Explorer asks for an administrator's rights there, so
/// such a copy is Windows' own to do.
pub(super) fn protected(kind: JobKind, sources: &[PathBuf], dest: &Path) -> Option<String> {
    use windows::Win32::Storage::FileSystem::{
        DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    if refused(dest, (FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY).0, 0) {
        return Some(into_text(dest));
    }
    if kind != JobKind::Move {
        return None;
    }
    // One item stands for its folder's: they mostly share what the folder allows. A link is asked about itself, as
    // it's the link that moves.
    let mut folders = HashSet::new();
    sources
        .iter()
        .filter(|&source| folders.insert(source.parent()))
        .take(FOLDERS_ASKED)
        .find(|source| refused(source, DELETE.0, FILE_FLAG_OPEN_REPARSE_POINT.0))
        .map(into_text)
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
        .open(exact_path(path))
        .is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

/// Whether `path` is `root` or inside it, as the file system resolves them: `..`, a verbatim or 8.3 spelling and
/// a junction to the same folder are recognized. `resolved` is `path` canonicalized when that was possible, given
/// by a caller that checks one path against many roots so it is resolved once. A path that isn't there can't be
/// resolved, so both are then compared as written, part by part, with `.` and `..` taken out and the case of ASCII
/// letters ignored.
fn under(path: &Path, root: &Path, resolved: Option<&Path>) -> bool {
    match (resolved, std::fs::canonicalize(exact_path(root))) {
        (Some(path), Ok(root)) => within(&folded(path), &folded(&root)),
        _ => within(&folded(path), &folded(root)),
    }
}

/// `path`'s parts, with `.` dropped and `..` taking back the part before it (at a root, it stays there).
fn folded(path: &Path) -> Vec<Component<'_>> {
    let mut parts: Vec<Component<'_>> = Vec::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(parts.last(), Some(Component::Normal(_))) => {
                parts.pop();
            }
            Component::ParentDir if matches!(parts.last(), Some(Component::Prefix(_) | Component::RootDir)) => {}
            _ => parts.push(part),
        }
    }
    parts
}

/// Whether `path` starts with `root`, part by part, with the case of ASCII letters ignored.
fn within(path: &[Component<'_>], root: &[Component<'_>]) -> bool {
    root.len() <= path.len()
        && root
            .iter()
            .zip(path)
            .all(|(part, own)| own.as_os_str().eq_ignore_ascii_case(part.as_os_str()))
}

#[cfg(test)]
mod tests {
    use super::{Error, goes, without_marks};
    use glint_model::paths::into_text;
    use std::path::{Path, PathBuf};

    /// `under` as the queue calls it: the path resolved once, the root per call.
    fn under(path: &Path, root: &Path) -> bool {
        super::under(path, root, std::fs::canonicalize(path).ok().as_deref())
    }

    /// Bug: the file with the marks of a folder's items, selected along with them, went over the one there and took the labels
    /// of what was there.
    #[test]
    fn the_file_with_the_marks_of_other_items_doesnt_go_with_them() {
        let dir = crate::testing::Scratch::new("without-marks");
        let [a, b] = ["a", "b"].map(|name| dir.path().join(name));
        for folder in [&a, &b] {
            std::fs::create_dir(folder).unwrap();
            std::fs::write(folder.join(".glint-marks"), "").unwrap();
        }
        let (marks, note) = (a.join(".glint-marks"), a.join("note.txt"));
        let left = without_marks(vec![marks.clone(), note.clone(), b.join(".Glint-Marks")]);
        assert_eq!(left, [note, b.join(".Glint-Marks")]);
        assert_eq!(without_marks(vec![marks.clone()]), [marks]);
    }

    #[test]
    fn a_folder_is_inside_another_whatever_the_case() {
        assert!(under(Path::new(r"c:\data\sub"), Path::new(r"C:\Data")));
        assert!(under(Path::new(r"C:\DATA"), Path::new(r"c:\data")));
        assert!(!under(Path::new(r"C:\data2"), Path::new(r"C:\data")));
        assert!(!under(Path::new(r"C:\other"), Path::new(r"C:\data")));
    }

    /// The same folder, reached through `..`, a verbatim path or a junction, is inside itself.
    #[test]
    fn a_folder_is_inside_another_however_the_file_system_spells_it() {
        let dir = std::env::temp_dir().join(format!("glint-under-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (data, other) = (dir.join("data"), dir.join("other"));
        std::fs::create_dir_all(data.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        assert!(under(&other.join("..").join("data").join("sub"), &data));
        assert!(under(&data.join(".").join("sub"), &data));
        let verbatim = PathBuf::from(format!(r"\\?\{}", into_text(data.join("sub"))));
        assert!(under(&verbatim, &data));
        let link = dir.join("link");
        // A junction needs no rights of its own, where a symbolic link does.
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(&link)
            .arg(&data)
            .output()
            .is_ok_and(|out| out.status.success());
        assert!(made, "the junction couldn't be made");
        assert!(under(&link.join("sub"), &data));
        // Bug: an empty folder that was moved to where it is, by another path there, was removed.
        let sub = [data.join("sub")];
        let refused = [goes(&sub, &link), goes(&sub, &data), goes(&sub, &link.join("sub"))];
        let (into_other, into_parent) = (goes(&sub, &other).is_ok(), goes(&sub, &dir).is_ok());
        std::fs::remove_dir(&link).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            matches!(&refused, [Err(Error::InPlace(a)), Err(Error::InPlace(b)), Err(Error::IntoItself(_))] if a == "sub" && b == "sub"),
            "{refused:?}"
        );
        assert!(into_other && into_parent);
    }
}
