//! Starting up and keeping the outside world in step: the first folders, the saved session, the watches on the folders
//! on screen and the hints for the next start.
//!
//! Not here (they belong to the window or to other parts): the remotes start, the instant-search
//! index check, the jump list and taskbar thumbnail buttons, the New menu's kinds and the copy queue. (The gallery's
//! folders go to core from the model.) `init_explorer` takes the folders the app was started with as an argument; the
//! launch module reads them.

use super::model::{DualView, Explorer, Prefs};
use super::nav::{Walk, Walking, navigate_in};
use super::saved_sets::open_list;
use super::sets::TabSet;
use super::source::Effect;
use super::tab::Tab;
use super::types::{ExplorerEvent, LaunchTarget, NavOptions, Notice, Pane, TabId};
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use glint_model::store::{Session, StartFolder};
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

/// The folders shown are told to the next start this long after they last changed.
const HINT_AFTER: Duration = Duration::from_millis(1500);

impl Explorer {
    /// Asks Windows where Home, Desktop and the other known folders are, now: the first folder waits for the
    /// answer ([`Explorer::init_explorer`]), and asked as the app starts it is there by the time the window is.
    /// Optional; without it they are asked when the first folders are.
    pub fn read_ahead_for_start(&mut self) {
        if !self.startup.initialized && self.known_reading.is_none() {
            self.known_reading = Some(self.source.known_folders());
        }
    }

    /// Opens the first folders: last time's tabs or the start folder, and any the app was started with. The task
    /// resolves once they are all open.
    ///
    /// Call it once, after [`Explorer::set_memory`] (the saved last folder and session) and with the
    /// launch module's targets: folders from File Explorer, a double-click or the command line, each in a tab.
    /// Drives and known folders are read first and don't hold up the first folder, except that the known
    /// folders (Home) are found before it opens.
    #[must_use = "dropping the task cancels start-up; `.detach()` it to let it run"]
    pub fn init_explorer(&mut self, launch: Vec<LaunchTarget>, cx: &mut Context<Self>) -> Task<()> {
        // Once: a second call has nothing to start.
        if std::mem::replace(&mut self.startup.initialized, true) {
            return Task::ready(());
        }
        // Drives fill in when they answer; a sleeping network drive mustn't hold up the first folder.
        self.refresh_drives(cx).detach();
        let known = self.known_reading.take().unwrap_or_else(|| self.source.known_folders());
        cx.spawn(async move |this, cx| {
            let known = known.await;
            glint_core::startup::mark("known folders");
            let opened = this.update(cx, |this, cx| {
                this.known = known.into();
                this.push_gallery_folders(cx);
                cx.emit(ExplorerEvent::KnownFoldersChanged);
                this.begin(&launch, cx)
            });
            let Ok(opened) = opened else {
                return;
            };
            match opened {
                Start::Tabs(ids) => {
                    // All at once, none waiting on another.
                    let mut opening = Vec::new();
                    for id in ids {
                        if let Ok(task) = this.update(cx, |this, cx| this.open_tab(id, cx)) {
                            opening.push(task);
                        }
                    }
                    for task in opening {
                        task.await;
                    }
                }
                Start::Folder { start, silent, home } => {
                    let first = this.update(cx, |this, _| this.active_tab_id()).unwrap_or(TabId(0));
                    let options = NavOptions {
                        silent,
                        ..NavOptions::in_tab(first)
                    };
                    if navigate_in(&this, cx, start, options).await == Walk::Failed
                        && navigate_in(&this, cx, home, NavOptions::in_tab(first)).await == Walk::Failed
                    {
                        navigate_in(&this, cx, Location::Place(Place::ThisPc), NavOptions::in_tab(first)).await;
                    }
                }
            }
            glint_core::startup::mark("first folders open");
            this.update(cx, |this, cx| {
                this.startup.restored = true;
                this.save_session(cx);
            })
            .ok();
        })
    }

    /// Sets up the tabs the app starts with, and says which folders to open (the first half of `init`).
    fn begin(&mut self, launch: &[LaunchTarget], cx: &mut Context<Self>) -> Start {
        let before = self.active_pane;
        let prefs = Prefs::read(cx);
        let home = self.home_folder();
        let session = self.memory.session().cloned();
        let restored = match session {
            Some(session) if prefs.restore_tabs && self.restore_session(&session) => {
                self.remember_closed_tabs(&session.closed, cx);
                true
            }
            _ => false,
        };
        let start = if restored {
            let last = self.place_outside_tabs(launch, cx);
            self.show_on_start(last);
            Start::Tabs(self.visible_tabs())
        } else if let Some((first, rest)) = launch.split_first() {
            // The first one instead of the start folder.
            let id = self.active_tab_id();
            let tab = Tab::blank(id, first.path.clone(), first.select.as_deref());
            self.tabs.insert(id, tab.shown_as(self.view_setting.usual(), None));
            let last = self.place_outside_tabs(rest, cx);
            self.show_on_start(last);
            Start::Tabs(self.visible_tabs())
        } else {
            self.startup.start_tab = Some(self.active_tab_id());
            let start = self.start_folder(&prefs);
            Start::Folder {
                // One that the person picked and that is gone is told about.
                silent: start != home && prefs.start_folder != StartFolder::Picked,
                start,
                home,
            }
        };
        cx.emit(ExplorerEvent::TabsChanged);
        self.tell_of_keyboard(before, cx);
        cx.notify();
        start
    }

    /// The folder that Glint opens on, as Settings say.
    fn start_folder(&self, prefs: &Prefs) -> Location {
        match (prefs.start_folder, self.memory.last_folder()) {
            (StartFolder::ThisPc, _) => Location::Place(Place::ThisPc),
            (StartFolder::Recent, _) => Location::Place(Place::Recent),
            (StartFolder::Last, Some(last)) => last,
            (StartFolder::Picked, _) if !prefs.picked_start_folder.as_os_str().is_empty() => {
                Location::from_path(&prefs.picked_start_folder)
            }
            _ => self.home_folder(),
        }
    }

    /// The window was closed and Glint goes on in the tray. Unless Settings have the tabs reopened, the window comes back
    /// as it starts (#172): with the start folder alone. Ctrl+Shift+T brings back the tabs that were open.
    ///
    /// Call it once the window is out of sight, or it shows the start folder as it closes.
    pub fn start_over(&mut self, cx: &mut Context<Self>) {
        let prefs = Prefs::read(cx);
        if prefs.restore_tabs || !self.startup.restored || self.choosing.is_some() {
            self.startup.start_tab = None;
            return;
        }
        let before = self.before();
        let start = self.start_folder(&prefs);
        // Where each tab was, for Ctrl+Shift+T, which brings back the one in front first.
        let front = self.lead_of(self.active_tab_id());
        let mut were: Vec<(TabId, (usize, usize))> = Vec::new();
        for (list, pane) in self.lists.iter().filter_map(|&list| self.panes.get(list)).enumerate() {
            were.extend(pane.tabs.iter().enumerate().map(|(index, &id)| (id, (list, index))));
        }
        were.sort_by_key(|(id, _)| *id == front);
        let mut sets = std::mem::take(&mut self.sets);

        let id = self.new_tab_id();
        let tab = Tab::blank(id, start.clone(), None).shown_as(self.view_setting.usual(), None);
        self.tabs.insert(id, tab);
        self.dual_view = DualView::default();
        self.put_lists_back(vec![Pane::of(id)], HashMap::new(), &Session::default());
        for (old, was) in were {
            let set = sets.remove(&old);
            // The new tab shows it already.
            let is_start = set.is_none() && self.tabs.get(&old).is_some_and(|tab| tab.location.same(&start));
            if is_start {
                let held = self.tabs.remove(&old);
                self.let_tab_go(old, held, cx);
            } else {
                self.let_listed_go(old, set, was, cx);
            }
        }
        self.startup.start_tab = Some(id);
        self.settle(&before, cx);
    }

    /// Puts back last time's tabs and panes; each folder opens when its tab is first shown. `false` if there's
    /// nothing to restore.
    pub(super) fn restore_session(&mut self, session: &Session) -> bool {
        let (mut tabs, mut sets) = (HashMap::new(), HashMap::new());
        let mut panes = Vec::new();
        for saved in session.panes.iter().filter(|p| !p.paths.is_empty()).take(2) {
            let opened = open_list(saved, |wanted| {
                let id = self.new_tab_id();
                let usual = self.view_setting.usual_of(wanted.view);
                let tab = Tab::blank(id, wanted.location.clone(), None).shown_as(usual, wanted.tiles);
                tabs.insert(id, tab);
                id
            });
            if let Some((pane, its)) = opened {
                panes.push(pane);
                sets.extend(its);
            }
        }
        if panes.is_empty() {
            return false;
        }
        self.tabs = tabs;
        self.put_lists_back(panes, sets, session);
        true
    }

    /// Opens a tab's folder for the first time; if it's gone, the nearest parent that's there, else This PC with the
    /// folder under Back. A place that won't open gives way to Home. The first attempt starts at once, so a navigation
    /// the caller starts right after wins over it.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub(super) fn open_tab(&mut self, id: TabId, cx: &mut Context<Self>) -> Task<()> {
        // Shown as the folder is kept from the first frame on: a grid doesn't begin as an empty list.
        let kind = self.kind_of(id);
        self.update_tab(id, |t| t.kind = kind);
        self.show_as_kept(id, None, cx);
        let location = self.tabs.get(&id).map(|t| t.location.clone()).unwrap_or_default();
        let home = self.home_folder();
        let first = (!location.is_this_pc()).then(|| self.begin_walk(id, location.clone(), silently(id), cx));
        cx.spawn(async move |this, cx| open_tab_walk(&this, cx, id, location, home, first).await)
    }

    /// Records each pane's tabs for the next start. Only once start-up has restored them.
    pub(super) fn save_session(&mut self, cx: &mut Context<Self>) {
        if !self.startup.restored {
            return;
        }
        let now = Session {
            closed: self.closed_kept(),
            ..self.session_now()
        };
        if self.memory.set_session(now) {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
        self.keep_pinned(cx);
    }

    /// The panes and their tabs as they are now, for the next start or a workspace.
    pub(super) fn session_now(&self) -> Session {
        let lists = self.lists.iter().filter_map(|&list| self.panes.get(list));
        let list = self.list_of(self.active_pane);
        Session {
            dual: self.dual_view.shown,
            active_pane: self.lists.iter().position(|&here| here == list).unwrap_or(0),
            panes: lists.map(|pane| self.saved_list(pane)).collect(),
            mosaic: self.arranged_saved(),
            closed: Vec::new(),
        }
    }

    /// Takes the lists of tabs of a session or a workspace, `panes` with the `sets` among them, and puts on screen what
    /// it has there. The tabs are there already.
    pub(super) fn put_lists_back(&mut self, panes: Vec<Pane>, sets: HashMap<TabId, TabSet>, session: &Session) {
        self.lists = (0..panes.len()).collect();
        self.panes = panes;
        self.sets = sets;
        self.visited.clear();
        self.dual_view = DualView {
            shown: session.dual && self.lists.len() == 2,
            ..self.dual_view
        };
        self.arrange_as_saved(session.mosaic.as_ref());
        for list in self.lists().to_vec() {
            self.bring_out(list);
        }
        self.lay_out();
        let list = self
            .lists()
            .get(session.active_pane)
            .copied()
            .unwrap_or_else(|| self.main_list());
        let front = self.panes.get(list).map_or(TabId(0), |pane| pane.active);
        let active = self.sets.get(&front).map_or(front, |set| set.active);
        let pane = self.pane_showing(active).unwrap_or(list);
        self.give_keyboard(pane);
    }

    /// Watches the folders on screen, and only those: a tab out of sight is re-read when it's
    /// shown. A folder changing raises core's "dir-changed", which `reload_folder` answers, and the Columns view for
    /// the folder above a tab's.
    pub(super) fn sync_watches(&mut self) {
        self.watch_shown(false);
    }

    /// Someone is back at the window: what is on screen is looked at again. Windows can have stopped telling of a
    /// folder without a word, and never tells of a USB stick, which isn't watched, or the Recycle Bin. Nor does anything
    /// tell of Recent, which has what was opened in another window or another program meanwhile.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.watch_shown(true);
        self.folder_icons.look_again();
        self.reload_recycle_bins(cx);
        self.reload_recents(cx);
        // Measuring stopped while the window was put away.
        self.size_network_folders(cx);
    }

    fn watch_shown(&mut self, again: bool) {
        let _span = crate::perf::span("sync watches");
        let mut folders: Vec<(String, PathBuf)> = Vec::new();
        for id in self.visible_tabs() {
            let Some(tab) = self.tabs.get(&id).filter(|tab| tab.listing.is_some()) else {
                continue;
            };
            for folder in [tab.watched_folder(), tab.watched_above()].into_iter().flatten() {
                // Two panes on one folder, in any case, share a watcher.
                let key = into_text(folder).to_lowercase();
                let folder = folder.to_path_buf();
                // A repeated key keeps its place and takes the later value.
                match folders.iter_mut().find(|(k, _)| *k == key) {
                    Some(slot) => slot.1 = folder,
                    None => folders.push((key, folder)),
                }
            }
        }
        let key = folders.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join("|");
        if key == self.watching && !again {
            return;
        }
        // If there was no window to watch for yet, the key stays as it was and the next change asks again.
        if self
            .source
            .watch(folders.into_iter().map(|(_, folder)| folder).collect(), again)
        {
            self.watching = key;
        }
    }

    /// The folders shown in the panes now go to Rust, for the next start to read ahead (`startup_hint`), a
    /// moment after they last changed.
    pub(super) fn hint_startup(&mut self, cx: &mut Context<Self>) {
        // The next start opens the main window's tabs, whatever another window shows.
        if crate::platform::secondary::is_secondary() {
            return;
        }
        // glint-core reads the folders ahead by their text.
        let paths: Vec<String> = self
            .visible_tabs()
            .into_iter()
            .filter_map(|id| self.tabs.get(&id))
            .filter_map(|t| match &t.location {
                Location::Disk(path) => Some(into_text(path)),
                Location::Archive { .. } | Location::Device(_) | Location::Place(_) => None,
            })
            .collect();
        let key = (paths.join("\n"), self.on_disk_wanted);
        if key == self.hinted {
            return;
        }
        self.hinted = key;
        // Replacing the task cancels the older wait, as clearTimeout did.
        self.hint_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HINT_AFTER).await;
            this.update(cx, |this, _| this.source.effect(Effect::StartupHint(paths)))
                .ok();
        }));
    }

    /// The folder shown goes to Rust, for Ctrl+Alt+G or Ctrl+G in a file dialog (`report_folder`).
    pub(super) fn report_folder(&mut self) {
        let Location::Disk(path) = self.current_location() else {
            return;
        };
        // glint-core names the folder to file dialogs as text.
        let path = into_text(path);
        if path != self.reported_folder {
            self.reported_folder.clone_from(&path);
            self.source.effect(Effect::ReportFolder(path));
        }
    }

    /// The first folder painted after Glint started: the bench harness's cold start. The file list calls it after it
    /// first draws a listing; only the first call counts, and it does nothing unless `GLINT_BENCH_START` is set (see
    /// `startup.rs` in core).
    pub fn first_folder_painted(&mut self) {
        if self.startup.first_painted {
            return;
        }
        self.startup.first_painted = true;
        self.source.effect(Effect::BenchFirstFolder);
    }
}

/// What to open at start.
enum Start {
    /// These tabs, each at its own folder.
    Tabs(Vec<TabId>),
    /// The start folder in the first tab; Home, then This PC, if it won't open.
    Folder {
        start: Location,
        silent: bool,
        home: Location,
    },
}

/// Options for the quiet attempts of opening a tab for the first time.
fn silently(id: TabId) -> NavOptions {
    NavOptions {
        silent: true,
        ..NavOptions::in_tab(id)
    }
}

/// The rest of `open_tab`: the folder (`first`, already under way), else the nearest parent that's there, else This PC,
/// saying so. In place of a place that won't open: Home, else This PC.
async fn open_tab_walk(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    id: TabId,
    location: Location,
    home: Location,
    first: Option<Walking>,
) {
    let mut first = first;
    if !location.is_this_pc() {
        let mut at = location.clone();
        while !at.is_this_pc() {
            let walk = match first.take() {
                Some(walking) => walking.finish(this, cx).await,
                None => navigate_in(this, cx, at.clone(), silently(id)).await,
            };
            // Opened, or the person opened something else here meanwhile.
            if walk != Walk::Failed {
                return;
            }
            if !this.update(cx, |this, _| this.tabs.contains_key(&id)).unwrap_or(false) {
                return;
            }
            at = at.parent();
        }
        if location.is_folder_path() {
            // Nothing of its drive is there. Back leads to it once that is plugged in, as when it goes while Glint runs.
            this.update(cx, |this, cx| {
                this.update_tab(id, |tab| {
                    let left = tab.visit();
                    tab.leave_for_new(left);
                });
                cx.emit(ExplorerEvent::Notice(Notice::NoLongerAvailable {
                    // The notice names the folder as text.
                    path: location.text().into_owned(),
                }));
            })
            .ok();
        } else if navigate_in(this, cx, home, silently(id)).await != Walk::Failed {
            return;
        }
    }
    navigate_in(this, cx, Location::Place(Place::ThisPc), NavOptions::in_tab(id)).await;
}
