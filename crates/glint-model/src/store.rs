//! Glint's settings and saved state: their types, defaults, JSON shape and the pure update rules.
//!
//! The UI layer owns the live state. This module decides what is written to disk and read back. That covers the
//! types with their field names, the defaults, the `{"state": {...}, "version": 0}` wrapper, and the merge that
//! gives fields missing from an older file their defaults ([`load_persisted`], [`persisted_json`]).
//!
//! Loading is tolerant, so a file from an older or newer Glint always loads. A value this version doesn't
//! understand affects only its own field, which gets its default.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[macro_use]
mod lenient;
mod ordered;
mod persist;
mod remote;
mod saved_paths;
mod search;
mod session;
mod settings;
#[cfg(test)]
mod tests;
mod theme_memory;
mod travel;

pub(crate) use lenient::lenient_deserialize;
pub use ordered::OrderedMap;
pub use persist::{load_persisted, parse_persisted, parse_persisted_at, persisted_json};
pub use remote::RemoteConnection;
pub(crate) use saved_paths::{PathsOut, read_paths};
pub use search::{HistoryItem, MatchOptions, Mode, SearchOptionKey, SearchOptions};
pub(crate) use session::clean_name;
pub use session::{
    FolderSet, LONGEST_PIN_NAME, LONGEST_WORKSPACE_NAME, MOST_PINNED_SETS, MOST_WORKSPACES, PinnedSet, Session,
    SessionPane, SessionSet, TabScroll, ViewMode, Workspace, WorkspaceNotSaved, clean_pin_name, clean_workspace_name,
};
pub use settings::{
    Accent, AppSettings, ArchiveSettings, Backdrop, CleanupSettings, CloudSettings, Column, ColumnWidths,
    CompareSettings, DragSettings, DriveTileSettings, FileOpSettings, FolderSettings, FontSize, ForGoodSettings,
    GridSettings, GroupTitles, HiddenSettings, InstantSettings, InterfaceSize, ListSettings, MarkSettings,
    NamingSettings, NewTabAt, PanesSettings, PinnedSettings, PreviewPlace, PreviewSettings, PropertiesSettings,
    QuickLookSettings, RailSettings, RecentSettings, RightClickSettings, RowHeights, Settings, SidebarSettings,
    StartFolder, StartupSettings, StatusCounts, StatusDates, StatusSettings, Steps, StripSettings, TabSettings,
    TextSearchSettings, TextSettings, TextWeight, Theme, ThisPcSettings, ThumbnailSettings, TitleBarSettings,
    TransferSettings, TraySettings, TreeSettings, VideoSettings, WindowsIcons,
};
pub use theme_memory::{Brought, Sent, ThemeMemory, Worn};
pub use travel::{Anchors, Travel, Volume};

/// The saved wrapper's version, always 0. A file of another version is not read.
pub const PERSIST_VERSION: i64 = 0;

/// The most folders whose own views are kept.
pub const MAX_FOLDER_VIEWS: usize = 500;

/// The most folders whose visits are kept.
pub const MAX_VISITS: usize = 300;

use crate::columns::ColumnId;
use crate::entries::{FoldersAt, Sort};
use crate::file_dialog::DialogMemory;
use crate::groups::GroupBy;
use crate::location::Location;
use crate::plugins::Agreed;
use crate::rank::{Visit, frecency};
use crate::sidebar::SidebarSection;

/// A folder's own view as last set there: its columns, sort, where its folders are, grouping, list or grid, and when it
/// was set. The least recently set views are forgotten first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    /// The columns shown after the name. `None` means the folder uses `Settings::list_columns`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnId>>,
    /// The sort. `None` means the folder uses `Settings::sort`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Sort>,
    /// Where its folders are among its files. `None` means the folder uses `Settings::folders_at`.
    #[serde(rename = "foldersFirst", skip_serializing_if = "Option::is_none")]
    pub folders_at: Option<FoldersAt>,
    /// What the list is grouped by, `GroupBy::None` for no headers. `None` means the folder uses `Settings::group_by`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_by: Option<GroupBy>,
    /// The way the folder is shown. `None` means it was never set for this folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewMode>,
    /// Unix milliseconds.
    pub at: i64,
}

/// A change to a folder's view. Fields that are `None` are left unchanged (`Omit<Partial<FolderView>, 'at'>`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderViewPatch {
    /// The columns to set, or `None` to leave the folder's as they are.
    pub columns: Option<Vec<ColumnId>>,
    /// The sort to set, or `None` to leave the folder's as it is.
    pub sort: Option<Sort>,
    /// The place of its folders to set, or `None` to leave it as it is.
    pub folders_at: Option<FoldersAt>,
    /// The grouping to set, or `None` to leave the folder's as it is.
    pub group_by: Option<GroupBy>,
    /// The view to set, or `None` to leave the folder's as it is.
    pub view: Option<ViewMode>,
}

/// A name search kept in the sidebar: what was typed, and the folder it searches (This PC: every drive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    /// The text of the name search.
    pub query: String,
    /// The folder the search covers, or This PC for every drive.
    pub folder: Location,
}

/// What a pinned place is: a folder is opened in Glint, a file as it opens from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinKind {
    /// A folder.
    Folder,
    /// A file: a program, a document, an archive.
    File,
}

/// Everything the app keeps between runs. The fields are in the order they are saved in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    /// The text last typed in the search box.
    pub query: String,
    /// The folder that search covered.
    pub path: Location,
    /// The searches made, newest first, at most `Settings::max_history_items` of them.
    pub history: Vec<HistoryItem>,
    /// The text-search switches last chosen.
    pub options: SearchOptions,
    /// Every setting.
    pub settings: Settings,
    /// Which search the search box last ran.
    pub mode: Mode,
    /// The folders pinned in the sidebar, in display order.
    pub pinned: Vec<Location>,
    /// Sidebar names given to pinned places, such as "nShare" for `\\192.168.1.6\share`, keyed by the
    /// [`Location::map_key`] of the place in `pinned` or `pinned_files`. Other places use their own name. Not written
    /// while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_names: BTreeMap<String, String>,
    /// The pinned places that are in Quick access instead of their home ([`SidebarSection::home_of_pin`]), each by the
    /// [`Location::map_key`] of the place in `pinned` or `pinned_files`. Not written while empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub quick_pins: BTreeSet<String>,
    /// The files pinned in the sidebar, in display order. None of them is in `pinned` too. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned_files: Vec<Location>,
    /// The name searches kept in the sidebar, in display order.
    pub saved_searches: Vec<SavedSearch>,
    /// The saved connections to Windows shares.
    pub remotes: Vec<RemoteConnection>,
    /// The folder shown when Glint last closed, for `StartFolder::Last`. `None` before one was recorded.
    pub last_folder: Option<Location>,
    /// The tabs open when Glint last closed. `None` when none were recorded.
    pub session: Option<Session>,
    /// Layouts kept under a name, in the order they were first saved. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<Workspace>,
    /// The sets of folders pinned in the sidebar, in display order. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pinned_sets: Vec<PinnedSet>,
    /// Folders opened, for ranking in the command palette, by [`Location::map_key`].
    pub visits: OrderedMap<Visit>,
    /// Each folder's own view, by [`Location::lower_key`].
    pub folder_views: OrderedMap<FolderView>,
    /// The tags used lately, most recent first. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_tags: Vec<String>,
    /// The notices already shown, by key, with the value each was shown for. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<String, String>,
    /// Where the dialogs that Glint answered for other programs were used. Not written before one was.
    #[serde(skip_serializing_if = "is_untouched")]
    pub file_dialogs: DialogMemory,
    /// The plugins that the person allowed to run, by the names of their folders, each with what they agreed to
    /// (`glint_core::plugins`). A settings file never holds them: one from somebody else would allow what this person was
    /// never asked about. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub allowed_plugins: BTreeMap<String, Agreed>,
    /// How wide the person made the dialogs that plugins show, in pixels: each by the plugin's folder, a slash and the
    /// command it comes from. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_widths: BTreeMap<String, f32>,
    /// The themes that are favorites, and those worn lately. Not written before there is one.
    #[serde(skip_serializing_if = "is_untouched")]
    pub theme_memory: ThemeMemory,
}

/// Whether nothing was kept in a part of the state yet.
fn is_untouched<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            query: String::new(),
            path: Location::default(),
            history: Vec::new(),
            options: SearchOptions::default(),
            settings: Settings::default(),
            mode: Mode::Files,
            pinned: Vec::new(),
            pin_names: BTreeMap::new(),
            quick_pins: BTreeSet::new(),
            pinned_files: Vec::new(),
            saved_searches: Vec::new(),
            remotes: Vec::new(),
            last_folder: None,
            session: None,
            workspaces: Vec::new(),
            pinned_sets: Vec::new(),
            visits: OrderedMap::new(),
            folder_views: OrderedMap::new(),
            recent_tags: Vec::new(),
            notices: BTreeMap::new(),
            file_dialogs: DialogMemory::default(),
            allowed_plugins: BTreeMap::new(),
            plugin_widths: BTreeMap::new(),
            theme_memory: ThemeMemory::default(),
        }
    }
}

lenient_deserialize!(FolderView {
    "columns" => columns,
    "sort" => sort,
    "foldersFirst" => folders_at,
    "groupBy" => group_by,
    "view" => view,
    "at" => at,
});
lenient_deserialize!(SavedSearch { "query" => query, "folder" => folder });
lenient_deserialize!(AppState {
    "query" => query,
    "path" => path,
    "history" => history,
    "options" => options,
    "settings" => settings,
    "mode" => mode,
    "pinned" => pinned,
    "pinNames" => pin_names,
    "quickPins" => quick_pins,
    "pinnedFiles" => pinned_files,
    "savedSearches" => saved_searches,
    "remotes" => remotes,
    "lastFolder" => last_folder,
    "session" => session,
    "workspaces" => workspaces,
    "pinnedSets" => pinned_sets,
    "visits" => visits,
    "folderViews" => folder_views,
    "recentTags" => recent_tags,
    "notices" => notices,
    "fileDialogs" => file_dialogs,
    "allowedPlugins" => allowed_plugins,
    "pluginWidths" => plugin_widths,
    "themeMemory" => theme_memory,
});

/// An id that starts with `prefix` and that none of `ids` is: it counts on from the highest in use. A damaged id at u64's
/// end can't go on, so the first free one is given instead: two things never share an id.
fn next_id(prefix: &str, ids: &[&str]) -> String {
    let number = |id: &str| id.strip_prefix(prefix).and_then(|n| n.parse::<u64>().ok());
    let highest = ids.iter().filter_map(|id| number(id)).max();
    let mut next = highest.and_then(|n| n.checked_add(1)).unwrap_or(1);
    while ids.iter().any(|id| number(id) == Some(next)) {
        next = next.checked_add(1).unwrap_or(1);
    }
    format!("{prefix}{next}")
}

impl AppState {
    /// Whether `value`, such as a version, is new for the notice `key`, and records it. A notice is shown once per
    /// value, so `"offer-instant-search"` with `"1"` is shown once ever.
    pub fn first_notice(&mut self, key: &str, value: &str) -> bool {
        if self.notices.get(key).is_some_and(|seen| seen == value) {
            return false;
        }
        self.notices.insert(key.to_string(), value.to_string());
        true
    }

    /// Remembers a search at the top, once: an older one with the same text and folder moves up. Kept
    /// only if `settings.save_search_history`; `now` is Unix milliseconds.
    pub fn add_to_history(&mut self, query: &str, folder: &Location, now: i64) {
        if !self.settings.text_search.save_search_history {
            return;
        }
        let mut history = vec![HistoryItem {
            query: query.to_string(),
            path: folder.clone(),
            timestamp: now,
        }];
        history.extend(
            self.history
                .iter()
                .filter(|h| h.query != query || h.path != *folder)
                .cloned(),
        );
        // A bad value must not wipe history, so at least 10 searches are kept.
        let keep = (self.settings.max_history_items as usize).max(10);
        history.truncate(keep);
        self.history = history;
    }

    /// Forgets one search (a recent search's × button, or Delete on it).
    pub fn remove_from_history(&mut self, query: &str, folder: &Location) {
        self.history.retain(|h| h.query != query || h.path != *folder);
    }

    /// Sets one of the search switches.
    pub fn set_option(&mut self, key: SearchOptionKey, value: bool) {
        let o = &mut self.options;
        match key {
            SearchOptionKey::CaseSensitive => o.matching.case_sensitive = value,
            SearchOptionKey::WholeWord => o.matching.whole_word = value,
            SearchOptionKey::Regex => o.matching.regex = value,
            SearchOptionKey::Documents => o.documents = value,
            SearchOptionKey::Ocr => o.ocr = value,
        }
    }

    /// Every pinned place: the folders, then the files.
    pub fn pins(&self) -> impl Iterator<Item = &Location> {
        self.pinned.iter().chain(&self.pinned_files)
    }

    /// What the place is pinned as, if it is pinned. An archive can be either: it opens like a folder.
    #[must_use]
    pub fn pin_kind(&self, place: &Location) -> Option<PinKind> {
        if self.pinned.contains(place) {
            Some(PinKind::Folder)
        } else {
            self.pinned_files.contains(place).then_some(PinKind::File)
        }
    }

    /// The pinned places of one kind.
    fn pins_of(&mut self, kind: PinKind) -> &mut Vec<Location> {
        match kind {
            PinKind::Folder => &mut self.pinned,
            PinKind::File => &mut self.pinned_files,
        }
    }

    /// Pins a place after the others of its kind, unless it is pinned already.
    pub fn pin(&mut self, place: &Location, kind: PinKind) {
        if self.pin_kind(place).is_none() {
            self.pins_of(kind).push(place.clone());
        }
    }

    /// Unpins a place, and forgets the sidebar name it was given and that it was in Quick access.
    pub fn unpin(&mut self, place: &Location) {
        if let Some(kind) = self.pin_kind(place) {
            self.pins_of(kind).retain(|p| p != place);
            self.pin_names.remove(&*place.map_key());
            self.quick_pins.remove(&*place.map_key());
        }
    }

    /// Pins a folder, or unpins it if pinned.
    pub fn toggle_pin(&mut self, folder: &Location) {
        if self.pin_kind(folder).is_some() {
            self.unpin(folder);
        } else {
            self.pin(folder, PinKind::Folder);
        }
    }

    /// Pins each of `folders` that isn't pinned yet, however its path is written, after those that are. Gives the ones it
    /// pinned.
    pub fn pin_new(&mut self, folders: impl IntoIterator<Item = Location>) -> Vec<Location> {
        let before = self.pinned.len();
        for place in folders {
            if !self.pinned.iter().any(|pinned| pinned.same(&place)) {
                self.pinned.push(place);
            }
        }
        self.pinned[before..].to_vec()
    }

    /// Moves a pinned place to where `target` is among those of its kind, which makes room towards where it was. Does
    /// nothing when either isn't pinned, or one is a folder and the other a file.
    pub fn move_pin(&mut self, pin: &Location, target: &Location) {
        let Some(kind) = self.pin_kind(pin) else {
            return;
        };
        let pins = self.pins_of(kind);
        let place = |of: &Location| pins.iter().position(|p| p == of);
        if let (Some(from), Some(to)) = (place(pin), place(target)) {
            let moved = pins.remove(from);
            pins.insert(to, moved);
        }
    }

    /// The section of the sidebar that the pinned place `pin` is in.
    #[must_use]
    pub fn pin_section(&self, pin: &Location) -> SidebarSection {
        SidebarSection::of_pin(pin, &self.quick_pins)
    }

    /// Puts the pinned place `pin` in `section`: Quick access, or any other for its home
    /// ([`SidebarSection::home_of_pin`]). It goes where `before` stands, another pinned place of its kind, which makes
    /// room, and without one after them all. Does nothing for a place that isn't pinned.
    pub fn put_pin(&mut self, pin: &Location, section: SidebarSection, before: Option<&Location>) {
        let Some(kind) = self.pin_kind(pin) else {
            return;
        };
        let key = pin.map_key().into_owned();
        if section == SidebarSection::QuickAccess {
            self.quick_pins.insert(key);
        } else {
            self.quick_pins.remove(&key);
        }
        let pins = self.pins_of(kind);
        if let Some(from) = pins.iter().position(|p| p == pin) {
            let moved = pins.remove(from);
            let before = before.and_then(|before| pins.iter().position(|p| p == before));
            pins.insert(before.unwrap_or(pins.len()), moved);
        }
    }

    /// The name a pinned place was given in the sidebar, if it was given one.
    pub fn pin_name(&self, folder: &Location) -> Option<&str> {
        self.pin_names.get(&*folder.map_key()).map(String::as_str)
    }

    /// Gives a pinned place its own sidebar name, with words separated by single spaces and at most
    /// [`LONGEST_PIN_NAME`] characters. An empty name restores the place's own name. Returns `false` for a place
    /// that isn't pinned.
    pub fn name_pin(&mut self, folder: &Location, name: &str) -> bool {
        if self.pin_kind(folder).is_none() {
            return false;
        }
        let name = clean_pin_name(name);
        if name.is_empty() {
            self.pin_names.remove(&*folder.map_key());
        } else {
            self.pin_names.insert(folder.map_key().into_owned(), name);
        }
        true
    }

    /// Pins a set of folders at the end of those pinned, under `name` or by its folders' names, and gives its id. None,
    /// with nothing pinned, for fewer than two folders and when [`MOST_PINNED_SETS`] are pinned already.
    pub fn pin_set(&mut self, set: FolderSet, name: Option<&str>) -> Option<String> {
        if set.folders.paths.len() < 2 || self.pinned_sets.len() >= MOST_PINNED_SETS {
            return None;
        }
        let id = next_id(
            "set-",
            &self.pinned_sets.iter().map(|pin| pin.id.as_str()).collect::<Vec<_>>(),
        );
        let name = name.map(clean_pin_name).filter(|name| !name.is_empty());
        self.pinned_sets.push(PinnedSet {
            id: id.clone(),
            name,
            set,
        });
        Some(id)
    }

    /// The pinned set with this id.
    #[must_use]
    pub fn pinned_set(&self, id: &str) -> Option<&PinnedSet> {
        self.pinned_sets.iter().find(|pin| pin.id == id && !pin.id.is_empty())
    }

    /// Keeps `set` as what the pinned set `id` is now. False when that changes nothing, or there is no such set.
    pub fn keep_pinned_set(&mut self, id: &str, set: FolderSet) -> bool {
        match self.pinned_sets.iter_mut().find(|pin| pin.id == id) {
            Some(pin) if pin.set != set => {
                pin.set = set;
                true
            }
            _ => false,
        }
    }

    /// Gives a pinned set a name, or takes it away with one that has nothing in it: it is called by its folders then.
    pub fn name_pinned_set(&mut self, id: &str, name: &str) {
        if let Some(pin) = self.pinned_sets.iter_mut().find(|pin| pin.id == id) {
            pin.name = Some(clean_pin_name(name)).filter(|name| !name.is_empty());
        }
    }

    /// Takes a set off the sidebar. False when it isn't there.
    pub fn unpin_set(&mut self, id: &str) -> bool {
        let before = self.pinned_sets.len();
        self.pinned_sets.retain(|pin| pin.id != id);
        self.pinned_sets.len() != before
    }

    /// The workspace with this id.
    #[must_use]
    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id && !w.id.is_empty())
    }

    /// Keeps `layout` (its id and name are ignored) under `name`. A name another workspace has, in any case,
    /// replaces that workspace's layout and keeps its place, id and the name as it is now typed. Returns the id.
    ///
    /// # Errors
    ///
    /// Why nothing was kept: a name with nothing in it, a layout without a tab, or a new name when
    /// [`MOST_WORKSPACES`] are kept already.
    pub fn save_workspace(&mut self, name: &str, mut layout: Workspace) -> Result<String, WorkspaceNotSaved> {
        let name = clean_workspace_name(name);
        if name.is_empty() {
            return Err(WorkspaceNotSaved::NoName);
        }
        if layout.session.panes.iter().all(|p| p.paths.is_empty()) {
            return Err(WorkspaceNotSaved::NoTabs);
        }
        layout.name.clone_from(&name);
        // An entry from an older or hand-edited file without an id or a name is not a workspace.
        self.workspaces.retain(|w| !w.id.is_empty() && !w.name.is_empty());
        let lower = name.to_lowercase();
        if let Some(kept) = self.workspaces.iter_mut().find(|w| w.name.to_lowercase() == lower) {
            layout.id.clone_from(&kept.id);
            *kept = layout;
            return Ok(kept.id.clone());
        }
        if self.workspaces.len() >= MOST_WORKSPACES {
            return Err(WorkspaceNotSaved::TooMany);
        }
        layout.id = next_id(
            "ws-",
            &self.workspaces.iter().map(|w| w.id.as_str()).collect::<Vec<_>>(),
        );
        let id = layout.id.clone();
        self.workspaces.push(layout);
        Ok(id)
    }

    /// Gives a workspace another name. `false` if there is no such workspace, the name has nothing in it, or
    /// another workspace has it (in any case); the workspace's own name may change case.
    pub fn rename_workspace(&mut self, id: &str, name: &str) -> bool {
        let name = clean_workspace_name(name);
        let lower = name.to_lowercase();
        if name.is_empty() || self.workspace(id).is_none() {
            return false;
        }
        if self
            .workspaces
            .iter()
            .any(|w| w.id != id && w.name.to_lowercase() == lower)
        {
            return false;
        }
        match self.workspaces.iter_mut().find(|w| w.id == id) {
            Some(w) => {
                w.name = name;
                true
            }
            None => false,
        }
    }

    /// Forgets a workspace. `false` if there was none with this id.
    pub fn delete_workspace(&mut self, id: &str) -> bool {
        let before = self.workspaces.len();
        self.workspaces.retain(|w| w.id != id);
        self.workspaces.len() != before
    }

    /// Keeps the search in the sidebar, or takes it out if it's there. The folder compares ignoring case, with its
    /// closing separator ([`Location::lower_key`]).
    pub fn toggle_saved_search(&mut self, search: SavedSearch) {
        let folder = search.folder.lower_key();
        let same = |s: &SavedSearch| s.query == search.query && s.folder.lower_key() == folder;
        if self.saved_searches.iter().any(same) {
            self.saved_searches.retain(|s| !same(s));
        } else {
            self.saved_searches.push(search);
        }
    }

    /// Adds a connection, or changes the one with its id.
    pub fn save_remote(&mut self, remote: RemoteConnection) {
        match self.remotes.iter_mut().find(|r| r.id == remote.id) {
            Some(slot) => *slot = remote,
            None => self.remotes.push(remote),
        }
    }

    /// Removes a connection.
    pub fn remove_remote(&mut self, id: &str) {
        self.remotes.retain(|r| r.id != id);
    }

    /// A folder's own view, as last set there.
    #[must_use]
    pub fn folder_view(&self, folder: &Location) -> Option<&FolderView> {
        self.folder_views.get(&folder.lower_key())
    }

    /// Changes a folder's own view (`None` for none: it's like other folders of its kind again). Past
    /// [`MAX_FOLDER_VIEWS`], the least lately set are forgotten. `now` is Unix milliseconds.
    pub fn set_folder_view(&mut self, folder: &Location, view: Option<FolderViewPatch>, now: i64) {
        // A drive's view is under `c:\`, with the closing separator that `Location::fold_key` drops.
        let key = folder.lower_key();
        match view {
            None => {
                self.folder_views.remove(&key);
            }
            Some(change) => {
                let mut next = self.folder_views.get(&key).cloned().unwrap_or_default();
                if change.columns.is_some() {
                    next.columns = change.columns;
                }
                if change.sort.is_some() {
                    next.sort = change.sort;
                }
                if change.folders_at.is_some() {
                    next.folders_at = change.folders_at;
                }
                if change.group_by.is_some() {
                    next.group_by = change.group_by;
                }
                if change.view.is_some() {
                    next.view = change.view;
                }
                next.at = now;
                self.folder_views.insert(key, next);
            }
        }
        let len = self.folder_views.len();
        if len > MAX_FOLDER_VIEWS {
            let mut keys: Vec<(String, i64)> = self.folder_views.iter().map(|(k, v)| (k.to_string(), v.at)).collect();
            keys.sort_by_key(|(_, at)| *at); // a stable sort
            for (old, _) in keys.into_iter().take(len - MAX_FOLDER_VIEWS) {
                self.folder_views.remove(&old);
            }
        }
    }

    /// The visits to a folder, if there were any.
    #[must_use]
    pub fn visit(&self, folder: &Location) -> Option<Visit> {
        self.visits.get(&folder.map_key()).copied()
    }

    /// The visit to a folder ends at `now`, in Unix milliseconds. It counts no more for that.
    pub fn end_visit(&mut self, folder: &Location, now: i64) {
        if let Some(visit) = self.visit(folder) {
            let ended = Visit { last: now, ..visit };
            self.visits.insert(folder.map_key().into_owned(), ended);
        }
    }

    /// Counts a visit to a folder. Past [`MAX_VISITS`], the least used are forgotten, as zoxide ages its
    /// database. `now` is Unix milliseconds.
    pub fn record_visit(&mut self, folder: &Location, now: i64) {
        let key = folder.map_key().into_owned();
        let count = self.visits.get(&key).map_or(0, |v| v.count).saturating_add(1);
        self.visits.insert(key, Visit { count, last: now });
        let len = self.visits.len();
        if len > MAX_VISITS {
            let mut ranked: Vec<(String, f64)> = self
                .visits
                .iter()
                .map(|(k, v)| (k.to_string(), frecency(v, now)))
                .collect();
            ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            for (old, _) in ranked.into_iter().take(len - MAX_VISITS) {
                self.visits.remove(&old);
            }
        }
    }
}
