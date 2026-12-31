//! Loading and saving Glint's settings and session, and the settings file of Settings → About.
//!
//! The state is JSON in `<app data dir>/state.json`. Loading happens once at start. A file that is not a saved state is
//! renamed aside (`state.corrupt-<time>.json`), never deleted. Saving is debounced, atomic and done by a worker thread
//! ([`Saver`]). The folder of a portable copy, or one that the person chose for the data, can be open in a Glint on
//! another PC, or be one that can't be written: this run then reads the file and saves nothing ([`Unsaved`]). What a
//! portable copy saves names its folders so that the next PC finds them (`glint_model::store::Travel`).
//!
//! A secondary window (`platform::secondary`) never writes the file and follows the main window's changes
//! (`follow_main`, [`apply_reloaded`]). What the main window keeps for every window, such as the pinned folders and
//! the saved searches, it doesn't change ([`try_update_app`]). What it sets for itself, such as a quick setting or the
//! search switches, is its own until the main window changes the same thing, and lasts as long as the window does.
//!
//! The live settings are held by [`crate::state`], whose `update` calls [`sync`]. The rest of the saved state lives
//! in [`Persistence`].

use crate::unheard::{Unheard, unheard};
use glint_model::location::Moves;
use glint_model::plugins::Agreed;
use glint_model::store::{AppState, PinnedSet, Session, Settings, ThemeMemory};
use glint_model::style::ThemeFile;
use gpui_kit::{App, Global};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

mod error;
mod file;
mod saver;
mod settings_file;

use error::SettingsPartError;
pub use error::{
    ExportError, ExportFileError, NotChanged, ReadSettingsError, SaveError, SettingsFileError, WriteError,
};
pub use file::{StateFile, load_from, load_read_only, state_path, sweep_scratch, write_atomic};
pub use saver::{Said, Saver};
use settings_file::settings_json;
pub use settings_file::*;

/// The saved state held by the running app (the settings in it are kept up to date with [`crate::state`]'s).
pub struct Persistence {
    app: AppState,
    /// In a secondary window, the main window's state as the window last took it, at start and from each new copy of
    /// the file: what tells the window's own changes from the main window's ([`apply_reloaded`]). None in the main
    /// window.
    follows: Option<AppState>,
    /// None when this run mustn't write the file (`unsaved`), and in a secondary window.
    saver: Option<Saver>,
    set_aside: Option<PathBuf>,
    /// Why this run saves nothing. Empty when it saves, and in a secondary window.
    unsaved: Vec<Unsaved>,
    /// Shows a save that failed ([`on_save_failed`]). Until it is set, a failure shows nothing.
    on_failed: Option<fn(&mut App, &SaveError)>,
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

/// Why the main window saves nothing in this run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    /// The file was there but couldn't be read, or wasn't a saved state and couldn't be moved aside.
    Unreadable,
    /// Another Glint has the data folder open, on another PC or in another session of Windows. It is a portable copy's,
    /// or one that the person chose.
    InUse,
    /// Such a folder can't be written.
    ReadOnly,
    /// The folder that the person chose for the data isn't there: its drive is unplugged, or its server is off.
    Missing,
}

/// The settings of a first start, which Reset goes back to: the defaults. A portable copy has no shortcut for Quick
/// search until it is given one, as it would take that of the PC's own Glint.
#[must_use]
pub fn first_settings() -> Settings {
    let mut settings = Settings::default();
    if glint_core::portable::is_portable() {
        settings.quick_shortcut = None;
    }
    settings
}

/// Start-up step after `state::init`: loads `state.json`, puts its settings in `state`, starts watching the settings
/// for changes and saves on quit. Without an app data folder nothing is loaded or saved.
pub fn init(cx: &mut App) {
    let Some(path) = state_path() else {
        glint_core::crash::note(format_args!("no app data folder; settings won't be saved"));
        if glint_core::data_folder::is_missing() {
            let first = without_file(cx, AppState::default());
            let is_told = !crate::platform::secondary::is_secondary();
            cx.set_global(Persistence {
                unsaved: is_told.then_some(Unsaved::Missing).into_iter().collect(),
                ..first
            });
        }
        return;
    };
    load(cx, &path, folder_held());
}

/// Takes the data folder for this run. None when it may be written, and in a secondary window, whose main window has
/// it.
fn folder_held() -> Option<Unsaved> {
    use glint_core::data_folder::{Hold, hold};
    if crate::platform::secondary::is_secondary() {
        return None;
    }
    match hold() {
        Hold::Held => None,
        Hold::InUse => Some(Unsaved::InUse),
        Hold::ReadOnly(error) => {
            glint_core::crash::note(format_args!("the data folder can't be written: {error}"));
            Some(Unsaved::ReadOnly)
        }
    }
}

/// [`init`] with `app` as the saved state and no file (tests): nothing is read, written or watched.
#[cfg(any(test, feature = "test-support"))]
pub fn init_with(cx: &mut App, app: AppState) {
    let held = without_file(cx, app);
    cx.set_global(held);
}

/// [`init_with`] of the defaults, in a run that saves nothing because of `why` (tests).
#[cfg(any(test, feature = "test-support"))]
pub fn init_unsaved(cx: &mut App, why: &[Unsaved]) {
    let held = without_file(cx, AppState::default());
    cx.set_global(Persistence {
        unsaved: why.to_vec(),
        ..held
    });
}

/// [`init`] with the state file at `path`, in a folder that is this run's.
pub fn init_at(cx: &mut App, path: &Path) {
    load(cx, path, None);
}

/// Loads the state file at `path`, which this run doesn't write when `folder` says why its folder isn't this run's.
fn load(cx: &mut App, path: &Path, folder: Option<Unsaved>) {
    // A secondary window reads the file and never writes it.
    let secondary = crate::platform::secondary::is_secondary();
    let loaded = if secondary || folder.is_some() {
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
    let held = without_file(cx, loaded.state);
    let unsaved: Vec<Unsaved> = if secondary {
        Vec::new()
    } else {
        folder
            .into_iter()
            .chain(loaded.keep_file.then_some(Unsaved::Unreadable))
            .collect()
    };
    // Whether this run writes the file.
    let writes = unsaved.is_empty() && !secondary;
    if writes {
        sweep_scratch(path);
    }
    let file = StateFile::new(path.to_path_buf(), loaded.travel);
    let (saver, asks, asked) = match writes.then(|| Saver::start_asking(file)) {
        Some((saver, asks, asked)) => (Some(saver), Some(asks), Some(asked)),
        None => (None, None, None),
    };
    let follow = if secondary { follow_main(cx, path) } else { None };
    cx.set_global(Persistence {
        saver,
        set_aside: loaded.set_aside,
        unsaved,
        _follow: follow,
        _asks: asks,
        ..held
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
                    Said::Failed(why) => {
                        if let Some(show) = cx.try_global::<Persistence>().and_then(|p| p.on_failed) {
                            show(cx, &why);
                        }
                    }
                });
            }
        })
        .detach();
    }

    cx.on_app_quit(save_on_quit).detach();
}

/// Puts the settings of the saved state `app` in use, and gives what holds it: without a file yet, so that nothing is
/// saved or followed.
fn without_file(cx: &mut App, mut app: AppState) -> Persistence {
    let secondary = crate::platform::secondary::is_secondary();
    if glint_core::portable::is_portable() {
        // The file may come from another PC, and Glint starts with the one on which that was turned on.
        app.settings.startup.start_with_windows = glint_core::portable::choices().start_with_windows;
    }
    let follows = secondary.then(|| app.clone());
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
    Persistence {
        app,
        follows,
        saver: None,
        set_aside: None,
        unsaved: Vec::new(),
        on_failed: None,
        _follow: None,
        _asks: None,
    }
}

/// Quitting's save: written before this returns. GPUI waits at most 200 ms for the future quitting hands it, and the
/// end of a Windows session exits the process right after, so a write left to that future could be cut short.
fn save_on_quit(cx: &mut App) -> std::future::Ready<()> {
    save_now(cx);
    std::future::ready(())
}

/// Shows each save that fails from now on with `show`. Without a saved state (no app data folder) nothing is saved,
/// so there is nothing to show.
pub fn on_save_failed(cx: &mut App, show: fn(&mut App, &SaveError)) {
    if cx.has_global::<Persistence>() {
        cx.global_mut::<Persistence>().on_failed = Some(show);
    }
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
    file::parse(&bytes).map(|(state, _)| state)
}

/// Watches `path` and takes each new copy of it ([`apply_reloaded`]), read off the UI thread. None when Windows
/// won't watch the folder (the window then keeps the settings it started with).
fn follow_main(cx: &mut App, path: &Path) -> Option<Follow> {
    let (changed_in, changed) = async_channel::unbounded::<()>();
    let changed_in = std::sync::Arc::new(changed_in);
    let weak = std::sync::Arc::downgrade(&changed_in);
    let Some(watch) = crate::platform::secondary::watch_file(path, move || {
        if let Some(changed_in) = weak.upgrade() {
            unheard(changed_in.try_send(()), Unheard::Left);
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

/// A secondary window takes the main window's new saved state `theirs`: the settings (redrawn, with the theme and the
/// language following), and the pinned folders, saved searches and the rest, which observers of [`Persistence`]
/// hear. What the window changed for itself since it last took the main window's state stays, unless the main window
/// changed the same part, and its tabs and last folder are its own. The main window takes nothing.
pub fn apply_reloaded(cx: &mut App, theirs: AppState) {
    if cx.try_global::<Persistence>().is_none_or(|p| p.follows.is_none()) {
        return;
    }
    // What the window holds is its live settings with the rest.
    sync_quietly(cx);
    let p = cx.global_mut::<Persistence>();
    let tags_before = p.app.recent_tags.clone();
    if let Some(base) = p.follows.take() {
        let mine = std::mem::take(&mut p.app);
        p.app = followed(&base, mine, theirs.clone());
        p.follows = Some(theirs);
    }
    let settings = p.app.settings.clone();
    if settings != *crate::state::settings(cx) {
        crate::state::update(cx, |live| *live = settings);
        if cfg!(debug_assertions) {
            apply_debug_overrides(cx);
        }
        sync_quietly(cx);
    }
    hand_to_keepers(cx, &tags_before);
}

/// Hands the saved state's visits and folder views to the explorer, and its recent tags to the tags' hub when they
/// are no longer `tags_before`. Each keeps a copy and saves it over the saved state's whenever it changes it, so a
/// change made to the saved state's alone, by the main window or by Settings, would come undone.
pub fn hand_to_keepers(cx: &mut App, tags_before: &[String]) {
    let Some(app) = app(cx) else { return };
    let (visits, folder_views, recent_tags) = (app.visits.clone(), app.folder_views.clone(), app.recent_tags.clone());
    if let Some(explorer) = crate::explorer::try_explorer(cx) {
        let kept = explorer.read(cx).memory().app();
        if kept.visits != visits || kept.folder_views != folder_views {
            // The explorer's own parts (the last folder and the session) stay as it has them.
            let mut memory = kept.clone();
            memory.visits = visits;
            memory.folder_views = folder_views;
            explorer.update(cx, |explorer, cx| {
                explorer.set_memory(crate::explorer::Memory::from_app_state(memory), cx);
            });
        }
    }
    if recent_tags != tags_before
        && let Some(tags) = crate::explorer::tags::try_hub(cx)
    {
        // The saved state's tags go first, in its order.
        tags.update(cx, |tags, _| tags.remember(&recent_tags));
    }
}

/// What a secondary window holds once the main window saved `theirs`, when it last took `base` and holds `mine`: the
/// main window's state, but for each part that only the window changed since `base`. A part is a field of the state,
/// one setting as it is saved, or one allowed plugin. The window's tabs and last folder are always its own. The parts
/// the main window keeps for every window ([`changes_what_main_keeps`]) are never the window's to change, so they are
/// the main window's.
fn followed(base: &AppState, mine: AppState, theirs: AppState) -> AppState {
    /// The window's part when only it changed it since `base`, else the main window's.
    fn pick<T: PartialEq>(base: &T, mine: T, theirs: T) -> T {
        if mine != *base && theirs == *base { mine } else { theirs }
    }
    let settings = followed_settings(&base.settings, &mine.settings, &theirs.settings).unwrap_or_else(|why| {
        glint_core::crash::note(format_args!(
            "a secondary window took the main window's settings over its own: {why}"
        ));
        theirs.settings.clone()
    });
    // Every part is named, so a new one has to be placed.
    let AppState {
        query,
        path,
        history,
        options,
        settings: _,
        mode,
        pinned,
        pin_names,
        quick_pins,
        pinned_files,
        saved_searches,
        remotes,
        last_folder,
        session,
        workspaces,
        pinned_sets,
        visits,
        folder_views,
        recent_tags,
        notices,
        file_dialogs,
        allowed_plugins,
        plugin_widths,
        theme_memory,
    } = mine;
    AppState {
        query: pick(&base.query, query, theirs.query),
        path: pick(&base.path, path, theirs.path),
        history: pick(&base.history, history, theirs.history),
        options: pick(&base.options, options, theirs.options),
        settings,
        mode: pick(&base.mode, mode, theirs.mode),
        pinned: pick(&base.pinned, pinned, theirs.pinned),
        pin_names: pick(&base.pin_names, pin_names, theirs.pin_names),
        quick_pins: pick(&base.quick_pins, quick_pins, theirs.quick_pins),
        pinned_files: pick(&base.pinned_files, pinned_files, theirs.pinned_files),
        saved_searches: pick(&base.saved_searches, saved_searches, theirs.saved_searches),
        remotes: pick(&base.remotes, remotes, theirs.remotes),
        last_folder,
        session,
        workspaces: pick(&base.workspaces, workspaces, theirs.workspaces),
        pinned_sets: pick(&base.pinned_sets, pinned_sets, theirs.pinned_sets),
        visits: pick(&base.visits, visits, theirs.visits),
        folder_views: pick(&base.folder_views, folder_views, theirs.folder_views),
        recent_tags: pick(&base.recent_tags, recent_tags, theirs.recent_tags),
        notices: pick(&base.notices, notices, theirs.notices),
        file_dialogs: pick(&base.file_dialogs, file_dialogs, theirs.file_dialogs),
        allowed_plugins: followed_plugins(&base.allowed_plugins, allowed_plugins, theirs.allowed_plugins),
        plugin_widths: pick(&base.plugin_widths, plugin_widths, theirs.plugin_widths),
        theme_memory: pick(&base.theme_memory, theme_memory, theirs.theme_memory),
    }
}

/// The plugins a secondary window may run once the main window saved `theirs`, when it last took `base` and holds
/// `mine`: the main window's, with those that only the window was allowed since `base`.
fn followed_plugins(
    base: &BTreeMap<String, Agreed>,
    mine: BTreeMap<String, Agreed>,
    mut theirs: BTreeMap<String, Agreed>,
) -> BTreeMap<String, Agreed> {
    for (plugin, agreed) in mine {
        let was = base.get(&plugin);
        if was != Some(&agreed) && theirs.get(&plugin) == was {
            theirs.insert(plugin, agreed);
        }
    }
    theirs
}

/// The settings a secondary window uses once the main window saved `theirs`, when it last took `base` and uses
/// `mine`: the main window's, but for each setting, as it is saved, that only the window changed since `base`.
///
/// # Errors
///
/// When the settings can't be turned into JSON, or read back from it.
fn followed_settings(base: &Settings, mine: &Settings, theirs: &Settings) -> Result<Settings, SettingsPartError> {
    if mine == base {
        return Ok(theirs.clone());
    }
    let (base, mine) = (settings_json(base)?, settings_json(mine)?);
    let mut merged = settings_json(theirs)?;
    let parts: std::collections::BTreeSet<&String> = base.keys().chain(mine.keys()).collect();
    for part in parts {
        let (was, now) = (base.get(part), mine.get(part));
        if now != was && merged.get(part) == was {
            match now {
                Some(value) => merged.insert(part.clone(), value.clone()),
                // A setting saved only when it has a value.
                None => merged.remove(part),
            };
        }
    }
    serde_json::from_value(serde_json::Value::Object(merged)).map_err(SettingsPartError::Decode)
}

/// The settings that taking `put` back gives: those of `before`, but for each one that was changed since, which stays as
/// it is in `live`.
#[must_use]
pub fn settings_taken_back(put: &Settings, before: &Settings, live: &Settings) -> Settings {
    followed_settings(put, before, live).unwrap_or_else(|_| before.clone())
}

/// The look that is saved while another is only tried on ([`hold_look`]).
#[derive(Default)]
pub struct HeldLook(Option<ThemeFile>);

impl Global for HeldLook {}

/// Saves `look` from now on, whatever look there is: that one is only tried on, and should Glint end meanwhile, it starts
/// with this one again. `None`: the look there is, which stays.
pub fn hold_look(cx: &mut App, look: Option<ThemeFile>) {
    cx.set_global(HeldLook(look));
    sync(cx);
}

/// The look that is saved while another is only tried on. `None` while the one there is stays.
pub fn held_look(cx: &App) -> Option<&ThemeFile> {
    cx.try_global::<HeldLook>()?.0.as_ref()
}

/// Copies the live settings into the saved state; true if they had changed.
fn sync_quietly(cx: &mut App) -> bool {
    let mut live = crate::state::settings(cx).clone();
    if let Some(look) = held_look(cx) {
        look.put_on(&mut live);
    }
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

/// The tabs that the main window had open when it last saved its state, in a secondary window that follows it. `None`
/// in the main window, whose tabs the explorer has.
pub fn main_session(cx: &App) -> Option<&Session> {
    cx.try_global::<Persistence>()?.follows.as_ref()?.session.as_ref()
}

/// Changes the saved state (pinned folders, history, the session...) and saves soon. For the settings use
/// [`crate::state::update`] instead.
///
/// # Errors
///
/// [`NotChanged::NoSavedState`] without a saved state, and [`NotChanged::SecondaryWindow`] in a secondary window for a
/// change to what the main window keeps. Then nothing is changed.
pub fn try_update_app(cx: &mut App, change: impl FnOnce(&mut AppState)) -> Result<(), NotChanged> {
    try_update_app_if(cx, |app| {
        change(app);
        true
    })
    .map(drop)
}

/// [`try_update_app`] for a change whose refusal is noted in the log (once a run) and not told: a change the person
/// didn't ask for, such as a search kept in the history.
pub fn update_app(cx: &mut App, change: impl FnOnce(&mut AppState)) {
    if let Err(why) = try_update_app(cx, change) {
        note_refused(why);
    }
}

/// [`try_update_app`] for a change that may find nothing to do: `change` says whether it changed anything, and the
/// state is saved only then. Ok(true) when it did.
///
/// # Errors
///
/// As [`try_update_app`]'s.
fn try_update_app_if(cx: &mut App, change: impl FnOnce(&mut AppState) -> bool) -> Result<bool, NotChanged> {
    let Some(p) = cx.try_global::<Persistence>() else {
        return Err(NotChanged::NoSavedState);
    };
    if p.follows.is_some() {
        // A secondary window tries the change on a copy, and takes it when it keeps to the window's own parts.
        let mut after = p.app.clone();
        if !change(&mut after) {
            return Ok(false);
        }
        if changes_what_main_keeps(&p.app, &after) {
            return Err(NotChanged::SecondaryWindow);
        }
        cx.global_mut::<Persistence>().app = after;
        return Ok(true);
    }
    let p = cx.global_mut::<Persistence>();
    if !change(&mut p.app) {
        return Ok(false);
    }
    if let Some(saver) = &p.saver {
        saver.changed();
    }
    Ok(true)
}

/// The places kept in the saved state go along to where the items in `moves` are now. In a secondary window they stay, as
/// the main window keeps them.
pub(crate) fn follow(cx: &mut App, moves: &Moves) {
    if let Err(why) = try_update_app_if(cx, |app| app.follow(moves)) {
        note_refused(why);
    }
}

/// Whether anything that is saved is of the folder at `path` or of what is in it, other than what `back` would take away.
pub(crate) fn knows(cx: &App, path: &Path, back: &Moves) -> bool {
    let away = Moves::from_iter([(path, "")]);
    app(cx).cloned().is_some_and(|mut app| {
        app.follow(back);
        app.follow(&away)
    })
}

/// Whether `after` changes, past `before`, what the main window keeps for every window: all but a secondary window's
/// own parts, which are its last search and the search switches, the views and visits of its folders, its tabs, its last
/// folder, the plugins it was allowed to run and how wide their dialogs are. A secondary window keeps those as long as it
/// is open.
fn changes_what_main_keeps(before: &AppState, after: &AppState) -> bool {
    // Every part is named, so a new one has to be placed.
    let AppState {
        query: _,
        path: _,
        options: _,
        mode: _,
        visits: _,
        folder_views: _,
        last_folder: _,
        session: _,
        allowed_plugins: _,
        plugin_widths: _,
        history,
        settings,
        pinned,
        pin_names,
        quick_pins,
        pinned_files,
        saved_searches,
        remotes,
        workspaces,
        pinned_sets,
        recent_tags,
        notices,
        file_dialogs,
        theme_memory,
    } = after;
    *history != before.history
        || *settings != before.settings
        || *pinned != before.pinned
        || *pin_names != before.pin_names
        || *quick_pins != before.quick_pins
        || *pinned_files != before.pinned_files
        || *saved_searches != before.saved_searches
        || *remotes != before.remotes
        || *workspaces != before.workspaces
        || *pinned_sets != before.pinned_sets
        || *recent_tags != before.recent_tags
        || *notices != before.notices
        || *file_dialogs != before.file_dialogs
        || *theme_memory != before.theme_memory
}

/// Notes in the log that a change to the saved state wasn't made, once a run: the window says nothing of it.
fn note_refused(why: NotChanged) {
    static NOTED: AtomicBool = AtomicBool::new(false);
    // Without a saved state, start-up has said that nothing is kept.
    if why == NotChanged::SecondaryWindow && !NOTED.swap(true, Ordering::Relaxed) {
        glint_core::crash::note(format_args!("a change to the saved state wasn't made: {why}"));
    }
}

/// Whether the notice `key` is new for `value`, remembered across runs: `"offer-instant-search"` with `"1"` is shown
/// once ever, `"service-update-notice"` with the app's version once per version. True without a saved state (a notice
/// can repeat; that beats never showing it). False in a secondary window, as the main window shows each notice and
/// remembers it.
pub fn first_notice(cx: &mut App, key: &str, value: &str) -> bool {
    match try_update_app_if(cx, |app| app.first_notice(key, value)) {
        Ok(new) => new,
        Err(NotChanged::NoSavedState) => true,
        Err(NotChanged::SecondaryWindow) => false,
    }
}

/// The sets of folders pinned in the sidebar, in their order.
pub fn pinned_sets(cx: &App) -> &[PinnedSet] {
    app(cx).map_or(&[], |app| &app.pinned_sets)
}

/// Changes the pinned sets with `change` (saved soon), which gives what came of it. None where a window can't: a
/// secondary one keeps the main window's.
pub fn change_pinned_sets<T>(cx: &mut App, change: impl FnOnce(&mut AppState) -> T) -> Option<T> {
    let mut came = None;
    let changed = try_update_app_if(cx, |app| {
        let before = app.pinned_sets.clone();
        came = Some(change(app));
        app.pinned_sets != before
    });
    if let Err(why) = changed {
        note_refused(why);
        return None;
    }
    came
}

/// The tags used lately, most recent first, as kept between runs.
pub fn recent_tags(cx: &App) -> Vec<String> {
    app(cx).map(|app| app.recent_tags.clone()).unwrap_or_default()
}

/// Keeps the tags used lately (saved soon). A secondary window keeps the main window's.
pub fn set_recent_tags(cx: &mut App, tags: Vec<String>) {
    let kept = try_update_app_if(cx, |app| {
        if app.recent_tags == tags {
            false
        } else {
            app.recent_tags = tags;
            true
        }
    });
    if let Err(why) = kept {
        note_refused(why);
    }
}

/// What is remembered of the themes: the favorites, and those worn lately.
pub fn theme_memory(cx: &App) -> ThemeMemory {
    app(cx).map(|app| app.theme_memory.clone()).unwrap_or_default()
}

/// Changes what is remembered of the themes with `change` (saved soon). A secondary window keeps the main window's.
pub fn change_theme_memory(cx: &mut App, change: impl FnOnce(&mut ThemeMemory)) {
    let changed = try_update_app_if(cx, |app| {
        let before = app.theme_memory.clone();
        change(&mut app.theme_memory);
        app.theme_memory != before
    });
    if let Err(why) = changed {
        note_refused(why);
    }
}

/// Where the state file that wasn't a saved state was moved to at start, if there was one.
pub fn corrupt_file_set_aside(cx: &App) -> Option<&Path> {
    cx.try_global::<Persistence>().and_then(|p| p.set_aside.as_deref())
}

/// Why this run leaves the state file alone and saves nothing: each reason there is. Empty when it saves, and in a
/// secondary window.
pub fn unsaved(cx: &App) -> &[Unsaved] {
    cx.try_global::<Persistence>().map_or(&[], |p| &p.unsaved)
}

fn save_soon(cx: &App) {
    if let Some(p) = cx.try_global::<Persistence>()
        && let Some(saver) = &p.saver
    {
        saver.changed();
    }
}

/// Writes the state now and waits for it, a few seconds at most: for quitting, and for places that exit without
/// going through GPUI's quit. Blocks: call it from a background thread or just before the process ends.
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
