//! Watches the folders on screen (one per visible pane) so their lists refresh when files change
//! elsewhere, like Explorer.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{State, Window};
use glint_model::paths::path_key;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// One watcher per folder, by its lowercase path.
#[derive(Default)]
pub struct FolderWatcher(Arc<Mutex<HashMap<String, RecommendedWatcher>>>);

impl std::fmt::Debug for FolderWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderWatcher").finish_non_exhaustive()
    }
}

/// Why a folder can't be watched.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Watch(#[from] notify::Error),
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Watches exactly `paths`: folders no longer listed stop being watched, the rest keep their
/// watcher. Each emits "dir-changed" with its path, at most every 200 ms.
///
/// # Errors
///
/// When a folder can't be watched; the others are still watched.
pub async fn watch_dirs(window: Window, state: State<'_, FolderWatcher>, paths: Vec<String>) -> Result<(), Error> {
    let watchers = state.0.clone();
    spawn_blocking(move || {
        let mut watchers = watchers.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        watchers.retain(|k, _| wanted.contains(k));
        let mut failed = Ok(());
        for path in paths {
            if watchers.contains_key(&path_key(&path)) || removable(&path) {
                continue;
            }
            match watch(&window, &path) {
                Ok(watcher) => {
                    watchers.insert(path_key(&path), watcher);
                }
                Err(e) => failed = Err(e.into()),
            }
        }
        failed
    })
    .await?
}

/// A folder on a USB stick or memory card isn't watched: the open handle would keep Windows from
/// ejecting it ("This device is currently in use"). F5 refreshes it, and Glint's own changes show anyway.
/// Known limit: USB hard drives report as fixed, so they're still watched. Closing the handles on
/// `DBT_DEVICEQUERYREMOVE` would cover them too.
fn removable(path: &str) -> bool {
    if let Some(drive) = path.get(..2).filter(|d| d.ends_with(':')) {
        use windows::Win32::Storage::FileSystem::GetDriveTypeW;
        use windows::core::HSTRING;
        const DRIVE_REMOVABLE: u32 = 2;
        // SAFETY: the root is a NUL-terminated `HSTRING` that lives until the call returns.
        return unsafe { GetDriveTypeW(&HSTRING::from(format!("{drive}\\"))) } == DRIVE_REMOVABLE;
    }
    false
}

/// A watcher of `path` that tells `window` when it changes.
///
/// # Errors
///
/// When the watcher can't be made or the folder can't be watched.
fn watch(window: &Window, path: &str) -> notify::Result<RecommendedWatcher> {
    let pending = Arc::new(AtomicBool::new(false));
    let (window, changed) = (window.clone(), path.to_string());
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        // A build writing thousands of files becomes one refresh, not thousands.
        if let Ok(ev) = event {
            crate::timeline::record_notify_event(&ev);
            if !pending.swap(true, Ordering::SeqCst) {
                let (window, path, pending) = (window.clone(), changed.clone(), pending.clone());
                // A timer on core's runtime, not a thread for each 200 ms of a long run of changes.
                crate::host::async_runtime::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    pending.store(false, Ordering::SeqCst);
                    window.emit(crate::host::Event::DirChanged(path));
                });
            }
        }
    })?;
    watcher.watch(Path::new(path), RecursiveMode::NonRecursive)?;
    Ok(watcher)
}
