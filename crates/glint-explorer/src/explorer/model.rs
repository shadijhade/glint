//! The `Explorer` entity: panes, tabs, drives, known folders and the derived getters.
//!
//! The behaviour (navigating, tabs, selection, opening…) is in the sibling files as more `impl Explorer`
//! blocks; this file is the data and the plumbing they share: the settings snapshot, the rows rebuild, the
//! central `changed` hook and the handling of core's events.

use super::actions::ActionState;
use super::archive::ArchiveState;
use super::choose::Choosing;
use super::compare::CompareState;
use super::find::Searching;
use super::folder_icons::FolderIcons;
use super::freeze::Freezes;
use super::memory::Memory;
use super::mosaic::side_by_side;
use super::ops_state::OpsState;
use super::passwords::Forgetting;
use super::rows::{RowCells, RowFileMarks, RowFileMedia, RowSpec, Rows, build_rows, build_rows_while};
use super::sets::TabSet;
use super::source::{Fut, Source};
use super::tab::Tab;
use super::types::{Drive, ExplorerEvent, KnownFolder, KnownId, ListError, Listed, Pane, TabId, ViewMode, tab_name};
use super::view_mode::{Usual, ViewSetting};
use crate::core_bridge::{self, CoreEvent};
use crate::i18n::{self, Spoken};
use crate::state::UiState;
use glint_core::shell::Mover;
use glint_model::columns::{ColumnId, FolderKind, FolderPlace, folder_kind_of, with_on_disk};
use glint_model::entries::{FileEntry, FoldersAt, Sort, SortKey, ready_query};
use glint_model::format::now_ms;
use glint_model::grid::{GridRoom, TileSize};
use glint_model::groups::{Folds, GroupBy};
use glint_model::location::{Location, Place};
use glint_model::mosaic::Mosaic;
use glint_model::paths::{into_text, same_path};
use glint_model::plugins::{OfPlugin, Plugin};
use glint_model::store::{FolderViewPatch, Settings, StartFolder};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, EntityId, EventEmitter, Subscription, Task, WeakEntity};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Listings with more entries than this are sorted on a background thread rather than on the UI thread.
pub(super) const ROWS_IN_BACKGROUND: usize = 5_000;
/// How long a flashed path stays highlighted.
const FLASH_FOR: Duration = Duration::from_millis(1200);

/// A folder of a tab: what its tab is made of when it comes back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ClosedFolder {
    /// The tab it had.
    pub id: TabId,
    pub location: Location,
    pub usual: Usual,
    pub tiles: Option<TileSize>,
}

impl ClosedFolder {
    /// What `tab` is made of.
    pub(super) fn of(tab: &Tab) -> Self {
        Self {
            id: tab.id,
            location: tab.location.clone(),
            usual: tab.usual,
            tiles: tab.tiles,
        }
    }

    /// The folder as a new tab `id`.
    pub(super) fn tab(&self, id: TabId) -> Tab {
        Tab::blank(id, self.location.clone(), None).shown_as(self.usual, self.tiles)
    }
}

/// A tab Ctrl+Shift+T can bring back.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ClosedTab {
    /// Its folder, or those of its set.
    pub folders: Vec<ClosedFolder>,
    /// How they were laid out, each by its number in `folders`.
    pub laid: Mosaic<usize>,
    /// The number of the one that was in the list, and of the one that had the keyboard.
    pub own: usize,
    pub active: usize,
    /// The pinned set that it was.
    pub pin: Option<String>,
    pub was: Was,
}

/// Where a closed tab was.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Was {
    /// In the first list or the second (0 or 1), at this place.
    Listed { list: usize, index: usize },
    /// A folder of a set that went on without it: the tab it had, and the set's folders with it still among them.
    Tiled { id: TabId, laid: Mosaic<TabId> },
}

impl ClosedTab {
    /// One folder.
    pub(super) fn folder(folder: ClosedFolder, was: Was) -> Self {
        Self {
            folders: vec![folder],
            laid: Mosaic::of(0),
            own: 0,
            active: 0,
            pin: None,
            was,
        }
    }

    /// The id it had, or with several folders the first of them: it is told from the others by that.
    pub(super) fn id(&self) -> Option<TabId> {
        self.folders.first().map(|folder| folder.id)
    }
}

/// The few settings the explorer reads, taken in one go (so no code path reads a global that a test or an
/// early start hasn't made: without `UiState` the defaults apply).
#[derive(Clone, Debug)]
pub(super) struct Prefs {
    pub list: ListPrefs,
    pub list_columns: Vec<ColumnId>,
    pub restore_tabs: bool,
    pub start_folder: StartFolder,
    pub picked_start_folder: PathBuf,
    /// Copies and moves go to Glint's copy queue rather than Windows' dialog.
    pub copy_queue: bool,
    /// Who moves items that don't go to the queue.
    pub mover: Mover,
    pub find: FindPrefs,
    /// Names and globs a search inside files skips.
    pub inside_exclusions: Vec<String>,
    /// The most matching lines a search inside files keeps; none for no limit.
    pub inside_max_results: Option<u64>,
    pub compare: ComparePrefs,
}

/// How a folder's items are arranged and which are shown.
#[derive(Clone, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each is a switch of its own in the settings"
)]
pub(super) struct ListPrefs {
    pub folders_at: FoldersAt,
    pub show_hidden: bool,
    pub per_folder_views: bool,
    pub group_by: GroupBy,
    /// Downloads is grouped by date where nothing was chosen for it.
    pub group_downloads: bool,
    pub sort: Sort,
    /// Lists can say what is taken up on the disk.
    pub on_disk: bool,
}

/// How searches by name go about it.
#[derive(Clone, Debug)]
pub(super) struct FindPrefs {
    /// Searches by name follow .gitignore files (fd's alone).
    pub respect_ignore: bool,
    /// Names and globs a search skips.
    pub exclusions: Vec<String>,
    /// The most results a search keeps; none for no limit.
    pub max_results: Option<u64>,
}

/// What Compare panes looks at beyond names.
#[derive(Clone, Copy, Debug)]
pub(super) struct ComparePrefs {
    /// Compare panes goes into the subfolders too (the compare bar's options).
    pub subfolders: bool,
    /// Compare panes reads the files' contents, not only their sizes and dates.
    pub contents: bool,
}

/// Who copies and moves items, as Settings say.
pub(super) fn mover(settings: &Settings) -> Mover {
    if settings.transfers.fast {
        Mover::Glint
    } else {
        Mover::Windows
    }
}

impl Prefs {
    fn of(settings: &Settings) -> Prefs {
        Prefs {
            list: ListPrefs {
                folders_at: settings.folders_at,
                show_hidden: settings.show_hidden,
                per_folder_views: settings.folder.per_folder_views,
                group_by: settings.group_by,
                group_downloads: settings.list.group_downloads,
                sort: settings.sort,
                on_disk: settings.list.on_disk,
            },
            list_columns: settings.list_columns.clone(),
            restore_tabs: settings.startup.restore_tabs,
            start_folder: settings.start_folder,
            picked_start_folder: settings.picked_start_folder.clone(),
            copy_queue: settings.file_ops.copy_queue,
            mover: mover(settings),
            find: FindPrefs {
                respect_ignore: settings.find_respect_ignore,
                exclusions: settings.find_exclusions.clone(),
                max_results: settings.find_max_results,
            },
            inside_exclusions: settings.exclusions.clone(),
            inside_max_results: settings.max_results,
            compare: ComparePrefs {
                subfolders: settings.compare.subfolders,
                contents: settings.compare.contents,
            },
        }
    }

    pub(super) fn read(cx: &App) -> Prefs {
        match cx.try_global::<UiState>() {
            Some(ui) => Prefs::of(&ui.settings),
            None => Prefs::of(&Settings::default()),
        }
    }

    /// One setting, read without copying the others ([`Prefs::read`] copies the column and exclusion lists).
    pub(super) fn one<T>(cx: &App, pick: impl FnOnce(&Settings) -> T) -> T {
        match cx.try_global::<UiState>() {
            Some(ui) => pick(&ui.settings),
            None => pick(&Settings::default()),
        }
    }
}

/// Whether the window shows a second pane with a list of tabs, and what is drawn across two panes.
#[derive(Clone, Copy, Debug, Default)]
pub struct DualView {
    /// The second list's pane is on screen (it keeps its tabs while hidden).
    pub shown: bool,
    /// Highlights unique, newer, older and size-different items across the two panes compared (`compare.rs`).
    pub compare: bool,
    /// When comparing panes, hides identical items (`compare.rs`).
    pub diff_only: bool,
}

/// The steps of starting up, each done once.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Startup {
    /// `init_explorer` has been called (it runs once).
    pub(super) initialized: bool,
    /// The session is saved only once start-up has restored it, so starting can't overwrite it.
    pub(super) restored: bool,
    /// The tab that was opened on the start folder, by the start or as the window went to the tray
    /// ([`Explorer::start_over`]). It counts as such while nobody has used it ([`Explorer::open_from_tray`]).
    pub(super) start_tab: Option<TabId>,
    pub(super) first_painted: bool,
}

/// Everything about what Glint is showing: one or two panes of tabs, the drives and the well-known folders.
///
/// Keep the `Entity<Explorer>` (from [`super::explorer`]) and
/// - read with `explorer.read(cx)` (all getters are `&self`),
/// - change with `explorer.update(cx, |explorer, cx| explorer.go_back(cx).detach())`,
/// - redraw on any change with `cx.observe(&explorer, ...)`, or on a particular kind of change with
///   `cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| ...)`.
///
/// Functions that read the disk return a `Task`: `.detach()` it to let it run, or `.await` it to know whether it
/// worked. Dropping a task cancels it.
pub struct Explorer {
    pub(super) source: Rc<dyn Source>,
    pub(super) tabs: HashMap<TabId, Tab>,
    /// The panes, each under its number, which it has for as long as it is there: one or two with a list of tabs, and one
    /// for each further folder of a set that is on screen. A number between them can be free ([`Pane::is_free`]).
    pub(super) panes: Vec<Pane>,
    /// The panes with a list of tabs, the first list first: one, or two once there was dual-pane view (the second keeps
    /// its tabs while hidden).
    pub(super) lists: Vec<usize>,
    /// The tabs that stand for several folders, with those folders (`sets.rs`).
    pub(super) sets: HashMap<TabId, TabSet>,
    pub(super) active_pane: usize,
    /// The panes on screen that had the keyboard, the last one last.
    pub(super) visited: Vec<usize>,
    /// Dual-pane view, and the comparison drawn across its panes.
    pub dual_view: DualView,
    /// How the panes on screen are laid out ([`Explorer::mosaic`]).
    pub(super) arranged: Mosaic<usize>,
    /// How the panes of the first list and the second (0 and 1) are laid out while neither shows a set.
    pub(super) beside: Mosaic<usize>,
    pub(super) drives: Arc<[Drive]>,
    /// When the list in `drives` was asked for.
    pub(super) drives_asked: Option<Instant>,
    /// Waits for the drives that weren't quick enough for that list.
    pub(super) late_drives: Option<Task<()>>,
    pub(super) known: Arc<[KnownFolder]>,
    /// The plugins, for the pages that they add (`pages.rs`).
    pub(super) plugins: Arc<[Plugin]>,
    /// The known folders being read since [`Explorer::read_ahead_for_start`], for [`Explorer::init_explorer`]
    /// to take.
    pub(super) known_reading: Option<Fut<Vec<KnownFolder>>>,
    /// The Gallery's folders last handed to glint-core ([`Explorer::push_gallery_folders`]).
    pub(super) gallery_sent: Option<Vec<String>>,
    /// Whether the source was last told to note what is opened for Recent ([`Explorer::follow_recent_setting`]).
    pub(super) recent_kept: Option<bool>,
    /// Whether the source was last told to say what is taken up on the disk ([`Explorer::follow_on_disk_setting`]).
    pub(super) on_disk_wanted: Option<bool>,
    /// Settings want the folders on other computers measured by themselves.
    pub(super) network_sizes: bool,
    /// What Everything answers for, while Settings wants it asked.
    pub(super) everything: super::everything::Asked,
    /// Settings' tile size, as the tabs follow it ([`Explorer::follow_tile_setting`]).
    pub(super) tile_setting: TileSize,
    /// The room each pane's grid has, as it last said.
    pub(super) grid_rooms: HashMap<usize, GridRoom>,
    /// Settings' ways to show a folder, as the tabs follow them ([`Explorer::follow_view_setting`]).
    pub(super) view_setting: ViewSetting,
    /// The address bar is being typed in (reset by anything that changes the folder shown).
    pub editing_address: bool,
    quick_look: bool,
    pub(super) flashed: Arc<HashSet<PathBuf>>,
    pub(super) flash_task: Option<Task<()>>,
    pub(super) closed_tabs: Vec<ClosedTab>,
    /// The tabs that a person went away from to another one, the last one last ([`Explorer::other_tabs`]).
    pub(super) left_tabs: Vec<TabId>,
    /// Background tabs opened from one tab go after each other, as in a browser: (from, last opened).
    pub(super) opened_from: Option<(TabId, TabId)>,
    pub(super) tab_seq: u32,
    pub(super) memory: Memory,
    /// The groups that are folded, by the folder or search and what it is grouped by (`folds.rs`).
    pub(super) folds: HashMap<(String, GroupBy), Folds>,
    pub(super) watching: String,
    /// While nobody sees the window: the folders that changed meanwhile ([`Explorer::set_seen`]).
    unseen: Option<HashSet<String>>,
    pub(super) hinted: (String, Option<bool>),
    pub(super) hint_task: Option<Task<()>>,
    pub(super) reported_folder: String,
    pub(super) prefetched: HashMap<String, super::nav::PrefetchEntry>,
    /// Moves on whenever `prefetched` changes in a way [`Explorer::peeks`] would show (a folder read ahead, its
    /// listing arriving, one taken or let go), so a view can tell that what it drew from them still stands.
    pub(super) prefetch_gen: u64,
    pub(super) hover_task: Option<Task<()>>,
    /// The folder the pointer rests on ([`Explorer::hover_folder`]): what was read ahead of it is kept meanwhile.
    pub(super) hovered: Option<PathBuf>,
    /// Which steps of starting up are done.
    pub(super) startup: Startup,
    /// The file operations' state: cut items, Undo, slow work, the copy queue, the New menu.
    pub(super) ops: OpsState,
    /// The searches by name: running ones, their numbering and where instant search stands.
    pub(super) searching: Searching,
    /// Archive work in progress (compressing, extracting, staging copy-outs) and the drag that is ready.
    pub(super) archives: ArchiveState,
    /// Forgets the passwords of archives, while Glint keeps any (`passwords.rs`).
    pub(super) forgetting: Option<Forgetting>,
    /// The folders in archives that the archives' previews show, each with what shows it.
    pub(super) previewed: Vec<(EntityId, Location)>,
    /// The menu actions' state: the folder sizes measured.
    pub(super) actions: ActionState,
    /// Compare panes: each pane's answer ([`Explorer::comparison_of`]).
    pub(super) compare: CompareState,
    /// The tabs whose order is frozen (`freeze.rs`); empty almost always.
    pub(super) freezes: Freezes,
    /// What a program's dialog asks for, in the window that answers it (`choose.rs`).
    pub(super) choosing: Option<Choosing>,
    /// The icons that folders were given in Windows ([`Explorer::icon_of`]).
    pub(super) folder_icons: Rc<FolderIcons>,
    pub(super) _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ExplorerEvent> for Explorer {}

impl Explorer {
    /// An explorer reading folders from `source`, with one tab on This PC (not yet opened: call
    /// [`Explorer::init_explorer`]). Follows the live settings and core's "dir-changed" events.
    pub fn new(source: Rc<dyn Source>, cx: &mut Context<Self>) -> Explorer {
        let first = TabId(1);
        let mut subscriptions = Vec::new();
        subscriptions.push(cx.observe_global::<UiState>(Explorer::on_settings_changed));
        subscriptions.push(cx.observe_global::<Spoken>(|_, cx| cx.emit(ExplorerEvent::KnownFoldersChanged)));
        subscriptions.extend(core_bridge::subscribe(cx, |this: &mut Self, event, cx| {
            this.on_core_event(event, cx);
        }));
        subscriptions.push(cx.subscribe_self(Explorer::rest_follows));
        let view_setting = ViewSetting::read(cx);
        let this_pc = Tab::blank(first, Location::Place(Place::ThisPc), None);
        let mut tabs = HashMap::new();
        tabs.insert(first, this_pc.shown_as(view_setting.usual(), None));
        let mut explorer = Explorer {
            source,
            tabs,
            panes: vec![Pane {
                tabs: vec![first],
                active: first,
            }],
            lists: vec![0],
            sets: HashMap::new(),
            active_pane: 0,
            visited: vec![0],
            dual_view: DualView::default(),
            arranged: Mosaic::of(0),
            beside: side_by_side(2),
            drives: Arc::from(Vec::new()),
            drives_asked: None,
            late_drives: None,
            known: Arc::from(Vec::new()),
            plugins: Arc::from(Vec::new()),
            known_reading: None,
            folds: HashMap::new(),
            gallery_sent: None,
            recent_kept: None,
            on_disk_wanted: None,
            network_sizes: Prefs::one(cx, |settings| settings.list.network_sizes),
            everything: super::everything::Asked::default(),
            tile_setting: Prefs::one(cx, |settings| settings.tile_size),
            grid_rooms: HashMap::new(),
            view_setting,
            editing_address: false,
            quick_look: false,
            flashed: Arc::new(HashSet::new()),
            flash_task: None,
            closed_tabs: Vec::new(),
            left_tabs: Vec::new(),
            opened_from: None,
            tab_seq: 1,
            memory: Memory::new(),
            watching: String::new(),
            unseen: None,
            hinted: (String::new(), None),
            hint_task: None,
            reported_folder: String::new(),
            prefetched: HashMap::new(),
            prefetch_gen: 0,
            hover_task: None,
            hovered: None,
            startup: Startup::default(),
            ops: OpsState::new(),
            searching: Searching::default(),
            archives: ArchiveState::default(),
            forgetting: None,
            previewed: Vec::new(),
            actions: ActionState::default(),
            compare: CompareState::default(),
            freezes: Freezes::default(),
            choosing: None,
            folder_icons: Rc::default(),
            _subscriptions: subscriptions,
        };
        explorer.follow_recent_setting(cx);
        explorer.follow_on_disk_setting(cx);
        explorer.follow_everything_setting(cx);
        explorer
    }

    /// A tab's state; `None` once it's closed.
    #[must_use]
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.get(&id)
    }

    /// Every open tab, in no particular order.
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.values()
    }

    /// The tab the keyboard, toolbar and palette act on: the active pane's.
    #[must_use]
    pub fn active_tab(&self) -> Option<&Tab> {
        self.tabs.get(&self.active_tab_id())
    }

    /// The active tab's selected paths, in row order (none without a tab).
    pub fn selected_paths(&self) -> Vec<PathBuf> {
        self.active_tab().map(Tab::selected_paths).unwrap_or_default()
    }

    /// The active pane's tab id.
    #[must_use]
    pub fn active_tab_id(&self) -> TabId {
        self.pane_tab_id(self.active_pane)
    }

    /// The tab on screen in `pane` (the active pane's, or the first pane's, when there is no such pane).
    #[must_use]
    pub fn pane_tab_id(&self, pane: usize) -> TabId {
        self.panes
            .get(pane)
            .filter(|p| !p.is_free())
            .or_else(|| self.panes.get(self.main_list()))
            .map_or(TabId(0), |p| p.active)
    }

    /// The tab on screen in `pane`.
    #[must_use]
    pub fn pane_tab(&self, pane: usize) -> Option<&Tab> {
        self.tabs.get(&self.pane_tab_id(pane))
    }

    /// All panes under their numbers, including the second list's while hidden and the numbers that are free.
    #[must_use]
    pub fn panes(&self) -> &[Pane] {
        &self.panes
    }

    /// The tabs on screen, one per visible pane.
    #[must_use]
    pub fn visible_tabs(&self) -> Vec<TabId> {
        self.on_screen()
            .into_iter()
            .map(|pane| self.pane_tab_id(pane))
            .collect()
    }

    /// Which pane a tab is in.
    #[must_use]
    pub fn pane_of(&self, id: TabId) -> Option<usize> {
        self.panes.iter().position(|p| p.tabs.contains(&id))
    }

    /// The pane the keyboard, toolbar and address bar act on.
    #[must_use]
    pub fn active_pane(&self) -> usize {
        self.active_pane
    }

    /// Whether Quick Look, the preview Space opens, is asked for. Anything that brings another tab forward closes it.
    #[must_use]
    pub fn quick_look(&self) -> bool {
        self.quick_look
    }

    /// Asks for Quick Look to be open, or closed.
    pub fn set_quick_look(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.quick_look != open {
            self.quick_look = open;
            cx.emit(ExplorerEvent::QuickLookChanged);
        }
    }

    /// Dual-pane view is on: a second pane with a list of tabs is on screen.
    #[must_use]
    pub fn is_dual(&self) -> bool {
        self.dual_view.shown
    }

    /// The active tab's location, or This PC.
    #[must_use]
    pub fn current_location(&self) -> &Location {
        /// Where an explorer with no active tab is.
        static NO_TAB: Location = Location::Place(Place::ThisPc);
        self.active_tab().map_or(&NO_TAB, |t| &t.location)
    }

    /// Lists `place`, which no tab goes to for it: an archive's preview looks into it so.
    #[must_use = "nothing is listed until it is awaited"]
    pub fn read_place(&self, place: &Location) -> Fut<Result<Listed, ListError>> {
        self.source.list(place)
    }

    /// The archive a tab's folder is in (the active tab's by default), from its listing; `None` for a folder
    /// on disk.
    #[must_use]
    pub fn archive_of(&self, tab: Option<TabId>) -> Option<&glint_model::entries::InArchive> {
        self.tab_or_active(tab)?.archive()
    }

    /// Whether Windows keeps a tab's folder closed to this account.
    pub fn closed_of(&self, tab: Option<TabId>) -> bool {
        self.tab_or_active(tab).is_some_and(Tab::is_closed)
    }

    /// Whether a tab shows the Recycle Bin.
    pub fn recycle_bin_of(&self, tab: Option<TabId>) -> bool {
        self.tab_or_active(tab).is_some_and(Tab::is_recycle_bin)
    }

    /// What a tab shows: a folder, or a search's results.
    #[cfg(any(test, feature = "test-support"))]
    pub fn view_key(&self, tab: Option<TabId>) -> String {
        self.tab_or_active(tab).map(Tab::view_key).unwrap_or_default()
    }

    fn tab_or_active(&self, tab: Option<TabId>) -> Option<&Tab> {
        self.tabs.get(&tab.unwrap_or_else(|| self.active_tab_id()))
    }

    /// The drives, as last read ([`Explorer::refresh_drives`]).
    #[must_use]
    pub fn drives(&self) -> &Arc<[Drive]> {
        &self.drives
    }

    /// Home, Desktop… as found at start.
    #[must_use]
    pub fn known_folders(&self) -> &Arc<[KnownFolder]> {
        &self.known
    }

    /// The path of a known folder, if this PC has it.
    #[must_use]
    pub fn known_path(&self, id: KnownId) -> Option<&Path> {
        self.known.iter().find(|k| k.id == id).map(|k| k.path.as_path())
    }

    /// Which known folder `path` is (Documents itself, not what is in it), for drawing it in its own color.
    #[must_use]
    pub fn known_id_of(&self, path: &Path) -> Option<KnownId> {
        let path = path.as_os_str();
        self.known
            .iter()
            .find(|k| k.path.as_os_str().len() == path.len() && k.path.as_os_str().eq_ignore_ascii_case(path))
            .map(|k| k.id)
    }

    /// The files that stand for `folder` on its picture, looked up in the background. Dropping the future before the
    /// folder's turn comes spares the disk the look.
    pub fn covers_of(&self, folder: &Path) -> Fut<glint_model::covers::Covers> {
        self.source.covers(folder)
    }

    /// Home, or This PC when it isn't known.
    #[must_use]
    pub fn home_folder(&self) -> Location {
        self.known_path(KnownId::Home)
            .map_or(Location::Place(Place::ThisPc), Location::from_path)
    }

    /// Paths briefly highlighted because they just arrived (`flashed`).
    #[must_use]
    pub fn flashed(&self) -> &Arc<HashSet<PathBuf>> {
        &self.flashed
    }

    /// Whether the item that the keyboard is on in `pane` is one of them: its view brings it into sight then, wherever it
    /// was scrolled.
    #[must_use]
    pub fn flashes_focus(&self, pane: usize) -> bool {
        let focus = self.pane_tab(pane).and_then(|tab| tab.selection.focus());
        focus.is_some_and(|focus| self.flashed.contains(focus))
    }

    /// Whether Ctrl+Shift+T has a tab to bring back.
    #[must_use]
    pub fn can_reopen_tab(&self) -> bool {
        !self.closed_tabs.is_empty()
    }

    /// What a location is called in a tab or crumb: "This PC", the folder's name, a drive's name…, in the interface's
    /// language. A known folder whose name on disk is Windows' own ("Desktop") takes the name the sidebar gives it, as
    /// File Explorer does ("桌面" in Chinese); Home keeps the user's own name.
    #[must_use]
    pub fn tab_name(&self, location: &Location) -> String {
        if let Location::Disk(path) = location
            && let Some(id) = self.known_id_of(path).filter(|id| *id != KnownId::Home)
            && location.base_name().eq_ignore_ascii_case(id.name())
        {
            return crate::t!(id.name()).to_string();
        }
        if let Some(place) = location.plugin_place() {
            return self.page_name(place);
        }
        tab_name(location, &self.drives)
    }

    /// What the explorer keeps between runs (see [`Memory`]).
    #[must_use]
    pub fn memory(&self) -> &Memory {
        &self.memory
    }

    /// Gives the explorer what the app saved, once after loading it and before [`Explorer::init_explorer`], and again
    /// when the saved visits or folder views change elsewhere (Settings, a secondary window following the main one).
    pub fn set_memory(&mut self, memory: Memory, cx: &mut Context<Self>) {
        self.memory = memory;
        self.on_settings_changed(cx);
    }

    /// Changes a tab's state. Does not notify: the caller says what changed.
    pub(super) fn update_tab(&mut self, id: TabId, change: impl FnOnce(&mut Tab)) -> bool {
        match self.tabs.get_mut(&id) {
            Some(tab) => {
                change(tab);
                true
            }
            None => false,
        }
    }

    /// What a tab showed when an operation started, to tell whether a late completion still belongs to it.
    pub(super) fn seen(&self, tab: TabId) -> Option<Seen> {
        let t = self.tabs.get(&tab)?;
        Some(Seen {
            location: t.location.clone(),
            find: t.find.as_ref().map(|f| f.id),
            filter: t.filter.clone(),
            at: Instant::now(),
        })
    }

    /// Whether the tab still shows what it showed when [`Explorer::seen`] was taken. A re-read of the same folder
    /// (the watcher, F5, a download being written) leaves it showing the same thing: only another place, another
    /// search, or a navigation the person started (which shows as loading) counts as moving on.
    pub(super) fn still_shows(&self, tab: TabId, seen: Option<&Seen>) -> bool {
        let Some(seen) = seen else {
            return false;
        };
        self.tabs.get(&tab).is_some_and(|t| {
            !t.loading && t.location.same(&seen.location) && t.find.as_ref().map(|f| f.id) == seen.find
        })
    }

    /// Makes a new tab id.
    pub(super) fn new_tab_id(&mut self) -> TabId {
        self.tab_seq += 1;
        TabId(self.tab_seq)
    }

    /// Tells everyone a tab changed, and saves what should be saved. Every mutation ends here.
    pub(super) fn changed(&mut self, cx: &mut Context<Self>) {
        let _span = crate::perf::span("explorer changed");
        self.save_session(cx);
        self.hint_startup(cx);
        self.report_folder();
        self.refresh_comparison(cx);
        cx.notify();
    }

    /// Tells everyone one tab changed.
    pub(super) fn tab_changed(&mut self, id: TabId, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::TabChanged(id));
        self.changed(cx);
    }

    /// Sorts the active tab's list by `sort` (a click on a column header). With Settings → "Each folder keeps
    /// its own view" the folder keeps it; otherwise every folder sorts so.
    pub fn set_sort(&mut self, sort: Sort, cx: &mut Context<Self>) {
        let own = FolderViewPatch {
            sort: Some(sort),
            ..Default::default()
        };
        self.set_order(own, |settings| settings.sort = sort, cx);
    }

    /// Puts the folders of the active tab's list before its files, after them or among them (Sort by in the header's
    /// menu, the folder's and the palette). It is kept as the sort is ([`Explorer::set_sort`]). Nothing when they are
    /// there already.
    pub fn set_folders_at(&mut self, at: FoldersAt, cx: &mut Context<Self>) {
        if self.active_tab().is_none_or(|tab| tab.folders_at == at) {
            return;
        }
        let own = FolderViewPatch {
            folders_at: Some(at),
            ..Default::default()
        };
        self.set_order(own, |settings| settings.folders_at = at, cx);
    }

    /// Orders the active tab's list: `own` is what its folder keeps, and `shared` what every folder takes where none
    /// keeps its own.
    fn set_order(&mut self, own: FolderViewPatch, shared: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        // Asking for an order is asking for the list sorted: the freeze ends (and the list sorts once).
        self.set_frozen(Some(id), false, cx);
        if self.keep_in_folder(id, own, cx) {
            self.refresh_views(cx);
            // What draws from the explorer as a whole, such as a bar that says the order, draws it again, as
            // `on_settings_changed` has it do for the shared sort.
            cx.notify();
        } else {
            // `state::update` notifies `UiState` observers (`on_settings_changed` → `refresh_views`).
            crate::state::update(cx, shared);
        }
    }

    /// The text in a tab's search box, which narrows what the list shows (the tab's by default).
    pub fn set_filter(&mut self, text: &str, tab: Option<TabId>, cx: &mut Context<Self>) {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        if self.tabs.get(&id).is_none_or(|t| t.filter == text) {
            return;
        }
        self.update_tab(id, |t| t.filter = text.to_string());
        self.rebuild_rows(id, cx);
        self.tab_changed(id, cx);
    }

    /// Briefly highlights items that just arrived: created, pasted, dropped, renamed or revealed.
    /// Passing none clears it at once.
    pub fn flash_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>, cx: &mut Context<Self>) {
        let next: HashSet<PathBuf> = paths.into_iter().collect();
        let any = !next.is_empty();
        self.flashed = Arc::new(next);
        // Replacing the task cancels the older timer, as clearTimeout did.
        self.flash_task = any.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FLASH_FOR).await;
                this.update(cx, |this, cx| {
                    this.flashed = Arc::new(HashSet::new());
                    cx.emit(ExplorerEvent::FlashChanged);
                    cx.notify();
                })
                .ok();
            })
        });
        cx.emit(ExplorerEvent::FlashChanged);
        cx.notify();
    }

    /// Records where a tab's list was scrolled for the folder or search `key` ([`Tab::view_key`]), to come
    /// back to it. Does not redraw anything.
    pub fn save_scroll(&mut self, tab: TabId, key: &str, top: f32) {
        self.update_tab(tab, |t| {
            t.scroll = Some(super::tab::ScrollMemo {
                key: key.to_string(),
                top,
            });
        });
    }

    /// Where a tab's list was scrolled for `key`; 0 for any other view.
    #[must_use]
    pub fn saved_scroll(&self, tab: TabId, key: &str) -> f32 {
        self.tabs.get(&tab).map_or(0.0, |t| t.saved_scroll(key))
    }

    /// Called once a tab's new list, or the map of its folder, is on screen, to time the whole navigation: from the
    /// click to what is painted. Sets [`Tab::shown_in`].
    pub fn mark_shown(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(started) = self.tabs.get_mut(&tab).and_then(|t| t.nav.started.take()) else {
            return;
        };
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        crate::perf::note("nav shown", ms);
        crate::perf::say(|| format!("nav shown at={ms:.2}"));
        self.update_tab(tab, |t| t.shown_in = ms);
        cx.emit(ExplorerEvent::ShownTimed(tab));
    }

    /// The settings (or the folders' own views) changed: sort, group, columns and rows follow.
    pub(super) fn on_settings_changed(&mut self, cx: &mut Context<Self>) {
        self.push_gallery_folders(cx);
        self.follow_recent_setting(cx);
        self.follow_on_disk_setting(cx);
        self.follow_network_setting(cx);
        self.follow_everything_setting(cx);
        self.follow_tile_setting(cx);
        self.follow_view_setting(cx);
        self.refresh_views(cx);
        // Show hidden items changes what is compared.
        self.refresh_comparison(cx);
        cx.notify();
    }

    /// Tells the source whether Glint keeps its own list of recent files, at start and when Settings changes it, which
    /// changes what Recent lists.
    pub(super) fn follow_recent_setting(&mut self, cx: &mut Context<Self>) {
        let keeps = Prefs::one(cx, |settings| settings.recent.keeps);
        let before = self.recent_kept.replace(keeps);
        if before == Some(keeps) {
            return;
        }
        self.source.keep_recent(keeps);
        if before.is_some() {
            self.reload_recents(cx);
        }
    }

    /// Tells the source whether lists say what is taken up on the disk, at start and when Settings changes it. What is on
    /// screen is read again then, as a tab that comes on screen is.
    fn follow_on_disk_setting(&mut self, cx: &mut Context<Self>) {
        let wanted = Prefs::one(cx, |settings| settings.list.on_disk);
        let before = self.on_disk_wanted.replace(wanted);
        if before == Some(wanted) {
            return;
        }
        self.source.want_on_disk(wanted);
        if before.is_some() {
            // What was read ahead doesn't say it.
            self.prefetched.clear();
            self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
            for tab in self.visible_tabs() {
                if self.tabs.get(&tab).is_some_and(|tab| tab.find.is_none()) {
                    self.reload(Some(tab), cx).detach();
                }
            }
            self.hint_startup(cx);
        }
    }

    /// Hands glint-core the Gallery's folders when they change: Pictures and Videos, and the ones added in Settings.
    /// The Gallery lists the photos and videos below them.
    pub(super) fn push_gallery_folders(&mut self, cx: &mut Context<Self>) {
        // glint-core takes the Gallery's folders as text.
        let known: Vec<String> = self
            .known
            .iter()
            .filter(|k| matches!(k.id, KnownId::Pictures | KnownId::Videos))
            .map(|k| into_text(&k.path))
            .collect();
        let added = &crate::state::settings(cx).gallery_folders;
        let mut folders = known.clone();
        folders.extend(
            added
                .iter()
                .map(into_text)
                .filter(|f| !known.iter().any(|k| same_path(k, f))),
        );
        if self.gallery_sent.as_ref() == Some(&folders) {
            return;
        }
        self.gallery_sent = Some(folders.clone());
        // glint-core keeps the handle in a process-wide static: tests, each with its own executor, would drop each
        // other's handles on the wrong thread, so under test the folders are recorded but not handed over.
        if cfg!(any(test, feature = "test-support")) {
            return;
        }
        if let Some(core) = cx.try_global::<core_bridge::Core>() {
            glint_core::gallery::gallery_set_folders(core.app.clone(), folders);
        }
    }

    /// Resolves every tab's sort, group and columns from the settings and the folders' own views, and rebuilds
    /// the rows of those whose inputs changed.
    pub(super) fn refresh_views(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in ids {
            if self.resolve_view(id, cx) {
                cx.emit(ExplorerEvent::ViewChanged(id));
            }
            self.rebuild_rows(id, cx);
        }
    }

    /// Works out a tab's effective order, group and columns (the folder's own view, else its kind's, else Settings').
    /// Returns whether anything changed.
    pub(super) fn resolve_view(&mut self, id: TabId, cx: &App) -> bool {
        let prefs = Prefs::read(cx);
        let Some(tab) = self.tabs.get(&id) else {
            return false;
        };
        let find = tab.find.is_some();
        let per_folder = prefs.list.per_folder_views;
        let kept = (per_folder && !tab.location.is_page())
            .then(|| self.memory.folder_view(&tab.location))
            .flatten();
        // The folder's own columns and order (and list or grid), or, until it has its own, its kind's.
        let own = kept.filter(|_| !find);
        let bin = tab.location.is_recycle_bin() && !find;
        let on_disk = prefs.list.on_disk && tab.knows_on_disk();
        let columns = if find || bin {
            vec![ColumnId::Modified, ColumnId::Size]
        } else {
            match own.and_then(|v| v.columns.as_ref()) {
                Some(own) => with_on_disk(own, false, on_disk),
                None if per_folder => with_on_disk(tab.kind.def().columns, true, on_disk),
                None => with_on_disk(&prefs.list_columns, false, on_disk),
            }
        };
        let sort = (!find && per_folder)
            .then(|| own.and_then(|v| v.sort).or_else(|| tab.kind.def().sort))
            .flatten()
            .unwrap_or(prefs.list.sort);
        let sort = match sort.key {
            SortKey::OnDisk if !on_disk => Sort {
                key: SortKey::Size,
                ..sort
            },
            _ => sort,
        };
        let folders_at = own.and_then(|v| v.folders_at).unwrap_or(prefs.list.folders_at);
        // A search's results are grouped as the folder is, until a grouping is chosen for them.
        let group = tab
            .results_group
            .filter(|_| find && per_folder)
            .or_else(|| kept.and_then(|v| v.group_by))
            .or_else(|| {
                let by_date = prefs.list.group_downloads && !find && self.is_downloads(&tab.location);
                by_date.then_some(GroupBy::Date)
            })
            .unwrap_or(prefs.list.group_by);
        let changed = tab.sort != sort || tab.folders_at != folders_at || tab.group != group || tab.columns != columns;
        self.update_tab(id, |t| {
            t.sort = sort;
            t.folders_at = folders_at;
            t.group = group;
            t.columns = columns;
        });
        changed
    }

    /// What kind of folder a tab shows, which decides its default columns: Recent, Gallery and Downloads by
    /// where they are, else by what's in it.
    pub(super) fn kind_of(&self, id: TabId) -> FolderKind {
        let _span = crate::perf::span("kind of");
        let Some(tab) = self.tabs.get(&id) else {
            return FolderKind::General;
        };
        let find = tab.find.is_some();
        let downloads = !find && self.is_downloads(&tab.location);
        let place = if tab.location.is_recent() && !find {
            Some(FolderPlace::Recent)
        } else if tab.location.is_gallery() && !find {
            Some(FolderPlace::Gallery)
        } else if downloads {
            Some(FolderPlace::Downloads)
        } else {
            None
        };
        // What a big folder mostly holds is read from an even sample of it: every entry of 100,000 took 2 ms
        // on this thread to say what a twentieth of them says as well.
        let entries = tab.entries();
        let step = (entries.len() / KIND_SAMPLE).max(1);
        folder_kind_of(entries.iter().step_by(step), place)
    }

    /// Whether `location` is the person's Downloads folder.
    pub(super) fn is_downloads(&self, location: &Location) -> bool {
        self.known
            .iter()
            .any(|known| known.id == KnownId::Downloads && location.same(&Location::from_path(&known.path)))
    }

    /// Whether a tab is frozen: its listing is in the order to show, and the rows take it as it is (what the engine's
    /// own order gets), whatever the sort says.
    fn held(&self, tab: &Tab) -> bool {
        self.freezes.holds(tab.id) && tab.find.is_none()
    }

    /// The sort and the grouping a tab's rows follow: a frozen tab's rows keep the listing's order.
    fn rows_order(&self, tab: &Tab) -> (Sort, GroupBy) {
        let sort = if self.held(tab) {
            Sort {
                key: SortKey::Name,
                desc: false,
            }
        } else {
            tab.sort
        };
        (sort, tab.group)
    }

    /// The row spec for a tab under the current settings.
    fn row_spec(&self, id: TabId, prefs: &Prefs) -> Option<RowSpec> {
        let tab = self.tabs.get(&id)?;
        let held = self.held(tab);
        let (sort, group) = self.rows_order(tab);
        let filter = match &tab.find {
            // Close matches don't have the words as they were typed: the index chose them, and only other words narrow
            // them.
            Some(find) if find.caveats.fuzzy && !tab.narrows_results() => String::new(),
            // A filter that is still being typed is none yet, as `Tab::narrows_results` reads the box.
            Some(_) => ready_query(&tab.filter),
            None => tab.filter.clone(),
        };
        Some(RowSpec {
            sort,
            folders_at: tab.folders_at,
            held,
            show_hidden: prefs.list.show_hidden,
            choosing: self.narrowed_to(),
            filter,
            group,
            folds: self.folds_of(tab),
            language: i18n::language(),
            // A listing arrives sorted; a search's results are sorted here.
            presorted: tab.find.is_none(),
            sizes: if held { None } else { self.row_sizes(tab) },
            diffs: self.diff_filter(id),
            // What the search found inside files: those files stay among the rows, and in the list each file's
            // lines go under its row.
            inside: tab
                .find
                .as_ref()
                .filter(|find| !find.inside.hits.is_empty())
                .map(|find| super::rows::RowInside {
                    only: find.inside.only.clone(),
                    hits: find.inside.hits.clone(),
                    expanded: find.inside.expanded.clone(),
                    lines: tab.view == ViewMode::List,
                }),
            // Only while something reads them.
            marked: tab
                .marked
                .clone()
                .filter(|_| super::rows::reads_marks(&tab.filter, sort, group)),
            media: tab.media.clone().filter(|_| super::rows::reads_media(sort)),
            cells: tab
                .cells
                .clone()
                .filter(|cells| super::rows::reads_cells(sort) == Some(cells.column)),
        })
    }

    /// Whether the tab's filter, sort or grouping reads its entries' marks now.
    #[must_use]
    pub fn wants_row_marks(&self, id: TabId) -> bool {
        self.tabs.get(&id).is_some_and(|tab| {
            let (sort, group) = self.rows_order(tab);
            super::rows::reads_marks(&tab.filter, sort, group)
        })
    }

    /// Whether the tab's sort reads what its files say of themselves now. The Gallery's own listing dates each item
    /// when it was taken, so a sort by that reads nothing there.
    #[must_use]
    pub fn wants_row_media(&self, id: TabId) -> bool {
        self.tabs.get(&id).is_some_and(|tab| {
            let (sort, _) = self.rows_order(tab);
            let dated = sort.key == SortKey::Taken && tab.location.is_gallery() && tab.find.is_none();
            super::rows::reads_media(sort) && !dated
        })
    }

    /// Hands a tab what its files say of themselves, for a sort by it (once every row's is read). The same map again
    /// changes nothing; another rebuilds the tab's rows (only if the sort reads it). `None` lets the map go.
    pub fn set_row_media(&mut self, id: TabId, media: Option<RowFileMedia>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if tab.media == media {
            return;
        }
        tab.media = media;
        self.rebuild_rows(id, cx);
        cx.notify();
    }

    /// The plugin's column that the tab's rows are sorted by now, if they are by one.
    #[must_use]
    pub fn wants_row_cells(&self, id: TabId) -> Option<OfPlugin> {
        let (sort, _) = self.rows_order(self.tabs.get(&id)?);
        super::rows::reads_cells(sort)
    }

    /// Hands a tab what the plugin's column has for its entries that its sort is by (once it is read for every row). The
    /// same map again changes nothing; another rebuilds the tab's rows (only if the sort reads it). `None` lets the map go.
    pub fn set_row_cells(&mut self, id: TabId, cells: Option<RowCells>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if tab.cells == cells {
            return;
        }
        tab.cells = cells;
        self.rebuild_rows(id, cx);
        cx.notify();
    }

    /// Hands a tab the marks of its entries (and this PC's labels), for the filter, sort and grouping that read them
    /// (once every row's marks are read). The same marks again change nothing; others rebuild the tab's rows (only if
    /// the rows read them). `None` lets the map go.
    pub fn set_row_marks(&mut self, id: TabId, marks: Option<RowFileMarks>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if tab.marked == marks {
            return;
        }
        tab.marked = marks;
        self.rebuild_rows(id, cx);
        cx.notify();
    }

    /// Rebuilds a tab's rows if their inputs changed (the listing, the sort, a setting, the filter). A
    /// listing of more than 5,000 entries that needs real sorting is sorted on a background thread: until it
    /// is done the tab keeps the rows it has of the same folder or search, and else shows the listing in the engine's
    /// order.
    pub(super) fn rebuild_rows(&mut self, id: TabId, cx: &mut Context<Self>) {
        use std::sync::atomic::Ordering::Relaxed;
        let _span = crate::perf::span("rebuild rows");
        let prefs = Prefs::read(cx);
        let Some(spec) = self.row_spec(id, &prefs) else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let source: Arc<[FileEntry]> = match &tab.find {
            Some(find) => find.entries.clone(),
            None => tab.shared_entries().unwrap_or_else(|| Arc::from(Vec::new())),
        };
        let of_this_place = tab.take_rows_to_place();
        if !of_this_place {
            tab.lost = None;
        }
        if tab.rows_spec.as_ref() == Some(&spec) && tab.rows_source_is(&source) {
            return;
        }
        // Only groups were folded or unfolded: the rows are laid out again, however many there are.
        let folded = tab
            .rows_spec
            .as_ref()
            .filter(|was| spec.differs_in_folds(was))
            .filter(|_| tab.rows_source_is(&source) && tab.rows_on_their_way().is_none())
            .and_then(|_| tab.rows.folded_as(&spec.folds));
        if let Some(rows) = folded {
            tab.rows = rows;
            tab.rows_spec = Some(spec);
            cx.emit(ExplorerEvent::RowsChanged(id));
            return;
        }
        let seq = tab.rows_seq.fetch_add(1, Relaxed) + 1;
        let newest = tab.rows_seq.clone();
        tab.rows_spec = Some(spec.clone());
        let now = now_ms();
        let heavy = source.len() > ROWS_IN_BACKGROUND && !is_plain(&spec);
        if !heavy {
            let building = Instant::now();
            let old = std::mem::replace(&mut tab.rows, build_rows(&source, &spec, now));
            crate::perf::note("rows built", crate::perf::ms(building));
            crate::perf::say(|| {
                format!(
                    "rows built items={} took={:.2} filter={:?}",
                    source.len(),
                    crate::perf::ms(building),
                    spec.filter
                )
            });
            tab.set_rows_source(&source);
            tab.rows_coming = None;
            cx.emit(ExplorerEvent::RowsChanged(id));
            // Grouped rows are entries of their own.
            let_go(Some(old.shared().clone()), cx);
            return;
        }
        // Rows of the same folder or search stay until the new ones are in order. With the listing shown as the engine
        // sent it meanwhile, the list jumped at every batch of a search and at every change in a big folder.
        let stays = tab.rows_source_is(&source) || (of_this_place && !tab.rows.shared().is_empty());
        tab.set_rows_source(&source);
        if !stays {
            // The old rows are another place's, or none: show the listing as the engine sent it meanwhile.
            let old = std::mem::replace(&mut tab.rows, Rows::identity(source.clone()));
            cx.emit(ExplorerEvent::RowsChanged(id));
            let_go(Some(old.shared().clone()), cx);
        }
        let (built, coming) = async_channel::bounded::<()>(1);
        tab.rows_coming = Some(coming);
        cx.spawn(async move |this, cx| {
            // Dropped once these rows are the tab's, or given up.
            let _built = built;
            let rows = cx
                // A newer build (more typed into the box) ends this one part way.
                .background_spawn(async move { build_rows_while(&source, &spec, now, &|| newest.load(Relaxed) == seq) })
                .await;
            this.update(cx, |this, cx| {
                // A newer rebuild (or a closed tab) makes this result stale.
                let unshown = if let Some(tab) = this.tabs.get_mut(&id).filter(|t| t.rows_seq.load(Relaxed) == seq) {
                    let old = std::mem::replace(&mut tab.rows, rows);
                    tab.rows_coming = None;
                    cx.emit(ExplorerEvent::RowsChanged(id));
                    this.unfold_waiting(id, cx);
                    cx.notify();
                    old
                } else {
                    rows
                };
                let_go(Some(unshown.shared().clone()), cx);
            })
            .ok();
        })
        .detach();
    }

    /// Waits for the rows being built on a background thread for `tab`, if any are. A search that adds to a long list
    /// does, before it takes in what it found next: newer rows would throw those away half built, and one that finds
    /// things faster than they are put in order would show none of them in order before its end.
    pub(super) async fn rows_built(this: &WeakEntity<Self>, tab: TabId, cx: &mut AsyncApp) {
        let coming = |this: &mut Self, _: &mut Context<Self>| this.tabs.get(&tab)?.rows_on_their_way();
        while let Ok(Some(coming)) = this.update(cx, coming) {
            // Closed, with nothing sent, when they are.
            while coming.recv().await.is_ok() {}
        }
    }

    /// The window shows, or it is minimized or in the tray. While nobody sees it, a folder that changes isn't read;
    /// each that did is read once when the window shows again, here and wherever else it is listed.
    pub fn set_seen(&mut self, seen: bool, cx: &mut Context<Self>) {
        if !seen {
            self.unseen.get_or_insert_default();
        } else if let Some(changed) = self.unseen.take()
            && let Some(events) = cx.try_global::<core_bridge::Core>().map(|core| core.events.clone())
        {
            events.update(cx, |_, cx| {
                for folder in changed {
                    cx.emit(CoreEvent::DirStale(folder));
                }
            });
        }
    }

    /// Whether the window shows ([`Explorer::set_seen`]).
    #[must_use]
    pub fn is_seen(&self) -> bool {
        self.unseen.is_none()
    }

    /// A folder on screen changed on disk, the Gallery's dates were read, a search inside files found more, or the
    /// copy queue moved on.
    fn on_core_event(&mut self, event: &CoreEvent, cx: &mut Context<Self>) {
        match event {
            // What a search inside files found (`inside.rs`).
            CoreEvent::Search(search) => self.inside_heard(search, cx),
            CoreEvent::DirChanged(folder) | CoreEvent::DirStale(folder) => match &mut self.unseen {
                Some(changed) => {
                    changed.insert(folder.clone());
                }
                None => self.reload_folder(folder, cx),
            },
            CoreEvent::GalleryDated => {
                let galleries: Vec<TabId> = self
                    .tabs
                    .values()
                    .filter(|t| t.location.is_gallery() && t.find.is_none())
                    .map(|t| t.id)
                    .collect();
                for id in galleries {
                    self.reload(Some(id), cx).detach();
                }
            }
            CoreEvent::CopyQueue(jobs) => self.on_queue_event(jobs, cx),
            // Kept in the saved state (`platform::file_dialog`), and shown in a window of their own.
            CoreEvent::FileDialog { .. } | CoreEvent::Operations(_) | CoreEvent::DeleteQuestions(_) => {}
        }
    }
}

/// About how many of a big folder's entries are looked at to say what kind of folder it is.
pub(super) const KIND_SAMPLE: usize = 8_192;

/// A spec the engine's own order already satisfies and that cuts nothing out: building it is O(n) at most,
/// and so never worth a background thread.
fn is_plain(spec: &RowSpec) -> bool {
    spec.is_as_listed()
        && spec.filter.trim().is_empty()
        && spec.group == GroupBy::None
        && spec.choosing.is_none()
        && spec.diffs.is_none()
}

/// A listing of more entries than this is let go of on a background thread ([`let_go`]).
const LET_GO_AWAY_ABOVE: usize = 4_000;
/// How long the background holds a listing before letting it go: longer than the views that drew it keep theirs.
const LET_GO_AFTER: Duration = Duration::from_millis(500);

/// Lets go of a listing's entries. Each entry owns four strings, and whoever holds the listing last frees them
/// all: 400,000 frees for a folder of 100,000, some 12 ms. Left to chance that was the UI thread, in the middle
/// of showing the next folder. A big listing is held here a moment longer than the views that drew it and freed
/// on a background thread; a small one is simply dropped.
pub fn let_go(entries: Option<Arc<[FileEntry]>>, cx: &App) {
    let Some(entries) = entries.filter(|entries| entries.len() > LET_GO_AWAY_ABOVE) else {
        return;
    };
    let wait = cx.background_executor().timer(LET_GO_AFTER);
    cx.background_spawn(async move {
        wait.await;
        drop(entries);
    })
    .detach();
}

/// Drops an arbitrary large owned value on a background thread so freeing big vectors/maps never stalls a UI frame.
pub(crate) fn let_go_any<T: Send + 'static>(value: T, cx: &App) {
    cx.background_spawn(async move {
        drop(value);
    })
    .detach();
}

/// What a tab showed when an operation started ([`Explorer::seen`]).
#[derive(Clone)]
pub(super) struct Seen {
    location: Location,
    /// The search shown, if one was.
    find: Option<u64>,
    /// What the list was filtered by.
    pub filter: String,
    /// When that was.
    pub at: Instant,
}
