//! Watches the folders of the plugins that somebody makes, so that Glint takes what they write as soon as it is saved.

use super::{Error, folder, real};
use crate::host::async_runtime::{spawn, spawn_blocking};
use crate::host::ipc::Channel;
use glint_model::plugins::make::is_for_maker;
use glint_win::text::exact_path;
use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long nothing has changed in a folder before its plugin is said to have: editors save a file in several steps.
const QUIET: Duration = Duration::from_millis(150);

/// How often that is waited for: something can go on writing there for as long as it runs.
const MOST_WAITS: usize = 10;

/// Watches for as long as it is held.
#[must_use]
pub struct Watch(Vec<RecommendedWatcher>);

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Watch").field(&self.0.len()).finish()
    }
}

/// Watches the plugins with these `ids`. `changed` hears the id of each that somebody has changed something in. One whose
/// folder can't be watched is passed over: it is read anew each time that it runs all the same.
///
/// # Errors
///
/// When Glint has no data folder.
pub async fn watch(ids: Vec<String>, changed: Channel<String>) -> Result<Watch, Error> {
    spawn_blocking(move || {
        let plugins = folder()?;
        let watchers = ids.into_iter().filter_map(|id| {
            let place = plugins.join(&id);
            let watched = real(&place).and_then(|real| watch_one(&real, id, changed.clone()));
            watched
                .inspect_err(|error| {
                    crate::crash::note(format_args!("couldn't watch {}: {error}", place.display()));
                })
                .ok()
        });
        Ok(Watch(watchers.collect()))
    })
    .await?
}

/// What has changed in a folder since that was told.
#[derive(Default)]
struct Unsaid {
    count: u64,
    /// Whether it is waited for until nothing more changes.
    awaited: bool,
}

/// Watches the folder at `folder`, which is that of the plugin called `id`.
///
/// # Errors
///
/// When Windows can't.
fn watch_one(folder: &Path, id: String, changed: Channel<String>) -> io::Result<RecommendedWatcher> {
    let unsaid = Arc::new(Mutex::new(Unsaid::default()));
    let exact = exact_path(folder).into_owned();
    let root = exact.clone();
    let hears = move |event: notify::Result<Event>| {
        // Where there is no event, Windows has lost some.
        if event.is_ok_and(|event| is_nothing(&root, &event)) {
            return;
        }
        let mut now = lock(&unsaid);
        now.count += 1;
        if !now.awaited {
            now.awaited = true;
            drop(spawn(tell(unsaid.clone(), id.clone(), changed.clone())));
        }
    };
    let mut watcher = notify::recommended_watcher(hears).map_err(io::Error::other)?;
    watcher
        .watch(&exact, RecursiveMode::Recursive)
        .map_err(io::Error::other)?;
    Ok(watcher)
}

fn lock(unsaid: &Mutex<Unsaid>) -> MutexGuard<'_, Unsaid> {
    unsaid.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `event`, in the folder at `root`, has changed nothing of the plugin there.
fn is_nothing(root: &Path, event: &Event) -> bool {
    // Windows tells of a folder only once that is read that something in it has changed, which was told of then.
    let is_late = matches!(event.kind, EventKind::Modify(ModifyKind::Any));
    let mut paths = event.paths.iter();
    !event.paths.is_empty() && paths.all(|path| is_beside(root, path) || is_late && path.is_dir())
}

/// Whether what is at `path`, in the folder at `root`, is no part of the plugin there.
fn is_beside(root: &Path, path: &Path) -> bool {
    let inside = path.strip_prefix(root).ok();
    let first = inside.and_then(|inside| inside.components().next());
    first.is_some_and(|first| first.as_os_str().to_str().is_some_and(is_for_maker))
}

/// Tells `changed` that the plugin called `id` has changed, once nothing more does.
async fn tell(unsaid: Arc<Mutex<Unsaid>>, id: String, changed: Channel<String>) {
    for waits in 1.. {
        let before = lock(&unsaid).count;
        tokio::time::sleep(QUIET).await;
        let mut now = lock(&unsaid);
        if now.count == before || waits == MOST_WAITS {
            now.awaited = false;
            break;
        }
    }
    // Nobody may hear it any more.
    let _ = changed.send(id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::fs;
    use std::sync::mpsc::{Receiver, channel};

    /// Long enough for Windows to tell of a change on a busy PC.
    const LONG: Duration = Duration::from_secs(20);

    /// A plugin's folder with a file in it that is watched, and what is heard of it.
    fn watched(name: &str) -> (Scratch, RecommendedWatcher, Receiver<String>) {
        let scratch = Scratch::new(name);
        for folder in ["src", ".glint", ".git", "node_modules"] {
            fs::create_dir(scratch.path().join(folder)).unwrap();
        }
        fs::write(scratch.path().join("src/main.ts"), "1").unwrap();
        let (tells, hears) = channel();
        let tells = Mutex::new(tells);
        let changed = Channel::new(move |id| {
            let _ = tells.lock().unwrap().send(id);
            Ok(())
        });
        let folder = fs::canonicalize(scratch.path()).unwrap();
        let watcher = watch_one(&folder, "mine".to_owned(), changed).unwrap();
        (scratch, watcher, hears)
    }

    #[test]
    fn a_file_that_is_saved_is_told_of_once() {
        let (scratch, _watcher, hears) = watched("plugin watch");
        // As an editor does it: another file takes its place.
        for text in ["2", "3"] {
            let (file, new) = (
                scratch.path().join("src/main.ts"),
                scratch.path().join("src/main.ts.new"),
            );
            fs::write(&new, text).unwrap();
            fs::rename(&new, &file).unwrap();
        }
        assert_eq!(hears.recv_timeout(LONG).as_deref(), Ok("mine"));
        assert!(hears.recv_timeout(QUIET * 4).is_err(), "it was told of twice");
        fs::write(scratch.path().join("plugin.json"), "{}").unwrap();
        assert_eq!(hears.recv_timeout(LONG).as_deref(), Ok("mine"));
    }

    #[test]
    fn what_is_no_part_of_a_plugin_changes_nothing() {
        let (scratch, _watcher, hears) = watched("plugin watch besides");
        for folder in [".glint", ".git", "node_modules"] {
            fs::write(scratch.path().join(folder).join("a.json"), "{}").unwrap();
        }
        assert!(hears.recv_timeout(QUIET * 6).is_err());
    }

    #[test]
    fn a_folder_that_is_only_read_has_not_changed() {
        let (scratch, _watcher, hears) = watched("plugin watch reads");
        let read = |folder: &Path| fs::read_dir(folder).unwrap().count();
        assert_eq!([read(scratch.path()), read(&scratch.path().join("src"))], [4, 1]);
        assert!(hears.recv_timeout(QUIET * 6).is_err());
        // What is in one that comes or goes has.
        for (from, to) in [("src", "code"), ("code", "src")] {
            fs::rename(scratch.path().join(from), scratch.path().join(to)).unwrap();
            assert_eq!(hears.recv_timeout(LONG).as_deref(), Ok("mine"));
        }
    }

    #[test]
    fn what_goes_on_changing_is_told_of_all_the_same() {
        let (scratch, _watcher, hears) = watched("plugin watch on");
        let file = scratch.path().join("log.txt");
        let ends = std::time::Instant::now() + LONG;
        for number in 0.. {
            fs::write(&file, number.to_string()).unwrap();
            if hears.recv_timeout(QUIET / 5).is_ok() {
                return;
            }
            assert!(std::time::Instant::now() < ends, "nobody was told");
        }
    }
}
