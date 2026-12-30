//! Previous versions (time travel): a file or folder as it was in each of Windows' shadow copies (System
//! Restore's restore points and backups' snapshots: shadow.rs in the index crate), to open, compare with
//! now and restore. The copies come from the instant search service (with VSS's own times), or VSS
//! itself when Glint runs as an administrator, or else are found by name. A copy is read-only; restoring
//! copies out of it, and an item it replaces goes to the Recycle Bin once the copy beside it is whole.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{said, shell};
use glint_index::shadow::{DEVICES, Snapshot};
use glint_model::cut::after_prefix;
use glint_model::english;
use glint_model::entries::attr::REPARSE_POINT;
use glint_model::paths::into_text;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// One copy of an item in a Volume Shadow Copy.
#[derive(Clone, Debug)]
pub struct Version {
    /// The item's path in the copy.
    pub path: String,
    /// The copy's top, to open the whole drive as it was.
    pub root: String,
    /// When the copy was taken (Unix ms).
    pub created: i64,
    /// `created` is VSS's own time, not the copy's newest entry.
    pub exact: bool,
    /// Whether the item is a folder.
    pub dir: bool,
    /// The item's size in bytes, in the copy.
    pub size: u64,
    /// The item's last write time in the copy, in ms since 1970.
    pub modified: i64,
    /// The item is gone now.
    pub gone: bool,
}

/// Why previous versions couldn't be listed, or one couldn't be restored or copied to open.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The path isn't on a drive of this PC.
    #[error("{}", said(english!("Previous versions are for what's on this PC's drives."), &[]))]
    NotOnADrive,
    /// The path isn't inside a shadow copy.
    #[error("{}", said(english!("That isn't a previous version."), &[]))]
    NotAVersion,
    /// The path has no file name.
    #[error("{}", said(english!("It has no file name"), &[]))]
    NoName,
    /// The old file couldn't be put back. What's there now is as it was.
    #[error("{}", said(english!("Couldn't restore it: {error}"), &[("error", &.0.to_string())]))]
    Restore(io::Error),
    /// What's there now stayed, as a question in Windows' dialog was declined, so the old file wasn't put in its place.
    #[error("{}", said(english!("What's there now didn't go to the Recycle Bin"), &[]))]
    Kept,
    /// The old file couldn't be copied out of the shadow copy.
    #[error("{}", said(english!("Couldn't copy it out: {error}"), &[("error", &.0.to_string())]))]
    CopyOut(io::Error),
    /// A path couldn't be resolved or used.
    #[error(transparent)]
    Fsx(#[from] crate::fsx::Error),
    /// The item to replace couldn't go to the Recycle Bin.
    #[error(transparent)]
    Recycle(#[from] shell::Error),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What follows `DEVICES` (in any case) in `path`; None when it doesn't start so.
fn after_devices(path: &str) -> Option<&str> {
    after_prefix(path, DEVICES)
}

/// Whether a path is in a shadow copy (`HarddiskVolumeShadowCopyN`, below `DEVICES`).
#[must_use]
pub fn is_shadow(path: &str) -> bool {
    after_devices(path).is_some_and(|rest| after_prefix(rest, SHADOW_COPY).is_some())
}

/// The start of a shadow copy's device name.
const SHADOW_COPY: &str = "HarddiskVolumeShadowCopy";

/// A copy's top itself, with or without its closing backslash.
#[must_use]
pub fn is_shadow_root(path: &str) -> bool {
    is_shadow(path) && after_devices(path).is_some_and(|rest| !rest.trim_end_matches('\\').contains('\\'))
}

/// Every shadow copy: the service's answer (exact times), VSS's (as an administrator, within `VSS_WAIT`, one listing
/// at a time), or found by name.
#[must_use]
pub fn snapshots() -> Vec<Snapshot> {
    if let Ok(all) = glint_index::client::snapshots() {
        return all;
    }
    if let Some(all) = within(VSS_WAIT, &VSS_BUSY, glint_index::shadow::list) {
        return all;
    }
    glint_index::shadow::probe()
}

/// Whether a VSS listing is under way. While one is, the copies are found by name: a listing that never answers
/// would otherwise be joined by another at every later ask, each stuck on a thread of its own.
static VSS_BUSY: AtomicBool = AtomicBool::new(false);

/// How long VSS may take to list the copies before they are found by name instead: as long as the app waits for the
/// service's answer. VSS may have to start first; one that never answers would otherwise keep the asking thread, and
/// every folder whose history button waits on that drive's list, for good.
const VSS_WAIT: Duration = Duration::from_secs(30);

/// `list`'s copies, asked on a thread of its own and given up on after `wait` (the thread is left to finish by
/// itself); None when it fails or takes longer, and at once while an earlier list under the same `busy` is under way.
fn within<E: Send + 'static>(
    wait: Duration,
    busy: &'static AtomicBool,
    list: impl FnOnce() -> Result<Vec<Snapshot>, E> + Send + 'static,
) -> Option<Vec<Snapshot>> {
    if busy.swap(true, Ordering::AcqRel) {
        return None;
    }
    let ended = Ended(busy);
    let (send, answer) = mpsc::channel();
    crate::named_thread("shadow copies", move || {
        let all = {
            let _ended = ended;
            list()
        };
        drop(send.send(all));
    });
    answer.recv_timeout(wait).ok()?.ok()
}

/// Clears its flag when dropped: when the list ends, returning or panicking.
struct Ended(&'static AtomicBool);

impl Drop for Ended {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A file or folder in each shadow copy that has it, newest first: a file only where it differs from
/// the copy after it (and from now), a folder in every copy.
///
/// # Errors
///
/// When `path` can't be resolved, isn't on a drive that has shadow copies, or the task fails.
pub async fn previous_versions(path: String) -> Result<Vec<Version>, Error> {
    spawn_blocking(move || {
        let path = crate::fsx::normalize_exact(&path)?;
        // Of a mapped drive, the versions are on the server's own disks.
        if crate::fsx::on_other_computer(&path) {
            return Err(Error::NotOnADrive);
        }
        let (drive, rest) = path
            .split_at_checked(2)
            .filter(|(drive, _)| drive.ends_with(':'))
            .ok_or(Error::NotOnADrive)?;
        let (drive, rest) = (drive.to_ascii_uppercase(), rest.trim_start_matches('\\'));
        let now = crate::fsx::stat(Path::new(&path));
        let mut out: Vec<Version> = Vec::new();
        for snapshot in snapshots().into_iter().filter(|s| s.drive.eq_ignore_ascii_case(&drive)) {
            let at = format!("{}{rest}", snapshot.root);
            let Some(then) = crate::fsx::stat(Path::new(&at)) else {
                continue;
            };
            if !then.dir {
                let same_as_now = now
                    .as_ref()
                    .is_some_and(|n| !n.dir && n.size == then.size && n.modified == then.modified);
                let same_as_newer = out
                    .last()
                    .is_some_and(|v| v.size == then.size && v.modified == then.modified);
                if same_as_now || same_as_newer {
                    continue;
                }
            }
            out.push(Version {
                path: at.trim_end_matches('\\').to_string(),
                root: snapshot.root,
                created: snapshot.created,
                exact: snapshot.exact,
                dir: then.dir,
                size: then.size,
                modified: then.modified,
                gone: now.is_none(),
            });
        }
        Ok(out)
    })
    .await?
}

/// Where a version goes when it is restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restore {
    /// Beside what's there, under the next free name.
    Beside,
    /// In the place of what's there, which goes to the Recycle Bin once the version is copied out.
    Replace,
}

/// Where a restored version went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Restored {
    /// The version's path.
    pub at: PathBuf,
    /// It has the name it was asked for, as nothing was there or what was there is gone.
    pub own_name: bool,
    /// Where what was in its place is in the Recycle Bin. `None` when nothing was there, or when Windows deleted it for
    /// good, as on a drive with no Recycle Bin.
    pub recycled: Option<PathBuf>,
}

/// Copies an item out of a shadow copy to `to`, beside what's there or in its place (see [`Restore`]).
///
/// # Errors
///
/// When the item isn't a shadow copy's ([`Error::NotAVersion`]), `to` can't be made absolute, the copy fails, or
/// what's there doesn't go to the Recycle Bin. A failed Replace leaves what's there as it was.
pub async fn restore_version(
    window: crate::host::Window,
    from: PathBuf,
    to: PathBuf,
    how: Restore,
) -> Result<Restored, Error> {
    // Only the shadow copy's device and folder are read as text.
    if !is_shadow(&into_text(&from)) {
        return Err(Error::NotAVersion);
    }
    let owner = shell::owner(&window);
    spawn_blocking(move || restore(&from, &to, how, |target| shell::recycle(owner, vec![target]))).await?
}

/// [`restore_version`] once `from` is known to be a version, with `recycle` moving an item to the Recycle Bin.
///
/// # Errors
///
/// As [`restore_version`], but for [`Error::NotAVersion`].
fn restore(
    from: &Path,
    to: &Path,
    how: Restore,
    recycle: impl FnOnce(PathBuf) -> Result<shell::Performed, shell::Error>,
) -> Result<Restored, Error> {
    let target = std::path::absolute(to)?;
    let taken = std::fs::symlink_metadata(&target).is_ok();
    if taken && how == Restore::Replace {
        return match swap_in(from, &target, recycle) {
            Ok(restored) => Ok(restored),
            Err(Swap::Copy(error)) => Err(Error::Restore(error)),
            Err(Swap::Recycle(error)) => Err(Error::Recycle(error)),
            Err(Swap::Kept) => Err(Error::Kept),
        };
    }
    if taken {
        let at = copy_own(from, &target, 1).map_err(Error::Restore)?;
        return Ok(Restored {
            own_name: false,
            at,
            recycled: None,
        });
    }
    // Nothing is there now, but something may be made there while the copy runs: the version is copied
    // under a name of its own first, and takes the name only once it is whole.
    let beside = copy_own(from, &target, 2).map_err(Error::Restore)?;
    match glint_win::files::move_no_replace(&beside, &target) {
        Ok(()) => Ok(Restored {
            own_name: true,
            at: target,
            recycled: None,
        }),
        Err(error) => {
            crate::crash::note(format_args!(
                "a restored version stays at {}, as {} couldn't take it: {error}",
                beside.display(),
                target.display()
            ));
            Ok(Restored {
                own_name: false,
                at: beside,
                recycled: None,
            })
        }
    }
}

/// Why [`swap_in`] left the item it was to replace as it was.
#[derive(Debug)]
enum Swap {
    /// The copy failed.
    Copy(io::Error),
    /// The item couldn't go to the Recycle Bin.
    Recycle(shell::Error),
    /// The item stayed where it is, as a question in Windows' dialog was declined.
    Kept,
}

/// Copies `from` into the place of the item at `target`. It is copied beside the item under the next free name first,
/// then the item goes to the Recycle Bin by `recycle`, and the copy takes its name. The copy stays beside it when
/// another item took the name meanwhile.
///
/// # Errors
///
/// When the copy fails or the item stays where it is. The item is then as it was, and the copy removed.
fn swap_in(
    from: &Path,
    target: &Path,
    recycle: impl FnOnce(PathBuf) -> Result<shell::Performed, shell::Error>,
) -> Result<Restored, Swap> {
    let beside = copy_own(from, target, 1).map_err(Swap::Copy)?;
    // A preview handler may hold the item open. The window's previews know a path as text.
    let _freed = crate::host::previews::release(&[into_text(target)]);
    let _unwatched = crate::watch::let_go_below(&[into_text(target)]);
    let performed = match recycle(target.to_path_buf()) {
        Ok(performed) => performed,
        Err(error) => {
            discard(&beside);
            return Err(Swap::Recycle(error));
        }
    };
    // Windows says where the item went, or nothing when it deleted it for good (a drive with no Recycle Bin) or
    // skipped it, which only the item still there tells apart.
    let recycled = performed.items.into_iter().find_map(|done| done.to);
    if recycled.is_none() && std::fs::symlink_metadata(target).is_ok() {
        discard(&beside);
        return Err(Swap::Kept);
    }
    match glint_win::files::move_no_replace(&beside, target) {
        Ok(()) => Ok(Restored {
            at: target.to_path_buf(),
            own_name: true,
            recycled,
        }),
        Err(error) => {
            crate::crash::note(format_args!(
                "a restored version stays at {}, as {} couldn't take it: {error}",
                beside.display(),
                target.display()
            ));
            Ok(Restored {
                at: beside,
                own_name: false,
                recycled,
            })
        }
    }
}

/// Makes a name of its own for a copy of a folder (`dir`) or a file beside `target` - `target` itself from
/// `first` on - and returns it. The name is made, not just found free, so nothing else can take it before
/// the copy starts.
///
/// # Errors
///
/// When the name can't be made, or every numbered name is taken.
fn make_name(target: &Path, dir: bool, first: u32) -> io::Result<PathBuf> {
    let (Some(parent), Some(name)) = (target.parent(), target.file_name()) else {
        return Err(io::ErrorKind::InvalidInput.into());
    };
    std::fs::create_dir_all(parent)?;
    let item = if dir {
        crate::fsx::NewItem::Folder
    } else {
        crate::fsx::NewItem::File
    };
    for n in first..10_000 {
        let candidate = parent.join(crate::fsx::numbered(name, item, n));
        let made = if dir {
            std::fs::create_dir(&candidate)
        } else {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&candidate)
                .map(drop)
        };
        match made {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Copies `from` to a name of its own made beside `target` (see [`make_name`]), and returns where it went. A
/// copy that fails is removed, so no part of it is left looking whole.
///
/// # Errors
///
/// When the source can't be read or the copy can't be made.
fn copy_own(from: &Path, target: &Path, first: u32) -> io::Result<PathBuf> {
    let dir = std::fs::metadata(from)?.is_dir();
    let at = make_name(target, dir, first)?;
    if let Err(error) = copy_tree(from, &at) {
        discard(&at);
        return Err(error);
    }
    Ok(at)
}

/// Removes what a failed restore copied, so that no part of a version is left looking whole. What can't be removed
/// is noted, as the restore's own failure is what the person is told.
fn discard(path: &Path) {
    let removed = match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => {
            // A file copied out of a shadow copy keeps its read-only attribute, which DeleteFile refuses.
            crate::queue::clear_read_only(path);
            std::fs::remove_file(path)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    };
    if let Err(error) = removed {
        crate::crash::note(format_args!(
            "couldn't remove the part of a version copied to {}: {error}",
            path.display()
        ));
    }
}

/// A file from a shadow copy, copied to a temp folder (read-only) for its app to open: apps can't open
/// it where it is.
///
/// # Errors
///
/// When `path` isn't in a shadow copy ([`Error::NotAVersion`]) or has no name, or the copy can't be made.
pub async fn version_copy(path: PathBuf) -> Result<String, Error> {
    spawn_blocking(move || {
        // Only the shadow copy's device and folder are read as text.
        let text = into_text(&path);
        if !is_shadow(&text) {
            return Err(Error::NotAVersion);
        }
        let source = &path;
        let copy = staged(&text, source)?;
        if let Some(dir) = copy.parent() {
            std::fs::create_dir_all(dir)?;
        }
        if std::fs::symlink_metadata(&copy).is_ok() {
            crate::queue::clear_read_only(&copy);
        }
        std::fs::copy(source, &copy).map_err(Error::CopyOut)?;
        if let Ok(meta) = std::fs::metadata(&copy) {
            let mut permissions = meta.permissions();
            permissions.set_readonly(true);
            if let Err(error) = std::fs::set_permissions(&copy, permissions) {
                crate::crash::note(format_args!("couldn't make {} read-only: {error}", copy.display()));
            }
        }
        // The window opens the copy by its path as text.
        Ok(into_text(copy))
    })
    .await?
}

/// The copy's own folder name (`HarddiskVolumeShadowCopy3`), so versions of one file from two copies
/// don't meet.
fn stamp(path: &str) -> String {
    after_devices(path)
        .and_then(|rest| rest.split('\\').next())
        .unwrap_or("copy")
        .to_string()
}

/// A digest of a path's own units, for a folder name: two paths that differ only where text can't show it
/// (an unpaired surrogate) still differ.
fn digest(path: &Path) -> String {
    use std::os::windows::ffi::OsStrExt;
    let mut hasher = blake3::Hasher::new();
    for unit in path.as_os_str().encode_wide() {
        hasher.update(&unit.to_le_bytes());
    }
    hasher.finalize().to_hex().chars().take(16).collect()
}

/// The folder in the temp folder that versions are copied to.
pub(crate) const COPIES: &str = "Previous versions";

/// Where a version is copied to be read: under the temp folder, in a folder of its own per shadow copy and
/// item, so two files of one name in different folders never share a staged copy.
///
/// # Errors
///
/// [`Error::NoName`] when `path` has no file name.
fn staged(text: &str, path: &Path) -> Result<PathBuf, Error> {
    let name = path.file_name().ok_or(Error::NoName)?;
    Ok(crate::host::PathResolver
        .temp_dir()
        .join(COPIES)
        .join(format!("{}-{}", stamp(text), digest(path)))
        .join(name))
}

/// Copy (paste, drag, the other pane) out of a shadow copy: each of `copies` to the path it goes with, or under the next
/// free name when that is taken. An item without a name goes with none.
///
/// # Errors
///
/// When an item has no name or can't be copied. What was copied before that is kept in the error
/// ([`shell::Error::Incomplete`]).
pub fn copy_out<'a>(
    copies: impl IntoIterator<Item = (&'a Path, Option<PathBuf>)>,
) -> Result<shell::Performed, shell::Error> {
    let mut items = Vec::new();
    for (source, target) in copies {
        let Some(target) = target else {
            let error = shell::Error::NoName(source.display().to_string());
            return Err(shell::Error::incomplete(items, error));
        };
        // Under the next free name, made before the copy so nothing else can take it; a copy that fails
        // is removed rather than left part done.
        match copy_own(source, &target, 1) {
            Ok(target) => items.push(shell::Done {
                from: source.to_path_buf(),
                to: Some(target),
            }),
            Err(error) => {
                let name = target.file_name().unwrap_or_default().display().to_string();
                let error = shell::Error::CopyOut { name, error };
                return Err(shell::Error::incomplete(items, error));
            }
        }
    }
    Ok(shell::Performed {
        completed: true,
        cancelled: false,
        items,
        uncarried: Vec::new(),
    })
}

/// Compare panes' Sync out of a shadow copy: each item into its folder as its name, replacing (what's
/// replaced goes to the Recycle Bin once the item is copied out).
///
/// # Errors
///
/// When the old file can't be recycled, the folder can't be made, or the copy fails. What was copied
/// before that is kept in the error ([`shell::Error::Incomplete`]).
pub fn copy_into(items: &[shell::Back]) -> Result<shell::Performed, shell::Error> {
    copy_into_with(items, |target| shell::recycle(0, vec![target]))
}

/// [`copy_into`], with `recycle` moving an item to the Recycle Bin.
///
/// # Errors
///
/// As [`copy_into`].
fn copy_into_with(
    items: &[shell::Back],
    mut recycle: impl FnMut(PathBuf) -> Result<shell::Performed, shell::Error>,
) -> Result<shell::Performed, shell::Error> {
    let mut done = Vec::new();
    for item in items {
        let target = item.folder.join(&item.name);
        let copy_out = |error| shell::Error::CopyOut {
            name: item.name.display().to_string(),
            error,
        };
        let at = if std::fs::symlink_metadata(&target).is_ok() {
            match swap_in(&item.path, &target, &mut recycle) {
                Ok(restored) => restored.at,
                Err(Swap::Copy(error)) => return Err(shell::Error::incomplete(done, copy_out(error))),
                Err(Swap::Recycle(error)) => return Err(shell::Error::incomplete(done, error)),
                // What was done before stays done, as when Windows' own copy is cancelled.
                Err(Swap::Kept) => {
                    return Ok(shell::Performed {
                        completed: false,
                        cancelled: false,
                        items: done,
                        uncarried: Vec::new(),
                    });
                }
            }
        } else {
            if let Err(error) = std::fs::create_dir_all(&item.folder) {
                return Err(shell::Error::incomplete(done, error.into()));
            }
            if let Err(error) = copy_tree(&item.path, &target) {
                discard(&target);
                return Err(shell::Error::incomplete(done, copy_out(error)));
            }
            target
        };
        done.push(shell::Done {
            from: item.path.clone(),
            to: Some(at),
        });
    }
    Ok(shell::Performed {
        completed: true,
        cancelled: false,
        items: done,
        uncarried: Vec::new(),
    })
}

/// A file, or a folder and all in it, copied (`CopyFileEx` keeps dates and attributes).
///
/// A junction or link inside the folder is left out rather than followed: it may lead anywhere, even back
/// into the folder, so following it would copy the same tree again at every level until the path ran out.
/// The folder given itself is copied as it resolves, as the person asked for it.
///
/// # Errors
///
/// When something can't be read, made or copied.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if !std::fs::metadata(from)?.is_dir() {
        return std::fs::copy(from, to).map(drop);
    }
    std::fs::create_dir_all(to)?;
    // The folders still to copy and where each goes: a deep tree must not run the thread's stack out.
    let mut pending = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((from, to)) = pending.pop() {
        for item in crate::fsx::read_dir(&from)? {
            // A cloud file's placeholder has no reparse point here, so what has one is a link.
            if item.attrs & REPARSE_POINT != 0 {
                continue;
            }
            let source = from.join(&item.name);
            let target = to.join(&item.name);
            if item.dir {
                std::fs::create_dir_all(&target)?;
                pending.push((source, target));
            } else {
                std::fs::copy(source, &target)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A list that takes longer than the wait is given up on at the wait, not when it ends; one that fails gives none.
    #[test]
    fn a_list_that_takes_too_long_is_given_up_on() {
        // Statics, as `within` takes a flag that its thread can hold past the wait.
        static SLOW: AtomicBool = AtomicBool::new(false);
        static QUICK: AtomicBool = AtomicBool::new(false);
        let started = Instant::now();
        let slow = within(Duration::from_millis(100), &SLOW, || {
            std::thread::sleep(Duration::from_secs(20));
            Ok::<_, ()>(Vec::new())
        });
        assert_eq!(slow, None);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        let copy = Snapshot {
            root: r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\".into(),
            drive: "C:".into(),
            created: 1,
            exact: true,
        };
        let one = copy.clone();
        assert_eq!(
            within(Duration::from_secs(30), &QUICK, move || Ok::<_, ()>(vec![one])),
            Some(vec![copy])
        );
        assert_eq!(
            within(Duration::from_secs(30), &QUICK, || Err::<Vec<Snapshot>, _>(())),
            None
        );
    }

    /// While a list is under way no other is started beside it (one stuck would leave a thread per ask): the other is
    /// given up on at once. One asked after it ends is started, also after a list that panicked.
    #[test]
    fn a_list_under_way_isnt_joined_by_another() {
        // Static, as `within` takes a flag that its thread can hold past the wait.
        static BUSY: AtomicBool = AtomicBool::new(false);
        let ended = || {
            let until = Instant::now() + Duration::from_secs(30);
            while BUSY.load(Ordering::Acquire) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let (release, held) = mpsc::channel::<()>();
        let stuck = move || held.recv().map(|()| Vec::new());
        assert_eq!(within(Duration::from_millis(50), &BUSY, stuck), None);
        let started = Instant::now();
        let beside = within(Duration::from_secs(30), &BUSY, || Ok::<_, ()>(Vec::new()));
        assert_eq!(beside, None);
        assert!(started.elapsed() < Duration::from_secs(10), "{:?}", started.elapsed());
        release.send(()).unwrap();
        ended();
        let panicked = within(Duration::from_secs(30), &BUSY, || -> Result<Vec<Snapshot>, ()> {
            panic!("this list fails")
        });
        assert_eq!(panicked, None);
        ended();
        assert_eq!(
            within(Duration::from_secs(30), &BUSY, || Ok::<_, ()>(Vec::new())),
            Some(Vec::new())
        );
    }

    #[test]
    fn knows_shadow_paths() {
        assert!(is_shadow(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\Users\me"));
        assert!(is_shadow(r"\\?\globalroot\device\harddiskvolumeshadowcopy12\"));
        assert!(!is_shadow(r"\\?\GLOBALROOT\Device\HarddiskVolume3\Users"));
        assert!(!is_shadow(r"C:\Users"));
        assert!(is_shadow_root(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\"));
        assert!(is_shadow_root(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3"));
        assert!(!is_shadow_root(
            r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\Users"
        ));
        assert_eq!(
            stamp(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\Users\a.txt"),
            "HarddiskVolumeShadowCopy3"
        );
    }

    /// #12: a path whose 22nd byte falls inside a character (公 is bytes 20..23 here) isn't a shadow copy, and
    /// asking doesn't panic; nor does a path that ends inside the device prefix's length.
    #[test]
    fn paths_with_wide_characters_where_the_prefix_ends() {
        for path in [
            r"\\192.168.1.6\share\公司相关",
            r"\\192.168.1.6\share\公",
            r"D:\公司相关公司相关公司相关",
            r"\\?\GLOBALROOT\Device\Harddisk公",
            r"\\?\GLOBALROOT\Device\公司",
            "é",
        ] {
            assert!(!is_shadow(path), "{path}");
            assert!(!is_shadow_root(path), "{path}");
        }
        assert_eq!(stamp(r"\\192.168.1.6\share\公司相关"), "copy");
        assert!(is_shadow(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\公司相关"));
        assert_eq!(
            crate::fsx::normalize(r"\\192.168.1.6\share\公司相关\").unwrap(),
            r"\\192.168.1.6\share\公司相关"
        );
    }

    #[test]
    fn says_why_an_item_cannot_be_copied() {
        let open = |path: &str| crate::host::async_runtime::block_on(version_copy(path.into())).unwrap_err();
        assert!(matches!(open(r"C:\Users\a.txt"), Error::NotAVersion));
        let no_name = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\..";
        assert!(matches!(open(no_name), Error::NoName));

        // Neither item can be copied, so the folder isn't made.
        let dir = std::env::temp_dir().join(format!("glint-versions-none-{}", std::process::id()));
        let unnamed = copy_out([(Path::new(no_name), None)]).unwrap_err();
        assert!(matches!(&unnamed, shell::Error::NoName(name) if name == no_name));
        let missing = dir.join("missing.txt");
        let missing = copy_out([(missing.as_path(), Some(missing.clone()))]).unwrap_err();
        assert!(
            matches!(&missing, shell::Error::CopyOut { name, .. } if name == "missing.txt"),
            "{missing}"
        );
        assert!(!dir.exists());
    }

    #[test]
    fn restores_a_folder_with_all_in_it() {
        let dir = std::env::temp_dir().join(format!("glint-versions-{}", std::process::id()));
        let from = dir.join("from");
        std::fs::create_dir_all(from.join("inner")).unwrap();
        std::fs::write(from.join("a.txt"), "a").unwrap();
        std::fs::write(from.join("inner").join("b.txt"), "b").unwrap();
        copy_tree(&from, &dir.join("to")).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.join("to").join("inner").join("b.txt")).unwrap(),
            "b"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Makes a directory junction at `link` to `target` (`mklink /J`, which needs no administrator rights).
    fn junction(link: &Path, target: &Path) {
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "mklink /J: {}",
            String::from_utf8_lossy(&made.stderr)
        );
    }

    /// A junction inside the copied folder is left out, not entered: entering it would copy another tree,
    /// and a junction that loops back would copy the folder again at every level.
    #[test]
    fn a_junction_in_a_copied_folder_is_not_followed() {
        let dir = scratch("junction");
        let outside = dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("big.txt"), "x").unwrap();
        let from = dir.join("from");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a.txt"), "a").unwrap();
        junction(&from.join("link"), &outside);
        let to = dir.join("to");
        copy_tree(&from, &to).unwrap();
        assert_eq!(names(&to), ["a.txt"]);
        let _ = std::fs::remove_dir(from.join("link"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two files of one name in different folders of one shadow copy are staged apart, so one preview can't
    /// overwrite the other; the same file is staged in the same place every time.
    #[test]
    fn two_files_of_one_name_in_one_copy_are_staged_apart() {
        let copy = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3";
        let one = PathBuf::from(format!(r"{copy}\a\notes.txt"));
        let two = PathBuf::from(format!(r"{copy}\b\notes.txt"));
        let stage = |path: &Path| staged(&into_text(path), path).unwrap();
        assert_ne!(stage(&one), stage(&two));
        assert_eq!(stage(&one), stage(&one));
        assert_eq!(stage(&one).file_name().unwrap(), "notes.txt");
    }

    /// A copy made under a name of its own never merges into or replaces what is at the name it was beside.
    #[test]
    fn a_copy_under_a_name_of_its_own_never_touches_what_is_there() {
        let dir = scratch("own-name");
        let from = dir.join("then.txt");
        std::fs::write(&from, "then").unwrap();
        let target = dir.join("report.txt");
        std::fs::write(&target, "another").unwrap();
        // As when the name was free at the check but another program took it before the copy.
        let at = copy_own(&from, &target, 2).unwrap();
        assert_eq!(at, dir.join("report (2).txt"));
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "another");
        assert_eq!(std::fs::read_to_string(&at).unwrap(), "then");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy out that fails partway removes what it copied: nothing half done is left at the destination.
    #[test]
    fn a_failed_copy_out_leaves_no_part_of_the_item() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("copy-out-fails");
        let from = dir.join("then");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::write(from.join("a.txt"), "a").unwrap();
        std::fs::write(from.join("b.txt"), "b").unwrap();
        // Held with no sharing, so b.txt can't be read.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(from.join("b.txt"))
            .unwrap();
        let dest = dir.join("dest");
        let error = copy_out([(from.as_path(), Some(dest.join("then")))]).unwrap_err();
        drop(held);
        assert!(matches!(error, shell::Error::CopyOut { .. }), "{error}");
        assert!(!dest.join("then").exists(), "{:?}", names(&dest));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A copy out that fails on a later item keeps the items it copied before: they are on disk, and the
    /// error carries them so the window can show and undo them. What had the name of one is left as it is.
    #[test]
    fn a_copy_out_that_fails_later_keeps_what_it_copied() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("copy-out-kept");
        let one = dir.join("one.txt");
        let two = dir.join("two.txt");
        std::fs::write(&one, "one").unwrap();
        std::fs::write(&two, "two").unwrap();
        // Held with no sharing, so two.txt can't be read.
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&two).unwrap();
        let dest = dir.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("one.txt"), "newer").unwrap();
        let copies = [(&one, "one.txt"), (&two, "two.txt")].map(|(from, name)| (from.as_path(), Some(dest.join(name))));
        let error = copy_out(copies).unwrap_err();
        drop(held);
        let shell::Error::Incomplete { done, error } = &error else {
            panic!("the error keeps what was copied: {error}");
        };
        assert!(matches!(**error, shell::Error::CopyOut { .. }), "{error}");
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].from, one);
        assert_eq!(done[0].to.as_deref(), Some(dest.join("one (2).txt").as_path()));
        assert_eq!(std::fs::read_to_string(dest.join("one (2).txt")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(dest.join("one.txt")).unwrap(), "newer");
        assert!(!dest.join("two.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sync keeps the items it copied before one fails, as the error carries them.
    #[test]
    fn sync_that_fails_later_keeps_what_it_copied() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("sync-kept");
        let then = dir.join("then");
        std::fs::create_dir_all(&then).unwrap();
        std::fs::write(then.join("a.txt"), "then a").unwrap();
        std::fs::write(then.join("b.txt"), "then b").unwrap();
        // Held with no sharing, so b.txt can't be read.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(then.join("b.txt"))
            .unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        let item = |name: &str| shell::Back {
            path: then.join(name),
            folder: now.clone(),
            name: name.into(),
        };
        let mut given = 0;
        let error = copy_into_with(&[item("a.txt"), item("b.txt")], bin_in(&dir.join("bin"), &mut given)).unwrap_err();
        drop(held);
        let shell::Error::Incomplete { done, error } = &error else {
            panic!("the error keeps what was copied: {error}");
        };
        assert!(matches!(**error, shell::Error::CopyOut { .. }), "{error}");
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].from, then.join("a.txt"));
        assert_eq!(done[0].to.as_deref(), Some(now.join("a.txt").as_path()));
        assert_eq!(std::fs::read_to_string(now.join("a.txt")).unwrap(), "then a");
        assert!(!now.join("b.txt").exists());
        assert_eq!(given, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder of its own for one test, empty.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-versions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A Recycle Bin in `bin` that moves an item there, as Windows' does, and counts the items it was given.
    fn bin_in(bin: &Path, given: &mut usize) -> impl FnMut(PathBuf) -> Result<shell::Performed, shell::Error> {
        move |target| {
            *given += 1;
            std::fs::create_dir_all(bin).unwrap();
            let to = bin.join(target.file_name().unwrap());
            std::fs::rename(&target, &to).unwrap();
            Ok(shell::Performed {
                completed: true,
                cancelled: false,
                items: vec![shell::Done {
                    from: target,
                    to: Some(to),
                }],
                uncarried: Vec::new(),
            })
        }
    }

    /// A Recycle Bin that mustn't be asked.
    fn no_bin() -> impl FnOnce(PathBuf) -> Result<shell::Performed, shell::Error> {
        |target| panic!("{} went to the Recycle Bin", target.display())
    }

    /// The names in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|item| item.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Replace copies the version out before what's there goes to the Recycle Bin, so a copy that fails leaves the
    /// file as it was and nothing beside it.
    #[test]
    fn a_replace_whose_copy_fails_leaves_what_is_there() {
        let dir = scratch("copy-fails");
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        let target = now.join("report.txt");
        std::fs::write(&target, "now").unwrap();
        let mut given = 0;
        let restored = restore(
            &dir.join("then").join("report.txt"),
            &target,
            Restore::Replace,
            bin_in(&dir.join("bin"), &mut given),
        );
        assert!(matches!(restored, Err(Error::Restore(_))), "{restored:?}");
        assert_eq!(given, 0);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "now");
        assert_eq!(names(&now), ["report.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder whose copy fails partway leaves no part of it beside what's there.
    #[test]
    fn a_replace_that_fails_partway_leaves_no_part_behind() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = scratch("partway");
        let then = dir.join("then").join("album");
        std::fs::create_dir_all(&then).unwrap();
        std::fs::write(then.join("a.txt"), "a").unwrap();
        std::fs::write(then.join("b.txt"), "b").unwrap();
        // Held with no sharing, so b.txt can't be read. a.txt is copied first, as a folder lists its names in order.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(then.join("b.txt"))
            .unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(now.join("album")).unwrap();
        std::fs::write(now.join("album").join("mine.txt"), "mine").unwrap();
        let mut given = 0;
        let restored = restore(
            &then,
            &now.join("album"),
            Restore::Replace,
            bin_in(&dir.join("bin"), &mut given),
        );
        drop(held);
        assert!(matches!(restored, Err(Error::Restore(_))), "{restored:?}");
        assert_eq!(given, 0);
        assert_eq!(names(&now), ["album"]);
        assert_eq!(names(&now.join("album")), ["mine.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What's there that Windows wouldn't recycle, or that stayed as a question was declined, is as it was, and the
    /// version copied beside it is removed.
    #[test]
    fn a_replace_whose_recycle_fails_or_is_declined_leaves_what_is_there() {
        let dir = scratch("recycle-fails");
        let from = dir.join("then.txt");
        std::fs::write(&from, "then").unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        let target = now.join("report.txt");
        std::fs::write(&target, "now").unwrap();

        let refused = restore(&from, &target, Restore::Replace, |_| Err(shell::Error::AccessDenied));
        assert!(
            matches!(refused, Err(Error::Recycle(shell::Error::AccessDenied))),
            "{refused:?}"
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "now");
        assert_eq!(names(&now), ["report.txt"]);

        let declined = restore(&from, &target, Restore::Replace, |_| {
            Ok(shell::Performed {
                completed: false,
                cancelled: false,
                items: Vec::new(),
                uncarried: Vec::new(),
            })
        });
        assert!(matches!(declined, Err(Error::Kept)), "{declined:?}");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "now");
        assert_eq!(names(&now), ["report.txt"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Replace puts the version in the place of what's there, which goes to the Recycle Bin, or is deleted for good
    /// where there is none. When another item takes the name meanwhile, the version stays beside it.
    #[test]
    fn a_replace_puts_the_version_in_place_once_what_is_there_is_gone() {
        let dir = scratch("replace");
        let from = dir.join("then.txt");
        std::fs::write(&from, "then").unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        let target = now.join("report.txt");
        std::fs::write(&target, "now").unwrap();
        let bin = dir.join("bin");
        let mut given = 0;
        let restored = restore(&from, &target, Restore::Replace, bin_in(&bin, &mut given)).unwrap();
        assert_eq!(
            restored,
            Restored {
                at: target.clone(),
                own_name: true,
                recycled: Some(bin.join("report.txt"))
            }
        );
        assert_eq!(given, 1);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "then");
        assert_eq!(std::fs::read_to_string(bin.join("report.txt")).unwrap(), "now");
        assert_eq!(names(&now), ["report.txt"]);

        // Windows reports an item deleted for good with nowhere it went.
        std::fs::write(&target, "now").unwrap();
        let deleted = restore(&from, &target, Restore::Replace, |target| {
            std::fs::remove_file(&target).unwrap();
            Ok(shell::Performed {
                completed: true,
                cancelled: false,
                items: vec![shell::Done { from: target, to: None }],
                uncarried: Vec::new(),
            })
        })
        .unwrap();
        assert_eq!(
            deleted,
            Restored {
                at: target.clone(),
                own_name: true,
                recycled: None
            }
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "then");

        // Another item took the name once what was there went.
        std::fs::write(&target, "now").unwrap();
        let raced = restore(&from, &target, Restore::Replace, |target| {
            let mut given = 0;
            let performed = bin_in(&dir.join("bin 2"), &mut given)(target.clone());
            std::fs::write(&target, "another").unwrap();
            performed
        })
        .unwrap();
        assert_eq!(
            raced,
            Restored {
                at: now.join("report (2).txt"),
                own_name: false,
                recycled: Some(dir.join("bin 2").join("report.txt"))
            }
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "another");
        assert_eq!(std::fs::read_to_string(&raced.at).unwrap(), "then");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Restore a copy goes beside what's there without touching it, and a version of what's gone goes back under its
    /// own name with nothing recycled.
    #[test]
    fn a_copy_goes_beside_and_what_is_gone_goes_back() {
        let dir = scratch("beside");
        let from = dir.join("then.txt");
        std::fs::write(&from, "then").unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        let target = now.join("report.txt");
        std::fs::write(&target, "now").unwrap();
        let beside = restore(&from, &target, Restore::Beside, no_bin()).unwrap();
        assert_eq!(
            beside,
            Restored {
                at: now.join("report (2).txt"),
                own_name: false,
                recycled: None
            }
        );
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "now");
        assert_eq!(std::fs::read_to_string(&beside.at).unwrap(), "then");

        let gone = now.join("gone.txt");
        let back = restore(&from, &gone, Restore::Replace, no_bin()).unwrap();
        assert_eq!(
            back,
            Restored {
                at: gone.clone(),
                own_name: true,
                recycled: None
            }
        );
        assert_eq!(std::fs::read_to_string(&gone).unwrap(), "then");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Compare panes' Sync copies each item out before what it replaces goes, and a declined question ends it with
    /// what was done before kept.
    #[test]
    fn sync_copies_out_before_it_recycles() {
        let dir = scratch("sync");
        let then = dir.join("then");
        std::fs::create_dir_all(&then).unwrap();
        std::fs::write(then.join("a.txt"), "then a").unwrap();
        let now = dir.join("now");
        std::fs::create_dir_all(&now).unwrap();
        std::fs::write(now.join("a.txt"), "now a").unwrap();
        std::fs::write(now.join("b.txt"), "now b").unwrap();
        let item = |name: &str| shell::Back {
            path: then.join(name),
            folder: now.clone(),
            name: name.into(),
        };

        let mut given = 0;
        let failed = copy_into_with(&[item("b.txt")], bin_in(&dir.join("bin"), &mut given)).unwrap_err();
        assert!(
            matches!(&failed, shell::Error::CopyOut { name, .. } if name == "b.txt"),
            "{failed}"
        );
        assert_eq!(given, 0);
        assert_eq!(std::fs::read_to_string(now.join("b.txt")).unwrap(), "now b");

        let mut asked = 0;
        let declined = copy_into_with(&[item("a.txt")], |_| {
            asked += 1;
            Ok(shell::Performed {
                completed: false,
                cancelled: false,
                items: Vec::new(),
                uncarried: Vec::new(),
            })
        })
        .unwrap();
        assert!(!declined.completed);
        assert!(declined.items.is_empty());
        assert_eq!(asked, 1);
        assert_eq!(names(&now), ["a.txt", "b.txt"]);
        assert_eq!(std::fs::read_to_string(now.join("a.txt")).unwrap(), "now a");

        let synced = copy_into_with(&[item("a.txt")], bin_in(&dir.join("bin"), &mut given)).unwrap();
        assert!(synced.completed);
        assert_eq!(synced.items.len(), 1);
        assert_eq!(std::fs::read_to_string(now.join("a.txt")).unwrap(), "then a");
        assert_eq!(std::fs::read_to_string(dir.join("bin").join("a.txt")).unwrap(), "now a");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Why a previous version couldn't be listed, restored or copied out is said in the interface's language;
    /// Windows' words go in as Windows gives them.
    #[test]
    fn why_a_version_was_not_restored_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::NotOnADrive,
                Error::NotAVersion,
                Error::NoName,
                Error::Restore(io::Error::other("Access is denied.")),
                Error::CopyOut(io::Error::other("Access is denied.")),
                Error::Kept,
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[3].contains("Access is denied."), "{}", said[3]);
    }
}
