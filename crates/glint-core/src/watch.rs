//! Watches the folders on screen (one per visible pane) so their lists refresh when files change
//! elsewhere, like Explorer.

use crate::fsx::{folder_modified, on_other_computer};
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

/// The folders on screen, by their lowercase paths.
#[derive(Default)]
pub struct FolderWatcher(Arc<Mutex<HashMap<String, Folder>>>);

/// A folder on screen.
#[derive(Default)]
struct Folder {
    /// How it was at the last look. `None` for one that has only just come there.
    last: Option<Look>,
    /// It is being looked at. On a share that doesn't answer, that takes half a minute.
    looking: bool,
}

/// How a folder was when it was looked at.
struct Look {
    /// `None` on a USB stick, and when the folder couldn't be opened. Windows doesn't say so when it can't tell of a
    /// folder, so a watcher that is there may hear nothing.
    watcher: Option<RecommendedWatcher>,
    /// The folder's own date once the watcher was made, or `None` when it couldn't be read.
    modified: Option<SystemTime>,
}

impl Look {
    /// Whether the folder at `path`, whose own date is `now`, has to be read again. Its date moves as items come and
    /// go in it, not as a file in it is written to: with `again`, one that may have gone unheard is read whatever its
    /// date, as long as it can be.
    fn is_old(&self, path: &str, now: Option<SystemTime>, again: bool) -> bool {
        let unheard = self.watcher.is_none() || on_other_computer(path);
        self.modified != now || (again && unheard && now.is_some())
    }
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
/// once. With `again` so is one that isn't watched, as on a USB stick, and one on another computer.
///
/// Which folders are watched is settled before this returns, so the last call counts. An older one that is still at
/// work on a slow share brings nothing back, and as long as that share stays on screen, no other looks at it meanwhile.
///
/// # Errors
///
/// When a folder can't be watched, unless it couldn't be at the last look either. The others are still watched.
pub fn watch_dirs(
    window: Window,
    state: &FolderWatcher,
    mut paths: Vec<String>,
    again: bool,
) -> impl Future<Output = Result<(), Error>> + use<> {
    let on_screen = state.0.clone();
    {
        let wanted: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        let mut on_screen = on_screen.lock().unwrap_or_else(PoisonError::into_inner);
        on_screen.retain(|k, _| wanted.contains(k));
        // Only those to look at now.
        paths.retain(|path| {
            let folder = on_screen.entry(path_key(path)).or_default();
            let watched = folder.last.as_ref().is_some_and(|last| last.watcher.is_some());
            let look = !folder.looking && (again || !watched);
            folder.looking |= look;
            look
        });
    }
    async move {
        spawn_blocking(move || {
            let mut failed = Ok(());
            for path in paths {
                // Not under the lock: a share that doesn't answer can hold this up for half a minute.
                let watching = (!removable(&path)).then(|| watch(&window, &path)).transpose();
                // After the new watcher, so that no change goes unheard between the two.
                let modified = folder_modified(&path).ok();
                let (watcher, error) = watching.map_or_else(|error| (None, Some(error)), |watcher| (watcher, None));
                let last = {
                    let mut on_screen = on_screen.lock().unwrap_or_else(PoisonError::into_inner);
                    let Some(folder) = on_screen.get_mut(&path_key(&path)) else {
                        continue;
                    };
                    folder.looking = false;
                    folder.last.replace(Look { watcher, modified })
                };
                if let Some(error) = error
                    && last.as_ref().is_none_or(|last| last.watcher.is_some())
                {
                    failed = Err(error.into());
                }
                if last.is_some_and(|last| last.is_old(&path, modified, again)) {
                    window.emit(Event::DirStale(path));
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

    /// Watches `folder` and no other. Whether no failure is told.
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
        assert!(watch_only(&window, &folder, true), "no news");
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
            for folder in state.0.lock().unwrap().values_mut() {
                folder.last.as_mut().unwrap().watcher = None;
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

    /// The watcher of a share that dropped for a moment has ended, and nothing says so.
    #[test]
    fn a_folder_on_another_computer_is_read_again_with_the_same_date_too() {
        let look = |modified| Look {
            watcher: notify::recommended_watcher(|_| {}).ok(),
            modified,
        };
        let date = Some(SystemTime::UNIX_EPOCH);
        for (path, again, old) in [
            (r"\\nas\photos", true, true),
            (r"\\nas\photos", false, false),
            (r"C:\photos", true, false),
        ] {
            assert_eq!(look(date).is_old(path, date, again), old, "{path} {again}");
        }
        assert!(
            !look(None).is_old(r"\\nas\photos", None, true),
            "it is out of reach still"
        );
    }

    #[test]
    fn a_folder_is_not_looked_at_a_second_time_while_a_look_goes_on() {
        let dir = Scratch::new("watch-slow");
        let (window, _told) = window();
        let state = window.state::<FolderWatcher>();
        let looked_at = || state.0.lock().unwrap().values().all(|folder| folder.last.is_some());
        let first = watch_dirs(window.clone(), &state, vec![into_text(&*dir)], false);
        assert!(watch_only(&window, &dir, true));
        assert!(!looked_at());
        block_on(first).unwrap();
        assert!(looked_at());
        assert!(watch_only(&window, &dir, true));
        assert!(state.0.lock().unwrap().values().all(|folder| !folder.looking));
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
            .map(|(key, f)| (key.clone(), f.last.as_ref().is_some_and(|last| last.watcher.is_some())))
            .collect();
        assert_eq!(watched, [(path_key(&into_text(&shown)), true)]);
    }
}
