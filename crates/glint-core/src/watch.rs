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
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

/// Process-wide, as any file operation may have to let go of some folders ([`let_go_below`]).
static ON_SCREEN: LazyLock<Mutex<OnScreen>> = LazyLock::new(Mutex::default);

fn on_screen() -> MutexGuard<'static, OnScreen> {
    ON_SCREEN.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct OnScreen {
    /// The folders on screen, by their lowercase paths.
    folders: HashMap<String, Folder>,
    /// Which folders are let go of, by those paths: one for each [`LetGo`] there is.
    let_go: Vec<Arc<Which>>,
}

/// Whether a folder is one of those let go of.
type Which = dyn Fn(&str) -> bool + Send + Sync;

impl OnScreen {
    fn is_let_go(&self, folder: &str) -> bool {
        self.let_go.iter().any(|which| which(folder))
    }
}

/// How long a folder's changes are gathered before it is told as changed.
const GATHERED: Duration = Duration::from_millis(200);
/// The same for a folder that keeps changing, as while a file is downloaded into it, a log is written or a build
/// runs: each telling has the folder read and drawn again, and five of those a second were a tenth of a processor
/// for as long as it went on.
const GATHERED_BUSY: Duration = Duration::from_secs(1);
/// A change that comes this soon after the folder was told of goes on with a run of changes.
const RUN_GAP: Duration = Duration::from_secs(1);
/// A folder told of this many times in a run keeps changing.
const BUSY_AFTER: u32 = 5;

/// The pace at which a watched folder is told as changed.
#[derive(Default)]
struct Pace {
    /// A telling is on its way.
    pending: bool,
    /// How many tellings in a row each had a change follow within [`RUN_GAP`].
    run: u32,
    /// When the folder was last told of.
    told: Option<Instant>,
}

impl Pace {
    /// A change came at `now`: for how long changes are gathered before the folder is told of, or `None` while a
    /// telling is on its way, which this change is part of.
    fn change(&mut self, now: Instant) -> Option<Duration> {
        if std::mem::replace(&mut self.pending, true) {
            return None;
        }
        let goes_on = self
            .told
            .is_some_and(|told| now.saturating_duration_since(told) < RUN_GAP);
        self.run = if goes_on { self.run.saturating_add(1) } else { 0 };
        Some(if self.run >= BUSY_AFTER {
            GATHERED_BUSY
        } else {
            GATHERED
        })
    }

    /// The folder is told of at `now`.
    fn told(&mut self, now: Instant) {
        self.pending = false;
        self.told = Some(now);
    }
}

/// A folder on screen.
struct Folder {
    /// The folder as it was asked for, and the window that is told when it changes.
    path: String,
    window: Window,
    /// How it was at the last look. `None` for one that has only just come there.
    last: Option<Look>,
    /// It is being looked at. On a share that doesn't answer, that takes half a minute.
    looking: bool,
}

impl Folder {
    /// Whether to look at it now, which nobody else does until that look is over: when it isn't watched, or `again`.
    fn begins_look(&mut self, again: bool) -> bool {
        let watched = self.last.as_ref().is_some_and(|last| last.watcher.is_some());
        let look = !self.looking && (again || !watched);
        self.looking |= look;
        look
    }
}

/// How a folder was when it was looked at.
struct Look {
    /// `None` on a USB stick, when the folder couldn't be opened, and while it is let go of ([`LetGo`]). Windows doesn't
    /// say so when it can't tell of a folder, so a watcher that is there may hear nothing.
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
/// watcher. Each emits "dir-changed" with its path, at most every 200 ms, and once a second while it keeps changing.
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
pub fn watch_dirs(window: Window, mut paths: Vec<String>, again: bool) -> impl Future<Output = Result<(), Error>> {
    {
        let wanted: HashSet<String> = paths.iter().map(|p| path_key(p)).collect();
        let mut on_screen = on_screen();
        on_screen.folders.retain(|k, _| wanted.contains(k));
        // Only those to look at now.
        paths.retain(|path| {
            let folder = on_screen.folders.entry(path_key(path));
            let folder = folder.or_insert_with(|| Folder {
                path: path.clone(),
                window: window.clone(),
                last: None,
                looking: false,
            });
            folder.begins_look(again)
        });
    }
    async move {
        spawn_blocking(move || {
            let mut failed = Ok(());
            for path in paths {
                if let Err(error) = look_at(&window, path, again) {
                    failed = Err(error.into());
                }
            }
            failed
        })
        .await?
    }
}

/// The look that the folder on screen at `path` is in ([`Folder::begins_look`]): it gets a new watcher, and `window` is told
/// of it as stale as [`watch_dirs`] says. One that is let go of gets no watcher until it isn't any more.
///
/// # Errors
///
/// When the folder can't be watched, and could be at the last look.
fn look_at(window: &Window, path: String, again: bool) -> notify::Result<()> {
    let key = path_key(&path);
    let was_let_go = on_screen().is_let_go(&key);
    // Not under the lock: a share that doesn't answer can hold this up for half a minute.
    let watching = (!was_let_go && !removable(&path))
        .then(|| watch(window, &path))
        .transpose();
    // After the new watcher, so that no change goes unheard between the two.
    let modified = folder_modified(&path).ok();
    let (watcher, error) = watching.map_or_else(|error| (None, Some(error)), |watcher| (watcher, None));
    let (last, is_let_go, once_more) = {
        let mut on_screen = on_screen();
        let is_let_go = on_screen.is_let_go(&key);
        let Some(folder) = on_screen.folders.get_mut(&key) else {
            return Ok(());
        };
        let watcher = watcher.filter(|_| !is_let_go);
        // It isn't let go of any more, and has no watcher yet.
        let once_more = was_let_go && !is_let_go;
        folder.looking = once_more;
        (folder.last.replace(Look { watcher, modified }), is_let_go, once_more)
    };
    let was_watched = last.as_ref().is_none_or(|last| last.watcher.is_some());
    let failed = error.filter(|_| was_watched).map_or(Ok(()), Err);
    // Whoever lets go of a folder to move or delete it says itself that it is gone.
    if last.is_some_and(|last| last.is_old(&path, modified, again)) && (modified.is_some() || !is_let_go) {
        window.emit(Event::DirStale(path.clone()));
    }
    if once_more {
        return look_at(window, path, false);
    }
    failed
}

/// Folders that aren't watched until this is dropped, also when they come on screen or are looked at again meanwhile.
/// Those that are still there then are watched, and told as stale if they changed. Whoever moved or deleted the others
/// knows what became of them.
#[must_use = "the folders are watched again as soon as this is dropped"]
pub(crate) struct LetGo(Arc<Which>);

/// Lets go of the folders on screen below the items at `paths`: Windows renames, moves and recycles no folder while one
/// in it is open, and watching keeps it open. The items' own folders don't matter, as they are opened for sharing. It is
/// done when this returns. Not for the UI thread, as it can wait for a tenth of a second.
pub(crate) fn let_go_below(paths: &[String]) -> LetGo {
    let items: HashSet<String> = paths.iter().map(|path| path_key(path)).collect();
    let is_below = move |folder: &str| {
        let mut above = folder.match_indices('\\').filter_map(|(end, _)| folder.get(..end));
        above.any(|above| items.contains(above))
    };
    let_go(is_below)
}

/// [`let_go_below`] for every folder on `drive` (`E:\`), its top too: Windows ejects no drive with an open folder.
pub(crate) fn let_go_on(drive: &str) -> LetGo {
    let top = path_key(drive);
    let_go(move |folder| {
        folder
            .strip_prefix(&top)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
    })
}

fn let_go(which: impl Fn(&str) -> bool + Send + Sync + 'static) -> LetGo {
    let which: Arc<Which> = Arc::new(which);
    let mut closing: Vec<(RecommendedWatcher, String)> = {
        let mut on_screen = on_screen();
        on_screen.let_go.push(which.clone());
        let folders = on_screen.folders.iter_mut().filter(|(folder, _)| which(folder));
        folders
            .filter_map(|(_, folder)| Some((folder.last.as_mut()?.watcher.take()?, folder.path.clone())))
            .collect()
    };
    // A watcher that has ended by itself holds nothing, so what these two answer doesn't matter.
    for (watcher, path) in &mut closing {
        let _ = watcher.unwatch(&exact_path(Path::new(path)));
    }
    // Dropping a watcher or telling it to unwatch only asks its thread to, which goes on by itself. That thread does what
    // it is asked in order, and `configure` waits for its answer: the folder is closed by then.
    for (watcher, _) in &mut closing {
        let _ = watcher.configure(notify::Config::default());
    }
    LetGo(which)
}

impl Drop for LetGo {
    fn drop(&mut self) {
        let unwatched: Vec<(Window, String)> = {
            let mut on_screen = on_screen();
            on_screen.let_go.retain(|which| !Arc::ptr_eq(which, &self.0));
            let folders = on_screen.folders.iter().filter(|(folder, _)| (self.0)(folder));
            folders
                .map(|(_, folder)| (folder.window.clone(), folder.path.clone()))
                .collect()
        };
        for (window, path) in unwatched {
            let begins = |folder: &mut Folder| folder.begins_look(false);
            if folder_modified(&path).is_ok() && on_screen().folders.get_mut(&path_key(&path)).is_some_and(begins) {
                // One that can't be watched isn't refreshed live, as when it came on screen.
                let _ = look_at(&window, path, false);
            }
        }
    }
}

/// A folder on a USB stick or memory card isn't watched: the open handle would keep Windows from
/// ejecting it ("This device is currently in use"). It is read again when someone comes back to the window, F5
/// refreshes it, and Glint's own changes show anyway.
/// USB hard drives report as fixed, so they're watched, and Glint's own Eject lets go of them ([`let_go_on`]).
/// Known limit: Windows' own (the icon in the taskbar) can't. Closing the handles on `DBT_DEVICEQUERYREMOVE` would cover
/// that too.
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
    let pace = Arc::new(Mutex::new(Pace::default()));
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
            let gathered = pace
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .change(Instant::now());
            if let Some(gathered) = gathered {
                let (window, path, pace) = (window.clone(), changed.clone(), pace.clone());
                // A timer on core's runtime, not a thread for each telling of a long run of changes.
                crate::host::async_runtime::spawn(async move {
                    tokio::time::sleep(gathered).await;
                    pace.lock().unwrap_or_else(PoisonError::into_inner).told(Instant::now());
                    window.emit(Event::DirChanged(path));
                });
            }
        }
    })?;
    watcher.watch(&exact, RecursiveMode::NonRecursive)?;
    Ok(watcher)
}

/// Watching in a test. The folders on screen are the process's, so one test at a time has some.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::host::AppHandle;
    use crate::host::async_runtime::block_on;
    use glint_model::paths::into_text;
    use std::sync::mpsc::{Receiver, channel};

    static ALONE: Mutex<()> = Mutex::new(());

    /// Holds the other tests that watch folders up until it is dropped.
    pub(crate) fn alone() -> MutexGuard<'static, ()> {
        ALONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A window, and what it is told of its folders.
    pub(crate) fn window() -> (Window, Receiver<(&'static str, String)>) {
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
        (Window::new(app, "main", 0, || 1.0), told)
    }

    /// Watches `folder` and no other. Whether no failure is told.
    pub(crate) fn watch_only(window: &Window, folder: &Path, again: bool) -> bool {
        block_on(watch_dirs(window.clone(), vec![into_text(folder)], again)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{alone, watch_only, window};
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::host::async_runtime::block_on;
    use glint_model::paths::into_text;
    use glint_win::files::move_no_replace;

    /// Bug: with two panes, Glint's own watch on the folder in one kept Windows from renaming a folder above it in the
    /// other.
    #[test]
    fn a_folder_can_be_moved_once_the_one_in_it_on_screen_is_let_go_of() {
        let _alone = alone();
        let dir = Scratch::new("watch-let-go");
        let [work, elsewhere] = ["work", "elsewhere"].map(|name| dir.join(name));
        let shown = work.join("draft").join("src");
        std::fs::create_dir_all(&shown).unwrap();
        let (window, told) = window();
        assert!(watch_only(&window, &shown, false));
        assert!(move_no_replace(&work, &elsewhere).is_err(), "Windows' rule");

        // As it is spelled elsewhere. A folder whose name only starts alike isn't in it.
        let other = let_go_below(&[into_text(dir.join("wor")), into_text(&shown)]);
        assert!(move_no_replace(&work, &elsewhere).is_err(), "it wasn't asked for");
        drop(other);
        let gone = let_go_below(&[into_text(&work).to_uppercase()]);
        // Someone comes back to the window in the middle of it, before and after.
        assert!(watch_only(&window, &shown, true));
        assert_eq!(told.try_recv(), Ok(("stale", into_text(&shown))));
        move_no_replace(&work, &elsewhere).unwrap();
        assert!(watch_only(&window, &shown, true));
        drop(gone);
        assert!(told.try_recv().is_err(), "whoever moved it says so");

        // As a drive that is ejected.
        move_no_replace(&elsewhere, &work).unwrap();
        assert!(watch_only(&window, &shown, true));
        let drive: String = into_text(&*dir).chars().take(3).collect();
        let gone = let_go_on(&drive);
        move_no_replace(&work, &elsewhere).unwrap();
        drop(gone);
    }

    #[test]
    fn a_folder_that_keeps_changing_is_told_of_once_a_second_and_a_calm_one_at_once_again() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut pace = Pace::default();
        // A change every 100 ms: told of 200 ms after the first of each gathering, five times, then once a second.
        let mut now = 0;
        let mut gathered = Vec::new();
        for _ in 0..8 {
            let wait = pace.change(at(now)).expect("no telling is on its way");
            assert_eq!(pace.change(at(now + 50)), None, "part of the telling on its way");
            gathered.push(wait.as_millis());
            now += u64::try_from(wait.as_millis()).expect("short");
            pace.told(at(now));
            now += 100;
        }
        assert_eq!(gathered, [200, 200, 200, 200, 200, 1000, 1000, 1000]);
        // Calm for a while, a change is told of as soon as before.
        assert_eq!(pace.change(at(now + 5000)), Some(GATHERED));
    }

    #[test]
    fn a_folder_let_go_of_is_watched_again_when_it_stayed() {
        let _alone = alone();
        let dir = Scratch::new("watch-stayed");
        let shown = dir.join("work").join("shown");
        let name = into_text(&shown);
        std::fs::create_dir_all(&shown).unwrap();
        let (window, told) = window();
        // It comes on screen while it is let go of.
        let gone = let_go_below(&[into_text(dir.join("work"))]);
        assert!(watch_only(&window, &shown, false));
        drop(gone);
        drop(let_go_below(&[into_text(dir.join("work"))]));
        assert!(told.try_recv().is_err(), "nothing changed");
        std::fs::write(shown.join("new.txt"), "new").unwrap();
        assert_eq!(
            told.recv_timeout(Duration::from_secs(10)),
            Ok(("changed", name.clone()))
        );
        while told.recv_timeout(Duration::from_millis(600)).is_ok() {}

        let gone = let_go_below(&[into_text(dir.join("work"))]);
        // A file system's clock can move in steps of 16 ms.
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(shown.join("newer.txt"), "new").unwrap();
        drop(gone);
        assert_eq!(told.try_recv(), Ok(("stale", name)), "it changed meanwhile");
    }

    /// Bug: once Windows had stopped telling of the folder on screen, it was never watched again.
    #[test]
    fn a_folder_whose_watcher_ended_is_watched_again_and_what_changed_meanwhile_is_told() {
        let _alone = alone();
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
        let _alone = alone();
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
        let _alone = alone();
        let dir = Scratch::new("watch-none");
        let (window, told) = window();
        // As on a USB stick, where a folder's own date often stays the same whatever is written in it.
        let without_a_watcher = || {
            for folder in on_screen().folders.values_mut() {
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
        let _alone = alone();
        let dir = Scratch::new("watch-slow");
        let (window, _told) = window();
        let looked_at = || on_screen().folders.values().all(|folder| folder.last.is_some());
        let first = watch_dirs(window.clone(), vec![into_text(&*dir)], false);
        assert!(watch_only(&window, &dir, true));
        assert!(!looked_at());
        block_on(first).unwrap();
        assert!(looked_at());
        assert!(watch_only(&window, &dir, true));
        assert!(on_screen().folders.values().all(|folder| !folder.looking));
    }

    #[test]
    fn a_call_that_ends_after_a_later_one_brings_nothing_back() {
        let _alone = alone();
        let dir = Scratch::new("watch-order");
        let [left, shown] = ["left", "shown"].map(|name| dir.join(name));
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&shown).unwrap();
        let (window, _told) = window();
        let older = watch_dirs(window.clone(), vec![into_text(&left)], false);
        block_on(watch_dirs(window.clone(), vec![into_text(&shown)], false)).unwrap();
        block_on(older).unwrap();
        let watched: Vec<_> = on_screen()
            .folders
            .iter()
            .map(|(key, f)| (key.clone(), f.last.as_ref().is_some_and(|last| last.watcher.is_some())))
            .collect();
        assert_eq!(watched, [(path_key(&into_text(&shown)), true)]);
    }
}
