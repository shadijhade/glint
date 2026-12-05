//! Loading and saving Glint's settings and session, and the settings file of Settings → About (Export and Import).
//!
//! The state is JSON (`glint_model::store::persisted_json`), kept in one file: `<app data dir>/state.json`. Rules:
//!
//! - **Loading** happens once at start. A missing or unreadable file gives the defaults; a file that is not a
//!   saved state is renamed aside (`state.corrupt-<time>.json`), never deleted, and the defaults are used.
//! - **Saving** is debounced (about 500 ms after the last change), atomic (a temp file in the same folder,
//!   renamed over the old one) and done by a worker thread, never the UI thread. The app quitting flushes.
//!
//! **A secondary window** (a second Glint.exe process, `platform::secondary`) keeps nothing of its own: it loads the
//! file without moving a bad one aside, never writes it (no [`Saver`]), starts without last time's session or last
//! folder, and follows the main window's changes: [`follow_main`] watches `state.json` and [`apply_reloaded`] takes a
//! new copy of it.
//!
//! The live settings are held by [`crate::state`]; the rest of the saved state (pinned folders, history, the
//! session...) lives here, in [`Persistence`]. [`init`] loads and hands the settings to `state`, whose
//! `update` calls [`sync`] after every change, so changed settings are saved soon.

use glint_model::marks::{Label, MAX_LABELS, label_of};
use glint_model::num::{saturating_i64, saturating_u64};
use glint_model::rank::Visit;
use glint_model::store::{
    AppState, FolderView, HistoryItem, OrderedMap, RemoteConnection, SavedSearch, Settings, load_persisted,
    persisted_json,
};
use gpui_kit::{App, Global};
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// The saved state's file name, in the app data folder.
pub const STATE_FILE: &str = "state.json";

/// How long after the last change the state is written.
const DEBOUNCE: Duration = Duration::from_millis(500);

/// A state that keeps changing is written at least this often.
const MAX_WAIT: Duration = Duration::from_secs(5);

/// How long quitting waits for the last write.
const FLUSH_TIMEOUT: Duration = Duration::from_secs(3);

/// The biggest settings file Import takes.
const MAX_SETTINGS_FILE: u64 = 4 << 20;

// ---- Files ----------------------------------------------------------------------------------------

/// Where the state is saved: `%APPDATA%\com.shado.shadui-ripgrep\state.json`.
pub fn state_path() -> Option<PathBuf> {
    glint_core::host::PathResolver
        .app_data_dir()
        .ok()
        .map(|dir| dir.join(STATE_FILE))
}

/// What loading found.
#[derive(Debug, Default)]
pub struct Loaded {
    /// The saved state, or the defaults.
    pub state: AppState,
    /// Set when the file was not a saved state: where it was moved to.
    pub set_aside: Option<PathBuf>,
    /// The file is there but couldn't be read, or wasn't a saved state and couldn't be moved aside: this
    /// run must not save over it (the defaults it started with would replace what the person had).
    pub keep_file: bool,
}

/// Whether `text` is a saved state: `{"state": {...}, "version": 0}`.
fn is_saved_state(text: &str) -> bool {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => {
            map.get("state").is_some_and(Value::is_object)
                && map.get("version").and_then(Value::as_i64) == Some(glint_model::store::PERSIST_VERSION)
        }
        _ => false,
    }
}

/// The state in `text`, if it is a saved state. One parse into the state itself for a file this app wrote; only
/// text that parse refused is looked at again, by [`is_saved_state`], which can still call it a saved state (one
/// whose state has a part that doesn't fit: the defaults then, and the file stays).
fn saved_state(text: &str) -> Option<AppState> {
    glint_model::store::parse_persisted(text).or_else(|| is_saved_state(text).then(|| load_persisted(text)))
}

/// Seconds since 1970, for names.
fn unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Moves a file that isn't a saved state out of the way, keeping it. Returns where it went.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let stamp = unix_secs();
    for n in 0..100u32 {
        let name = if n == 0 {
            format!("{stem}.corrupt-{stamp}.json")
        } else {
            format!("{stem}.corrupt-{stamp}-{n}.json")
        };
        let target = dir.join(name);
        if target.exists() {
            continue;
        }
        return std::fs::rename(path, &target).ok().map(|()| target);
    }
    None
}

/// [`load_from`] for a window that mustn't write: text that isn't a saved state gives the defaults and the
/// file stays where it is (the main window moves it aside).
pub fn load_read_only(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Loaded {
                keep_file: error.kind() != std::io::ErrorKind::NotFound,
                ..Loaded::default()
            };
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match saved_state(text) {
        Some(state) => Loaded {
            state,
            ..Loaded::default()
        },
        None => Loaded {
            keep_file: true,
            ..Loaded::default()
        },
    }
}

/// Reads the state at `path`. Missing or unreadable (a locked file, a permission) gives the defaults and
/// leaves the file alone; text that isn't a saved state is renamed aside first.
pub fn load_from(path: &Path) -> Loaded {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return Loaded {
                keep_file: error.kind() != std::io::ErrorKind::NotFound,
                ..Loaded::default()
            };
        }
    };
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    if let Some(state) = saved_state(text) {
        return Loaded {
            state,
            set_aside: None,
            keep_file: false,
        };
    }
    let aside = set_aside(path);
    Loaded {
        state: AppState::default(),
        keep_file: aside.is_none(),
        set_aside: aside,
    }
}

/// Writes `bytes` to `path` so a reader sees the old file or the new one, never half of it: a temp file in
/// the same folder, flushed to disk, then renamed over. Tries a few times, since a virus scanner or an
/// indexer may hold the target for a moment.
///
/// # Errors
///
/// When `path` has no folder, the folder can't be made, or the file can't be written, flushed or renamed into place
/// after a few tries.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let dir = path.parent().ok_or("no folder to write in")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = dir.join(format!("{name}.{}.tmp", std::process::id()));
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("couldn't write {}: {e}", temp.display()));
    }
    let mut last = None;
    for attempt in 0..5u64 {
        match std::fs::rename(&temp, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = Some(e);
                std::thread::sleep(Duration::from_millis(20 * (attempt + 1)));
            }
        }
    }
    let _ = std::fs::remove_file(&temp);
    Err(format!(
        "couldn't replace {}: {}",
        path.display(),
        last.map(|e| e.to_string()).unwrap_or_default()
    ))
}

/// Writes `state` to `path` in the saved shape.
///
/// # Errors
///
/// When `state` can't be encoded or the file can't be written: see [`write_atomic`].
pub fn save_to(path: &Path, state: &AppState) -> Result<(), String> {
    let json = persisted_json(state).map_err(|e| format!("couldn't encode the state: {e}"))?;
    write_atomic(path, json.as_bytes())
}

// ---- The saver ------------------------------------------------------------------------------------

enum Message {
    /// The app's state changed: once things settle the worker asks for it (`Saver::start_asking`).
    Changed,
    /// The state the worker asked for: written now.
    Write(Box<AppState>),
    /// Write now (this state), then say so.
    Flush(Box<AppState>, Sender<()>),
}

/// What the worker tells the app, on the channel [`Saver::start_asking`] returns.
#[derive(Debug, PartialEq, Eq)]
pub enum Said {
    /// Things have settled: hand the state over ([`Saver::write`]).
    Ask,
    /// The state couldn't be written, with why. Said once, and again only after a write that worked.
    Failed(String),
}

/// How long the worker waits for the state it asked for before asking again (and keeping the change in mind).
const ASK_AGAIN: Duration = Duration::from_secs(10);

/// Writes the state on a worker thread: debounced, atomic, never on the caller's thread. Cheap to clone.
#[derive(Clone)]
pub struct Saver {
    to_worker: Sender<Message>,
}

impl Saver {
    /// Starts the worker for `path`. The app says only that its state changed ([`Saver::changed`]): once things
    /// settle, the worker asks for the state on the returned channel, and the app hands it over ([`Saver::write`]).
    /// The state is copied once per save, not once per change: a folder opened changed it (and copied all of it,
    /// the visits, the folders' views, the session) every time. The worker ends when every `Saver` is dropped.
    ///
    /// The worker holds only a weak end of the channel: the strong one (returned) is the app's to keep and drop
    /// on its own thread, so the channel is never closed by the worker as it ends (which would wake the task
    /// waiting on it from the wrong thread).
    pub fn start_asking(path: PathBuf) -> (Saver, async_channel::Sender<Said>, async_channel::Receiver<Said>) {
        let (asks, asked) = async_channel::bounded(1);
        (Self::start_with(path, asks.downgrade()), asks, asked)
    }

    fn start_with(path: PathBuf, asks: async_channel::WeakSender<Said>) -> Saver {
        let (to_worker, inbox) = mpsc::channel::<Message>();
        let spawned = std::thread::Builder::new().name("glint-persist".into()).spawn(move || {
            // Whether the app was told that writing fails: it hears of it once, not at every change while it lasts.
            let told = std::cell::Cell::new(false);
            let write = |state: &AppState| match save_to(&path, state) {
                Ok(()) => told.set(false),
                // With the channel full (an ask the app hasn't taken yet), the next write that fails says it.
                Err(why) => {
                    if !told.get()
                        && asks
                            .upgrade()
                            .is_some_and(|asks| asks.try_send(Said::Failed(why)).is_ok())
                    {
                        told.set(true);
                    }
                }
            };
            // Changes the app hasn't handed over yet; when the app was asked for its state (and not answered yet);
            // and when the wait for things to settle began.
            let mut changed = false;
            let mut asked: Option<Instant> = None;
            let mut first_pending_at = Instant::now();
            // Asks the app for its state: the changes are its to hand over now. Without anyone to ask, forgotten.
            let ask = |changed: &mut bool, asked: &mut Option<Instant>| {
                let sent = asks.upgrade().is_some_and(|asks| {
                    matches!(
                        asks.try_send(Said::Ask),
                        Ok(()) | Err(async_channel::TrySendError::Full(_))
                    )
                });
                *asked = sent.then(Instant::now);
                *changed = false;
            };
            loop {
                let settling = changed && asked.is_none();
                let received = if settling {
                    let wait = DEBOUNCE.min(MAX_WAIT.saturating_sub(first_pending_at.elapsed()));
                    inbox.recv_timeout(wait)
                } else if let Some(at) = asked {
                    inbox.recv_timeout(ASK_AGAIN.saturating_sub(at.elapsed()))
                } else {
                    inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
                };
                match received {
                    Err(RecvTimeoutError::Timeout) => {
                        if changed && asked.is_none() {
                            ask(&mut changed, &mut asked);
                        } else if asked.is_some_and(|at| at.elapsed() >= ASK_AGAIN) {
                            // No answer: what was asked for is still to write.
                            ask(&mut changed, &mut asked);
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Message::Changed) => {
                        if !settling && asked.is_none() {
                            first_pending_at = Instant::now();
                        }
                        changed = true;
                        if asked.is_none() && first_pending_at.elapsed() >= MAX_WAIT {
                            ask(&mut changed, &mut asked);
                        }
                    }
                    Ok(Message::Write(state)) => {
                        write(&state);
                        asked = None;
                        // Changes since the app was asked: their own wait for quiet.
                        if changed {
                            first_pending_at = Instant::now();
                        }
                    }
                    Ok(Message::Flush(state, done)) => {
                        changed = false;
                        write(&state);
                        let _ = done.send(());
                    }
                }
            }
        });
        if let Err(e) = spawned {
            glint_core::crash::note(format_args!("couldn't start the saving thread: {e}"));
        }
        Saver { to_worker }
    }

    /// The app's state changed: it's asked for once things settle (see [`Saver::start_asking`]).
    pub fn changed(&self) {
        let _ = self.to_worker.send(Message::Changed);
    }

    /// The state the worker asked for.
    pub fn write(&self, state: AppState) {
        let _ = self.to_worker.send(Message::Write(Box::new(state)));
    }

    /// Writes `state` now and waits (a few seconds at most) until it is on disk. For quitting, and from a
    /// background thread: it blocks.
    pub fn flush(&self, state: AppState) {
        let (done, wait) = mpsc::channel();
        if self.to_worker.send(Message::Flush(Box::new(state), done)).is_ok() {
            let _ = wait.recv_timeout(FLUSH_TIMEOUT);
        }
    }
}

// ---- In the app -----------------------------------------------------------------------------------

/// The saved state held by the running app (the settings in it are kept up to date with [`crate::state`]'s).
pub struct Persistence {
    app: AppState,
    /// None when this run mustn't write the file ([`Loaded::keep_file`]), and in a secondary window.
    saver: Option<Saver>,
    set_aside: Option<PathBuf>,
    /// This run saves nothing, because the file was there but couldn't be read or moved aside
    /// ([`Loaded::keep_file`]).
    file_kept: bool,
    /// A secondary window's watch on the file, for as long as the app runs.
    _follow: Option<Follow>,
    /// The strong end of the channel the saver asks for the state on (see `Saver::start_asking`).
    _asks: Option<async_channel::Sender<Said>>,
}

/// A secondary window's watch on `state.json`, with the one strong end of the channel it reports on (the watching
/// thread holds a weak one, so the channel is closed by the app's thread and never by the watching thread as it
/// ends, which would wake the task waiting on it from the wrong thread).
struct Follow {
    _watch: crate::platform::secondary::FileWatch,
    _changed: std::sync::Arc<async_channel::Sender<()>>,
}

impl Global for Persistence {}

/// Start-up step after `state::init`: loads `state.json`, puts its settings in `state`, starts watching the settings
/// for changes and saves on quit. Without an app data folder nothing is loaded or saved.
pub fn init(cx: &mut App) {
    match state_path() {
        Some(path) => init_at(cx, &path),
        None => glint_core::crash::note(format_args!("no app data folder; settings won't be saved")),
    }
}

/// [`init`] with the state file at `path`.
pub fn init_at(cx: &mut App, path: &Path) {
    // A secondary window reads the file and never writes it.
    let secondary = crate::platform::secondary::is_secondary();
    let loaded = if secondary {
        load_read_only(path)
    } else {
        load_from(path)
    };
    if let Some(aside) = &loaded.set_aside {
        glint_core::crash::note(format_args!(
            "{} wasn't a saved state; kept as {}",
            path.display(),
            aside.display()
        ));
    }
    let mut app = loaded.state;
    if secondary {
        // The tabs and the last folder are the main window's: this one opens on its own folder.
        app.session = None;
        app.last_folder = None;
    }
    let saved_settings = app.settings.clone();
    crate::state::update(cx, |settings| *settings = saved_settings);
    // Debug builds' environment overrides (as state::init reads them) win over the saved settings, and are
    // the baseline, so looking at the other mode doesn't by itself write anything.
    if cfg!(debug_assertions) {
        apply_debug_overrides(cx);
        app.settings = crate::state::settings(cx).clone();
    }
    let (saver, asks, asked) = match (!loaded.keep_file && !secondary).then(|| Saver::start_asking(path.to_path_buf()))
    {
        Some((saver, asks, asked)) => (Some(saver), Some(asks), Some(asked)),
        None => (None, None, None),
    };
    let follow = if secondary { follow_main(cx, path) } else { None };
    cx.set_global(Persistence {
        app,
        saver: saver.clone(),
        set_aside: loaded.set_aside,
        file_kept: loaded.keep_file && !secondary,
        _follow: follow,
        _asks: asks,
    });
    // The saver asks for the state once changes settle: handed over as it is then. A write that failed is told.
    if let Some(asked) = asked {
        cx.spawn(async move |cx| {
            // Ends with the saver's worker, which closes the channel.
            while let Ok(said) = asked.recv().await {
                cx.update(|cx| match said {
                    Said::Ask => {
                        if let Some(p) = cx.try_global::<Persistence>()
                            && let Some(saver) = &p.saver
                        {
                            saver.write(p.app.clone());
                        }
                    }
                    Said::Failed(why) => crate::startup::notify_save_failed(cx, why),
                });
            }
        })
        .detach();
    }

    cx.on_app_quit(move |cx| {
        sync_quietly(cx);
        let snapshot = cx.try_global::<Persistence>().map(|p| p.app.clone());
        let executor = cx.background_executor().clone();
        let saver = saver.clone();
        async move {
            if let (Some(snapshot), Some(saver)) = (snapshot, saver) {
                executor.spawn(async move { saver.flush(snapshot) }).await;
            }
        }
    })
    .detach();
}

/// `GLINT_THEME` (debug builds), applied over the settings in use.
fn apply_debug_overrides(cx: &mut App) {
    if let Ok(theme) = std::env::var("GLINT_THEME") {
        crate::state::update(cx, |s| {
            s.theme = match theme.as_str() {
                "light" => glint_model::store::Theme::Light,
                "dark" => glint_model::store::Theme::Dark,
                _ => s.theme,
            }
        });
    }
}

// ---- A secondary window follows the main window --------------------------------------------------------------

/// The state at `path`, if it is a saved state: what a secondary window takes when the file changes. Never moves
/// a bad file aside (a half-written or foreign file is passed over until the next change).
fn read_saved(path: &Path) -> Option<AppState> {
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    saved_state(text)
}

/// Watches `path` and takes each new copy of it ([`apply_reloaded`]), read off the UI thread. None when Windows
/// won't watch the folder (the window then keeps the settings it started with).
fn follow_main(cx: &mut App, path: &Path) -> Option<Follow> {
    let (changed_in, changed) = async_channel::unbounded::<()>();
    let changed_in = std::sync::Arc::new(changed_in);
    let weak = std::sync::Arc::downgrade(&changed_in);
    let Some(watch) = crate::platform::secondary::watch_file(path, move || {
        if let Some(changed_in) = weak.upgrade() {
            let _ = changed_in.try_send(());
        }
    }) else {
        glint_core::crash::note(format_args!(
            "can't watch {}; this window won't follow the main window's settings",
            path.display()
        ));
        return None;
    };
    let path = path.to_path_buf();
    cx.spawn(async move |cx| {
        while changed.recv().await.is_ok() {
            // Several changes in a row are one read.
            while changed.try_recv().is_ok() {}
            let from = path.clone();
            if let Some(state) = cx.background_executor().spawn(async move { read_saved(&from) }).await {
                cx.update(|cx| apply_reloaded(cx, state));
            }
        }
    })
    .detach();
    Some(Follow {
        _watch: watch,
        _changed: changed_in,
    })
}

/// A secondary window takes the main window's new saved state: the settings (redrawn, with the theme and the
/// language following), and the pinned folders, saved searches and the rest, which observers of
/// [`Persistence`] hear. The window's own session and last folder stay as they are.
pub fn apply_reloaded(cx: &mut App, mut state: AppState) {
    if !cx.has_global::<Persistence>() {
        return;
    }
    let settings = state.settings.clone();
    let p = cx.global_mut::<Persistence>();
    state.session = p.app.session.take();
    state.last_folder = p.app.last_folder.take();
    p.app = state;
    if settings != *crate::state::settings(cx) {
        crate::state::update(cx, |live| *live = settings);
        if cfg!(debug_assertions) {
            apply_debug_overrides(cx);
        }
        sync_quietly(cx);
    }
}

/// Copies the live settings into the saved state; true if they had changed.
fn sync_quietly(cx: &mut App) -> bool {
    let live = crate::state::settings(cx).clone();
    if !cx.has_global::<Persistence>() {
        return false;
    }
    let p = cx.global_mut::<Persistence>();
    if p.app.settings == live {
        return false;
    }
    p.app.settings = live;
    true
}

/// One look at the live settings: saves soon if they changed. `state::update` calls it after every change.
pub fn sync(cx: &mut App) {
    if sync_quietly(cx) {
        save_soon(cx);
    }
}

/// The saved state now (its settings are those of the last [`sync`]).
pub fn app(cx: &App) -> Option<&AppState> {
    cx.try_global::<Persistence>().map(|p| &p.app)
}

/// Changes the saved state (pinned folders, history, the session...) and saves soon. For the settings use
/// [`crate::state::update`] instead.
pub fn update_app(cx: &mut App, change: impl FnOnce(&mut AppState)) {
    if cx.has_global::<Persistence>() {
        let p = cx.global_mut::<Persistence>();
        change(&mut p.app);
        if let Some(saver) = &p.saver {
            saver.changed();
        }
    }
}

/// Changes the saved state and saves soon only when `change` returns `true` (actually mutated state).
fn update_app_if(cx: &mut App, change: impl FnOnce(&mut AppState) -> bool) -> bool {
    if cx.has_global::<Persistence>() {
        let p = cx.global_mut::<Persistence>();
        if change(&mut p.app) {
            if let Some(saver) = &p.saver {
                saver.changed();
            }
            return true;
        }
    }
    false
}

/// Whether the notice `key` is new for `value`, remembered across runs: `"offer-instant-search"` with `"1"` is shown
/// once ever, `"service-update-notice"` with the app's version once per version. True without a saved state (a notice
/// can repeat; that beats never showing it).
pub fn first_notice(cx: &mut App, key: &str, value: &str) -> bool {
    if !cx.has_global::<Persistence>() {
        return true;
    }
    update_app_if(cx, |app| app.first_notice(key, value))
}

/// The tags used lately, most recent first, as kept between runs.
pub fn recent_tags(cx: &App) -> Vec<String> {
    app(cx).map(|app| app.recent_tags.clone()).unwrap_or_default()
}

/// Keeps the tags used lately (saved soon).
pub fn set_recent_tags(cx: &mut App, tags: Vec<String>) {
    update_app_if(cx, |app| {
        if app.recent_tags == tags {
            false
        } else {
            app.recent_tags = tags;
            true
        }
    });
}

/// Where the state file that wasn't a saved state was moved to at start, if there was one.
pub fn corrupt_file_set_aside(cx: &App) -> Option<&Path> {
    cx.try_global::<Persistence>().and_then(|p| p.set_aside.as_deref())
}

/// Whether this run leaves the state file alone and saves nothing: the file was there at start but couldn't be read,
/// or wasn't a saved state and couldn't be moved aside.
pub fn file_kept(cx: &App) -> bool {
    cx.try_global::<Persistence>().is_some_and(|p| p.file_kept)
}

fn save_soon(cx: &App) {
    if let Some(p) = cx.try_global::<Persistence>()
        && let Some(saver) = &p.saver
    {
        saver.changed();
    }
}

/// Writes the state now and waits, for places that exit without going through GPUI's quit. Blocks: call
/// it from a background thread or just before the process ends.
pub fn save_now(cx: &mut App) {
    sync_quietly(cx);
    if let Some(p) = cx.try_global::<Persistence>()
        && let Some(saver) = &p.saver
    {
        saver.flush(p.app.clone());
    }
}

// ---- The settings file (Settings → About: Export and Import) -------------------------------------

/// The parts of a settings file, in the order the dialog lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Settings,
    Pinned,
    SavedSearches,
    Remotes,
    History,
    Visits,
    FolderViews,
    /// The labels, with the tags used lately.
    Labels,
}

/// Every part, in order.
pub const ALL_PARTS: [Part; 8] = [
    Part::Settings,
    Part::Pinned,
    Part::SavedSearches,
    Part::Remotes,
    Part::History,
    Part::Visits,
    Part::FolderViews,
    Part::Labels,
];

/// How many tags used lately a PC keeps (the tags dialog remembers as many).
pub(crate) const KEPT_RECENT_TAGS: usize = 20;
/// The longest a label's name or a tag can be in a file taken.
const LONGEST_NAME: usize = 64;

/// A settings file as written: never a secret (a share's password stays in Windows Credential Manager). Parts not
/// chosen are left out.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsFileOut<'a> {
    pub glint: &'static str,
    pub version: u32,
    /// When, as an ISO date.
    pub exported: String,
    /// From which version of Glint.
    pub app: &'static str,
    /// The settings as JSON, less their `labels` (the Labels part's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<&'a Vec<String>>,
    /// The names the pinned places were given in the sidebar, with the Pinned part (none while there are none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_names: Option<&'a std::collections::BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_searches: Option<&'a Vec<SavedSearch>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remotes: Option<&'a Vec<RemoteConnection>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<&'a Vec<HistoryItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visits: Option<&'a OrderedMap<Visit>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_views: Option<&'a OrderedMap<FolderView>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<LabelsOut<'a>>,
}

/// The Labels part as written.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelsOut<'a> {
    pub labels: &'a [Label],
    pub recent_tags: &'a [String],
}

/// Milliseconds since 1970 as `2026-11-10T12:00:00.000Z` (what `Date.toISOString` gives).
pub fn iso_date(unix_ms: i64) -> String {
    let secs = unix_ms.div_euclid(1000);
    let ms = unix_ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let in_day = secs.rem_euclid(86_400);
    // Howard Hinnant's civil-from-days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}

/// The text of a settings file holding `parts` of `state`.
///
/// # Errors
///
/// When the settings or the file can't be encoded as JSON.
pub fn export_settings(state: &AppState, parts: &[Part], now_ms: i64) -> Result<String, String> {
    let has = |p: Part| parts.contains(&p);
    let settings = if has(Part::Settings) {
        let mut value =
            serde_json::to_value(&state.settings).map_err(|e| format!("couldn't encode the settings file: {e}"))?;
        if let Value::Object(map) = &mut value {
            map.remove("labels");
        }
        Some(value)
    } else {
        None
    };
    let file = SettingsFileOut {
        glint: "settings",
        version: 1,
        exported: iso_date(now_ms),
        app: env!("CARGO_PKG_VERSION"),
        settings,
        pinned: has(Part::Pinned).then_some(&state.pinned),
        pin_names: (has(Part::Pinned) && !state.pin_names.is_empty()).then_some(&state.pin_names),
        saved_searches: has(Part::SavedSearches).then_some(&state.saved_searches),
        remotes: has(Part::Remotes).then_some(&state.remotes),
        history: has(Part::History).then_some(&state.history),
        visits: has(Part::Visits).then_some(&state.visits),
        folder_views: has(Part::FolderViews).then_some(&state.folder_views),
        labels: has(Part::Labels).then_some(LabelsOut {
            labels: &state.settings.labels,
            recent_tags: &state.recent_tags,
        }),
    };
    serde_json::to_string_pretty(&file).map_err(|e| format!("couldn't encode the settings file: {e}"))
}

/// Writes a settings file to `path`. Blocks: call it from a background task.
///
/// # Errors
///
/// When the file can't be encoded ([`export_settings`]) or written ([`write_atomic`]).
pub fn write_settings_file(path: &Path, state: &AppState, parts: &[Part]) -> Result<(), String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let text = export_settings(state, parts, now)?;
    write_atomic(path, text.as_bytes())
}

/// A settings file read for Import: the JSON as given, checked to be a Glint settings file. Each part is
/// looked at (and tolerated) only when taken.
#[derive(Debug, Clone)]
pub struct SettingsFile {
    root: Map<String, Value>,
}

impl SettingsFile {
    /// Reads the text of a settings file: what's in it, or why it isn't one Glint can take.
    ///
    /// # Errors
    ///
    /// When `text` isn't JSON, isn't a Glint settings file, or is from a newer Glint.
    pub fn parse(text: &str) -> Result<SettingsFile, String> {
        let not_one = || "That isn't a Glint settings file".to_string();
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| "That isn't a Glint settings file (it isn't JSON)".to_string())?;
        let Value::Object(root) = value else {
            return Err(not_one());
        };
        if root.get("glint").and_then(Value::as_str) != Some("settings") {
            return Err(not_one());
        }
        match root.get("version").and_then(Value::as_f64) {
            Some(version) if version <= 1.0 => Ok(SettingsFile { root }),
            _ => Err("It's from a newer Glint: update this one first".to_string()),
        }
    }

    /// When it was exported, as the file says.
    pub fn exported(&self) -> Option<&str> {
        self.root.get("exported").and_then(Value::as_str)
    }

    /// The Glint version that wrote it.
    pub fn app(&self) -> Option<&str> {
        self.root.get("app").and_then(Value::as_str)
    }

    fn part_value(&self, part: Part) -> Option<&Value> {
        let key = match part {
            Part::Settings => "settings",
            Part::Pinned => "pinned",
            Part::SavedSearches => "savedSearches",
            Part::Remotes => "remotes",
            Part::History => "history",
            Part::Visits => "visits",
            Part::FolderViews => "folderViews",
            Part::Labels => "labels",
        };
        self.root.get(key)
    }

    /// How many of a part the file holds (settings: how many options Glint knows).
    pub fn count_of(&self, part: Part) -> usize {
        if part == Part::Settings {
            return known_settings(self.part_value(part)).len();
        }
        if part == Part::Labels {
            return match self.part_value(part) {
                Some(Value::Object(map)) => map.get("labels").and_then(Value::as_array).map_or(0, Vec::len),
                _ => 0,
            };
        }
        match self.part_value(part) {
            Some(Value::Array(items)) => items.len(),
            Some(Value::Object(map)) => map.len(),
            _ => 0,
        }
    }
}

/// Reads a settings file from disk. Blocks: call it from a background task.
///
/// # Errors
///
/// When `path` can't be read, is over the size a settings file can have, isn't UTF-8, or isn't a settings file: see
/// [`SettingsFile::parse`].
pub fn read_settings_file(path: &Path) -> Result<SettingsFile, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    if meta.len() > MAX_SETTINGS_FILE {
        return Err("That isn't a Glint settings file".to_string());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("couldn't read {}: {e}", path.display()))?;
    let text = String::from_utf8(bytes).map_err(|_| "That isn't a Glint settings file".to_string())?;
    SettingsFile::parse(&text)
}

/// JS's `typeof` for a JSON value.
fn js_typeof(value: &Value) -> &'static str {
    match value {
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Null | Value::Object(_) | Value::Array(_) => "object",
    }
}

/// The options a file sets that Glint knows, each of the type its default has.
fn known_settings(given: Option<&Value>) -> Map<String, Value> {
    let mut known = Map::new();
    let Some(Value::Object(given)) = given else {
        return known;
    };
    let Ok(Value::Object(defaults)) = serde_json::to_value(Settings::default()) else {
        return known;
    };
    for (key, fallback) in &defaults {
        let Some(value) = given.get(key) else { continue };
        let fits = fallback.is_null()
            || value.is_null()
            || if fallback.is_array() {
                value.is_array()
            } else {
                js_typeof(value) == js_typeof(fallback)
            };
        if fits {
            known.insert(key.clone(), value.clone());
        }
    }
    known
}

/// The objects of `value` (an array) that `keep` accepts, read as `T`.
fn list<T: serde::de::DeserializeOwned>(value: Option<&Value>, keep: impl Fn(&Map<String, Value>) -> bool) -> Vec<T> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::Object(map) if keep(map) => serde_json::from_value(item.clone()).ok(),
            _ => None,
        })
        .collect()
}

fn is_str(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(Value::is_string)
}

/// A name (a label's, an old name's, a tag) from a file: trimmed, and none that is empty, long or broken in lines.
fn clean_name(value: &Value) -> Option<String> {
    let name = value.as_str()?.trim();
    let fine = !name.is_empty() && name.chars().count() <= LONGEST_NAME && !name.contains(['\n', '\r']);
    fine.then(|| name.to_string())
}

/// The labels a file holds, each one valid, no two alike in any case, at most `MAX_LABELS`: the file is data.
fn read_labels(value: Option<&Value>) -> Vec<Label> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut out: Vec<Label> = Vec::new();
    for item in items {
        let Value::Object(map) = item else { continue };
        let Some(name) = map.get("name").and_then(clean_name) else {
            continue;
        };
        if out.len() >= MAX_LABELS || out.iter().any(|l| l.name.to_lowercase() == name.to_lowercase()) {
            continue;
        }
        // A saturating cast, then the low 24 bits: no number in a file can panic here.
        let color = map
            .get("color")
            .and_then(Value::as_f64)
            .map_or(0, |c| (saturating_u64(c) & 0xff_ffff) as u32);
        let was = match map.get("was") {
            Some(Value::Array(names)) => names.iter().filter_map(clean_name).collect(),
            _ => Vec::new(),
        };
        out.push(Label { name, color, was });
    }
    out
}

/// `existing` (or nothing when replacing) followed by the `incoming` items that `is_new` says aren't there.
fn merged<T: Clone>(existing: &[T], replace: bool, incoming: &[T], is_new: impl Fn(&[T], &T) -> bool) -> Vec<T> {
    let kept: Vec<T> = if replace { Vec::new() } else { existing.to_vec() };
    let fresh: Vec<T> = incoming.iter().filter(|n| is_new(&kept, n)).cloned().collect();
    let mut all = kept;
    all.extend(fresh);
    all
}

/// Takes `parts` of a settings file: each added to what's in `state` (what's there kept where both have it), or
/// replacing it. Returns what it did, in a few words each.
pub fn import_settings(state: &mut AppState, file: &SettingsFile, parts: &[Part], replace: bool) -> Vec<String> {
    let has = |p: Part| parts.contains(&p);
    let mut did = Vec::new();
    // The history's size follows the settings as they were before this import.
    let max_history = state.settings.max_history_items.max(10) as usize;
    let labels_here = state.settings.labels.clone();
    // A file from before the Labels part carried its labels inside its Settings part.
    let mut old_labels = None;

    if has(Part::Settings) {
        old_labels = import_settings_part(state, file, replace, &labels_here);
        did.push("settings".to_string());
    }
    if has(Part::Labels) || old_labels.is_some() {
        did.extend(import_labels(
            state,
            file,
            replace,
            labels_here,
            old_labels.as_ref(),
            has(Part::Labels),
        ));
    }
    if has(Part::Pinned) {
        did.push(import_pinned(state, file, replace));
    }
    if has(Part::SavedSearches) {
        did.push(import_saved_searches(state, file, replace));
    }
    if has(Part::Remotes) {
        did.push(import_remotes(state, file, replace));
    }
    if has(Part::History) {
        did.push(import_history(state, file, replace, max_history));
    }
    if has(Part::Visits) {
        did.extend(import_visits(state, file, replace));
    }
    if has(Part::FolderViews) {
        did.extend(import_folder_views(state, file, replace));
    }
    did
}

/// The Settings part: the file's settings laid over the current ones (or the defaults when replacing). Returns the
/// labels an old file carried inside it.
fn import_settings_part(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: &[Label],
) -> Option<Value> {
    let mut known = known_settings(file.part_value(Part::Settings));
    let old_labels = known
        .remove("labels")
        .filter(|_| file.part_value(Part::Labels).is_none());
    let base = if replace {
        Settings::default()
    } else {
        state.settings.clone()
    };
    if let Ok(Value::Object(mut all)) = serde_json::to_value(&base) {
        all.extend(known);
        if let Ok(settings) = serde_json::from_value::<Settings>(Value::Object(all)) {
            state.settings = settings;
        }
    }
    // The Settings part leaves the labels to the Labels part (or to an old file's own).
    state.settings.labels = labels_here.to_vec();
    old_labels
}

/// The Labels part (or an old file's labels from its Settings part), and with the part itself the recent tags.
/// Returns what it did when the part is there.
fn import_labels(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: Vec<Label>,
    old_labels: Option<&Value>,
    has_part: bool,
) -> Option<String> {
    let given = file.part_value(Part::Labels);
    let from_file = match old_labels {
        Some(labels) => read_labels(Some(labels)),
        None => read_labels(given.and_then(|g| g.get("labels"))),
    };
    // A file whose labels are all damaged leaves the PC's as they are.
    if !from_file.is_empty() {
        let mut all = if replace { Vec::new() } else { labels_here };
        for label in &from_file {
            if all.len() < MAX_LABELS && (replace || label_of(&all, &label.name).is_none()) {
                all.push(label.clone());
            }
        }
        state.settings.labels = all;
    }
    if !has_part {
        return None;
    }
    let tags: Vec<String> = match given.and_then(|g| g.get("recentTags")) {
        Some(Value::Array(items)) => items.iter().filter_map(clean_name).collect(),
        _ => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<String> = tags.iter().chain(state.recent_tags.iter()).cloned().collect();
    all.retain(|t| seen.insert(t.to_lowercase()));
    all.truncate(KEPT_RECENT_TAGS);
    state.recent_tags = all;
    Some(format!("{} labels", from_file.len()))
}

/// The Pinned part, with the names the sidebar shows for the pins.
fn import_pinned(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let pins: Vec<String> = match file.part_value(Part::Pinned) {
        Some(Value::Array(items)) => items.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        _ => Vec::new(),
    };
    let lower: std::collections::HashSet<String> = if replace {
        std::collections::HashSet::new()
    } else {
        state.pinned.iter().map(|p| p.to_lowercase()).collect()
    };
    let mut all = if replace { Vec::new() } else { state.pinned.clone() };
    all.extend(pins.iter().filter(|p| !lower.contains(&p.to_lowercase())).cloned());
    state.pinned = all;
    // Their names in the sidebar come along: a pin this PC has already keeps the name it has here.
    if replace {
        state.pin_names.clear();
    }
    if let Some(Value::Object(names)) = file.root.get("pinNames") {
        for (path, name) in names {
            let Some(name) = name.as_str().map(glint_model::store::clean_pin_name) else {
                continue;
            };
            let here = state
                .pinned
                .iter()
                .find(|p| p.to_lowercase() == path.to_lowercase())
                .cloned();
            if let (Some(here), false) = (here, name.is_empty())
                && pins.iter().any(|p| p.to_lowercase() == path.to_lowercase())
            {
                state.pin_names.entry(here).or_insert(name);
            }
        }
    }
    let pinned = &state.pinned;
    state.pin_names.retain(|path, _| pinned.contains(path));
    format!("{} pinned", pins.len())
}

/// The saved searches part.
fn import_saved_searches(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let searches: Vec<SavedSearch> = list(file.part_value(Part::SavedSearches), |v| {
        is_str(v, "query") && is_str(v, "folder")
    });
    state.saved_searches = merged(&state.saved_searches, replace, &searches, |kept, n| {
        !kept
            .iter()
            .any(|o| o.query == n.query && o.folder.to_lowercase() == n.folder.to_lowercase())
    });
    format!("{} saved searches", searches.len())
}

/// The Remotes part.
fn import_remotes(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    // A connection of a kind Glint no longer has reads as one with no id: it's left out.
    let remotes: Vec<RemoteConnection> = list(file.part_value(Part::Remotes), |v| {
        is_str(v, "id") && is_str(v, "name") && is_str(v, "kind")
    })
    .into_iter()
    .filter(|r: &RemoteConnection| !r.id.is_empty())
    .collect();
    state.remotes = merged(&state.remotes, replace, &remotes, |kept, n| {
        !kept.iter().any(|k| k.id == n.id)
    });
    format!("{} connections", remotes.len())
}

/// The History part: newest first, one entry per query and folder, at most `max_history`.
fn import_history(state: &mut AppState, file: &SettingsFile, replace: bool, max_history: usize) -> String {
    let history: Vec<HistoryItem> = list(file.part_value(Part::History), |v| {
        is_str(v, "query") && is_str(v, "path") && v.get("timestamp").is_some_and(Value::is_number)
    });
    let mut all: Vec<HistoryItem> = if replace { Vec::new() } else { state.history.clone() };
    all.extend(history.iter().cloned());
    // A stable sort, newest first.
    all.sort_by_key(|h| std::cmp::Reverse(h.timestamp));
    let mut seen = std::collections::HashSet::new();
    all.retain(|h| seen.insert((h.query.clone(), h.path.clone())));
    all.truncate(max_history);
    state.history = all;
    format!("{} searches in the history", history.len())
}

/// The Visits part (the ranked folders), when the file has it as an object.
fn import_visits(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<String> {
    let Some(Value::Object(given)) = file.part_value(Part::Visits) else {
        return None;
    };
    let mut visits: OrderedMap<Visit> = if replace {
        OrderedMap::new()
    } else {
        state.visits.clone()
    };
    for (path, v) in given {
        let Value::Object(v) = v else { continue };
        let (Some(count), Some(last)) = (
            v.get("count").and_then(Value::as_f64),
            v.get("last").and_then(Value::as_f64),
        ) else {
            continue;
        };
        // Saturating conversions: no value in a file can panic here.
        let (count, last) = (saturating_u64(count.max(0.0)), saturating_i64(last));
        let merged = match visits.get(path) {
            Some(here) => Visit {
                count: here.count.max(count),
                last: here.last.max(last),
            },
            None => Visit { count, last },
        };
        visits.insert(path.clone(), merged);
    }
    state.visits = visits;
    Some(format!("{} ranked folders", given.len()))
}

/// The folder views part, when the file has it as an object: a folder this PC already has a view for keeps it.
fn import_folder_views(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<String> {
    let Some(Value::Object(given)) = file.part_value(Part::FolderViews) else {
        return None;
    };
    let mut views: OrderedMap<FolderView> = if replace {
        OrderedMap::new()
    } else {
        state.folder_views.clone()
    };
    let before = views.clone();
    for (path, v) in given {
        let Value::Object(map) = v else { continue };
        if !map.get("at").is_some_and(Value::is_number) {
            continue;
        }
        let key = path.to_lowercase();
        if before.contains_key(&key) {
            continue;
        }
        if let Ok(view) = serde_json::from_value::<FolderView>(v.clone()) {
            views.insert(key, view);
        }
    }
    state.folder_views = views;
    Some(format!("{} folders' views", given.len()))
}

#[cfg(test)]
mod tests;
