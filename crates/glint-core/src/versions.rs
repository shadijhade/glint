//! Previous versions (time travel): a file or folder as it was in each of Windows' shadow copies (System
//! Restore's restore points and backups' snapshots: shadow.rs in the index crate), to open, compare with
//! now and restore. The copies come from the instant search service (with VSS's own times), or VSS
//! itself when Glint runs as an administrator, or else are found by name. A copy is read-only; restoring
//! copies out of it, and a replaced item goes to the Recycle Bin first.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{said, shell};
use glint_model::cut::after_prefix;
use glint_model::english;
use glint_model::paths::into_text;
use shadui_index::shadow::{DEVICES, Snapshot};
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
    /// The old file couldn't be put back.
    #[error("{}", said(english!("Couldn't restore it: {error}"), &[("error", &.0.to_string())]))]
    Restore(io::Error),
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
    if let Ok(all) = shadui_index::client::snapshots() {
        return all;
    }
    if let Some(all) = within(VSS_WAIT, &VSS_BUSY, shadui_index::shadow::list) {
        return all;
    }
    shadui_index::shadow::probe()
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
        let path = crate::fsx::normalize(&path)?;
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

/// Copies an item out of a shadow copy to `to`: beside what's there under the next free name, or, with
/// `replace`, in its place (what's there goes to the Recycle Bin first). Where it went.
///
/// # Errors
///
/// When the item isn't a shadow copy's ([`Error::NotAVersion`]), `to` can't be resolved, the old file can't be
/// recycled, or the copy fails.
pub async fn restore_version(
    window: crate::host::Window,
    from: String,
    to: String,
    replace: bool,
) -> Result<String, Error> {
    let owner = shell::owner(&window);
    spawn_blocking(move || {
        if !is_shadow(&from) {
            return Err(Error::NotAVersion);
        }
        let to = crate::fsx::normalize(&to)?;
        let mut target = PathBuf::from(&to);
        if std::fs::symlink_metadata(&target).is_ok() {
            if replace {
                shell::recycle(owner, vec![target.clone()])?;
            } else {
                target = crate::queue::free_name(&target);
            }
        }
        copy_tree(Path::new(&from), &target).map_err(Error::Restore)?;
        // The window gets where it went as text.
        Ok(into_text(target))
    })
    .await?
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
        let name = source.file_name().ok_or(Error::NoName)?;
        let copy = std::env::temp_dir()
            .join("Glint")
            .join("Previous versions")
            .join(stamp(&text))
            .join(name);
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

/// Copy (paste, drag, the other pane) out of a shadow copy: each item into `dest`, under the next free
/// name when the name's taken.
///
/// # Errors
///
/// When a source has no name or can't be copied.
pub fn copy_out(sources: &[PathBuf], dest: &Path) -> Result<shell::Performed, shell::Error> {
    let mut items = Vec::new();
    for source in sources {
        let name = source
            .file_name()
            .ok_or_else(|| shell::Error::NoName(source.display().to_string()))?;
        let mut target = dest.join(name);
        if std::fs::symlink_metadata(&target).is_ok() {
            target = crate::queue::free_name(&target);
        }
        copy_tree(source, &target).map_err(|error| shell::Error::CopyOut {
            name: name.display().to_string(),
            error,
        })?;
        items.push(shell::Done {
            from: source.clone(),
            to: Some(target),
        });
    }
    Ok(shell::Performed {
        completed: true,
        items,
        uncarried: Vec::new(),
    })
}

/// Compare panes' Sync out of a shadow copy: each item into its folder as its name, replacing (what's
/// replaced goes to the Recycle Bin first).
///
/// # Errors
///
/// When the old file can't be recycled, the folder can't be made, or the copy fails.
pub fn copy_into(items: &[shell::Back]) -> Result<shell::Performed, shell::Error> {
    let mut done = Vec::new();
    for item in items {
        let target = item.folder.join(&item.name);
        if std::fs::symlink_metadata(&target).is_ok() {
            shell::recycle(0, vec![target.clone()])?;
        }
        std::fs::create_dir_all(&item.folder)?;
        copy_tree(&item.path, &target).map_err(|error| shell::Error::CopyOut {
            name: item.name.display().to_string(),
            error,
        })?;
        done.push(shell::Done {
            from: item.path.clone(),
            to: Some(target),
        });
    }
    Ok(shell::Performed {
        completed: true,
        items: done,
        uncarried: Vec::new(),
    })
}

/// A file, or a folder and all in it, copied (`CopyFileEx` keeps dates and attributes).
///
/// # Errors
///
/// When something can't be read, made or copied.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    if std::fs::metadata(from)?.is_dir() {
        std::fs::create_dir_all(to)?;
        for item in std::fs::read_dir(from)? {
            let item = item?;
            copy_tree(&item.path(), &to.join(item.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(drop)
    }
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
        let copy = |source: &str| copy_out(&[PathBuf::from(source)], &dir).unwrap_err();
        assert!(matches!(&copy(no_name), shell::Error::NoName(name) if name == no_name));
        let missing = copy(&dir.join("missing.txt").to_string_lossy());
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
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert!(said[3].contains("Access is denied."), "{}", said[3]);
    }
}
