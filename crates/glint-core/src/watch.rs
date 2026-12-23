//! Watches the folders on screen (one per visible pane) so their lists refresh when files change
//! elsewhere, like Explorer.

use crate::fsx::folder_modified;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{Event, Window};
use glint_model::paths::path_key;
use glint_win::text::exact_path;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

/// The folders on screen, by their lowercase paths. `None` for one that has only just come there.
#[derive(Default)]
pub struct FolderWatcher(Arc<Mutex<HashMap<String, Option<Folder>>>>);

/// A folder on screen, as it was when it was last looked at.
struct Folder {
    /// `None` on a USB stick, and when Windows refused.
    watcher: Option<RecommendedWatcher>,
    /// The folder's own date once the watcher was made, or `None` when it couldn't be read.
    modified: Option<SystemTime>,
}

impl std::fmt::Debug for FolderWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderWatcher").finish_non_exhaustive()
    }
}

/// Why a folder can't be watched.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The OS refused to watch the folder.
    #[error(transparent)]
    Watch(#[from] notify::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Watches exactly `paths`: folders no longer listed stop being watched, the rest keep their
/// watcher. Each emits "dir-changed" with its path, at most every 200 ms.
///
/// With `again` each folder gets a new watcher: the one it has can have ended without a word, as its share dropped for
/// a moment or the folder was deleted. A folder whose own date isn't what it was at the last look is told as stale at
/// once. With `again` so is one that had no watcher, as on a USB stick, as long as it can be read.
///
/// Which folders are watched is settled before this returns, so the last call counts. An older one that is still at
/// work on a slow share brings nothing back.
///
/// # Errors
///
/// When a folder can't be watched; the others are still watched.
pub fn watch_dirs(
    window: Window,
    state: &FolderWatcher,
    paths: Vec<String>,
    again: bool,
) -> impl Future<Output = Result<(), Error>> + use<> {
    let on_screen = state.0.clone();
    {
        let wanted: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        let mut on_screen = on_screen.lock().unwrap_or_else(PoisonError::into_inner);
        on_screen.retain(|k, _| wanted.contains(k));
        for key in wanted {
            on_screen.entry(key).or_insert(None);
        }
    }
    async move {
        spawn_blocking(move || {
            let lock = || on_screen.lock().unwrap_or_else(PoisonError::into_inner);
            let mut failed = Ok(());
            for path in paths {
                let key = path_key(&path);
                let last = lock()
                    .get(&key)
                    .and_then(Option::as_ref)
                    .map(|f| (f.watcher.is_some(), f.modified));
                if matches!(last, Some((true, _))) && !again {
                    continue;
                }
                // Not under the lock: a share that doesn't answer can hold this up for half a minute.
                let watcher = (!removable(&path)).then(|| watch(&window, &path)).transpose();
                let watcher = watcher.unwrap_or_else(|e| {
                    failed = Err(e.into());
                    None
                });
                // After the new watcher, so that no change goes unheard between the two.
                let modified = folder_modified(&path).ok();
                if let Some((followed, before)) = last
                    && (before != modified || (again && !followed && modified.is_some()))
                {
                    window.emit(Event::DirStale(path));
                }
                if let Some(folder) = lock().get_mut(&key) {
                    *folder = Some(Folder { watcher, modified });
                }
            }
            failed
        })
        .await?
    }
}

/// A folder on a USB stick or memory card isn't watched: the open handle would keep Windows from
/// ejecting it ("This device is currently in use"). It is read again when someone comes back to the window, F5
/// refreshes it, and Glint's own changes show anyway.
/// Known limit: USB hard drives report as fixed, so they're still watched. Closing the handles on
/// `DBT_DEVICEQUERYREMOVE` would cover them too.
fn removable(path: &str) -> bool {
    use glint_win::volumes::{DriveType, drive_type};
    path.get(..2)
        .filter(|d| d.ends_with(':'))
        .is_some_and(|drive| drive_type(Path::new(&format!("{drive}\\"))) == DriveType::Removable)
}

/// A watcher of `path` that tells `window` when it changes.
///
/// # Errors
///
/// When the watcher can't be made or the folder can't be watched.
fn watch(window: &Window, path: &str) -> notify::Result<RecommendedWatcher> {
    let pending = Arc::new(AtomicBool::new(false));
    let (window, changed) = (window.clone(), path.to_string());
    let folder = PathBuf::from(path);
    let exact = exact_path(&folder).into_owned();
    let root = exact.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // A build writing thousands of files becomes one refresh, not thousands.
        if let Ok(mut ev) = event {
            // Named by the folder's own path, without the prefix it may be watched by.
            for path in &mut ev.paths {
                if let Ok(below) = path.strip_prefix(&root) {
                    *path = folder.join(below);
                }
            }
            crate::timeline::record_notify_event(&ev);
            if !pending.swap(true, Ordering::SeqCst) {
                let (window, path, pending) = (window.clone(), changed.clone(), pending.clone());
                // A timer on core's runtime, not a thread for each 200 ms of a long run of changes.
                crate::host::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    pending.store(false, Ordering::SeqCst);
                    window.emit(Event::DirChanged(path));
                });
            }
        }
    })?;
    watcher.watch(&exact, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::host::async_runtime::block_on;
    use crate::host::{AppHandle, Manager as _};
    use glint_model::paths::into_text;
    use std::sync::mpsc::{Receiver, channel};

    /// A window, and what it is told of its folders.
    fn window() -> (Window, Receiver<(&'static str, String)>) {
        let (tell, told) = channel();
        let app = AppHandle::new(
            move |event| {
                let news = match event {
                    Event::DirChanged(path) => ("changed", path),
                    Event::DirStale(path) => ("stale", path),
                    _ => return,
                };
                // The test may be over.
                let _ = tell.send(news);
            },
            |task| task(),
            |_| {},
        );
        app.manage(FolderWatcher::default());
        (Window::new(app, "main", 0, || 1.0), told)
    }

    /// Watches `folder` and no other. Whether Windows let it.
    fn watch_only(window: &Window, folder: &Path, again: bool) -> bool {
        let paths = vec![into_text(folder)];
        block_on(watch_dirs(window.clone(), &window.state(), paths, again)).is_ok()
    }

    /// Bug: once Windows had stopped telling of the folder on screen, it was never watched again.
    #[test]
    fn a_folder_whose_watcher_ended_is_watched_again_and_what_changed_meanwhile_is_told() {
        let dir = Scratch::new("watch-again");
        let folder = dir.join("shown");
        let name = into_text(&folder);
        std::fs::create_dir(&folder).unwrap();
        let (window, told) = window();
        assert!(watch_only(&window, &folder, false));
        assert!(watch_only(&window, &folder, true));
        assert!(told.try_recv().is_err(), "nothing changed");
        // The watcher ends without a word as its folder goes. A file system's clock can move in steps of 16 ms.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::remove_dir(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        assert!(watch_only(&window, &folder, true));
        assert_eq!(told.try_recv(), Ok(("stale", name.clone())));
        std::fs::write(folder.join("new.txt"), "new").unwrap();
        assert_eq!(told.recv_timeout(Duration::from_secs(10)), Ok(("changed", name)));
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_told_once_and_again_as_soon_as_it_can() {
        let dir = Scratch::new("watch-gone");
        let folder = dir.join("shown");
        let name = into_text(&folder);
        std::fs::create_dir(&folder).unwrap();
        let (window, told) = window();
        assert!(watch_only(&window, &folder, false));
        std::fs::remove_dir(&folder).unwrap();
        assert!(!watch_only(&window, &folder, true));
        assert_eq!(told.try_recv(), Ok(("stale", name.clone())), "it is gone");
        assert!(!watch_only(&window, &folder, true));
        assert!(told.try_recv().is_err(), "it still is");
        std::fs::create_dir(&folder).unwrap();
        assert!(watch_only(&window, &folder, false));
        assert_eq!(told.try_recv(), Ok(("stale", name)), "it is back");
        assert!(watch_only(&window, &folder, true));
        assert!(told.try_recv().is_err(), "it is watched");
    }

    #[test]
    fn a_folder_without_a_watcher_is_told_with_the_same_date_too() {
        let dir = Scratch::new("watch-none");
        let (window, told) = window();
        let state = window.state::<FolderWatcher>();
        // As on a USB stick, where a folder's own date often stays the same whatever is written in it.
        let without_a_watcher = || {
            for folder in state.0.lock().unwrap().values_mut().flatten() {
                folder.watcher = None;
            }
        };
        assert!(watch_only(&window, &dir, false));
        without_a_watcher();
        assert!(watch_only(&window, &dir, false));
        assert!(told.try_recv().is_err(), "nobody came back");
        without_a_watcher();
        assert!(watch_only(&window, &dir, true));
        assert_eq!(told.try_recv(), Ok(("stale", into_text(&*dir))));
    }

    #[test]
    fn a_call_that_ends_after_a_later_one_brings_nothing_back() {
        let dir = Scratch::new("watch-order");
        let [left, shown] = ["left", "shown"].map(|name| dir.join(name));
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&shown).unwrap();
        let (window, _told) = window();
        let state = window.state::<FolderWatcher>();
        let older = watch_dirs(window.clone(), &state, vec![into_text(&left)], false);
        block_on(watch_dirs(window.clone(), &state, vec![into_text(&shown)], false)).unwrap();
        block_on(older).unwrap();
        let on_screen = state.0.lock().unwrap();
        let watched: Vec<_> = on_screen
            .iter()
            .map(|(key, f)| (key.clone(), f.as_ref().is_some_and(|f| f.watcher.is_some())))
            .collect();
        assert_eq!(watched, [(path_key(&into_text(&shown)), true)]);
    }
}
