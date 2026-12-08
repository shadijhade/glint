//! Loading and saving Glint's settings and session, and the settings file of Settings → About (Export and Import).
//!
//! The state is JSON (`glint_model::store::persisted_json`), kept in one file: `<app data dir>/state.json`. Rules:
//!
//! - Loading happens once at start. A missing or unreadable file gives the defaults; a file that is not a
//!   saved state is renamed aside (`state.corrupt-<time>.json`), never deleted, and the defaults are used.
//! - Saving is debounced (about 500 ms after the last change), atomic (a temp file in the same folder,
//!   renamed over the old one) and done by a worker thread, never the UI thread. The app quitting flushes.
//!
//! A secondary window (a second Glint.exe process, `platform::secondary`) keeps nothing of its own: it loads the
//! file without moving a bad one aside, never writes it (no [`Saver`]), starts without last time's session or last
//! folder, and follows the main window's changes: [`follow_main`] watches `state.json` and [`apply_reloaded`] takes a
//! new copy of it.
//!
//! The live settings are held by [`crate::state`]; the rest of the saved state (pinned folders, history, the
//! session...) lives here, in [`Persistence`]. [`init`] loads and hands the settings to `state`, whose
//! `update` calls [`sync`] after every change, so changed settings are saved soon.

use glint_model::store::AppState;
use gpui_kit::{App, Global};
use std::path::{Path, PathBuf};

mod error;
mod file;
mod saver;
mod settings_file;

use file::saved_state;
pub use file::{load_from, load_read_only, state_path, write_atomic};
pub use saver::{Said, Saver};
pub use settings_file::*;

/// The saved state held by the running app (the settings in it are kept up to date with [`crate::state`]'s).
pub struct Persistence {
    app: AppState,
    /// None when this run mustn't write the file ([`file::Loaded::keep_file`]), and in a secondary window.
    saver: Option<Saver>,
    set_aside: Option<PathBuf>,
    /// This run saves nothing, because the file was there but couldn't be read or moved aside
    /// ([`file::Loaded::keep_file`]).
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
                    Said::Failed(why) => crate::startup::notify_save_failed(cx, why.to_string()),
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

#[cfg(test)]
mod tests;
