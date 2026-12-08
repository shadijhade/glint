//! Glint's settings and saved state: their types, defaults, JSON shape and the pure update rules.
//!
//! The UI layer owns the live state; here is everything that decides what ends up on disk or is read back from it:
//!
//! - the types, with their field names (`camelCase`) and values;
//! - the defaults ([`Settings::default`] and [`AppState::default`]);
//! - the persisted shape: the `{"state": {...}, "version": 0}` wrapper, every data field of the state, and the
//!   merge that gives fields missing from an older file their defaults ([`load_persisted`], [`persisted_json`]);
//! - the update rules as pure functions on [`AppState`].
//!
//! Loading is tolerant: a file from an older or a newer Glint always loads. A value this version does not
//! understand (an unknown enum value, a field of the wrong type) costs only that field, which gets its
//! default; every other field is kept.

use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

#[macro_use]
mod lenient;
mod ordered;
mod persist;
mod remote;
mod search;
mod session;
mod settings;
#[cfg(test)]
mod tests;

pub use ordered::OrderedMap;
pub use persist::{load_persisted, parse_persisted, persisted_json};
pub use remote::RemoteConnection;
pub use search::{HistoryItem, MatchOptions, Mode, SearchOptionKey, SearchOptions};
pub use session::{
    LONGEST_PIN_NAME, LONGEST_WORKSPACE_NAME, MOST_WORKSPACES, Session, SessionPane, TabScroll, ViewMode, Workspace,
    clean_pin_name, clean_workspace_name,
};
pub use settings::{
    Accent, AppSettings, Backdrop, Column, ColumnWidths, CompareSettings, FileOpSettings, FolderSettings, FontSize,
    PreviewSettings, Settings, SidebarSettings, StartFolder, StartupSettings, TextSearchSettings, Theme,
};

/// The saved wrapper's version: always 0, and a file of another version is not read.
pub const PERSIST_VERSION: i64 = 0;

/// The most folders whose own views are kept.
pub const MAX_FOLDER_VIEWS: usize = 500;

/// The most folders whose visits are kept.
pub const MAX_VISITS: usize = 300;

use crate::columns::ColumnId;
use crate::entries::Sort;
use crate::rank::{Visit, frecency};

/// A folder's own view, as last set there: its columns, its sort, list or grid, and when (the least lately
/// set are forgotten first).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Sort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewMode>,
    /// Unix milliseconds.
    pub at: i64,
}

/// A change to a folder's view: fields that are `None` are left as they are (`Omit<Partial<FolderView>, 'at'>`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderViewPatch {
    pub columns: Option<Vec<ColumnId>>,
    pub sort: Option<Sort>,
    pub view: Option<ViewMode>,
}

/// A name search kept in the sidebar: what was typed, and the folder it searches (`THIS_PC`: every drive).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    pub query: String,
    pub folder: String,
}

/// Everything the app keeps between runs. The fields are in the order they are saved in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub query: String,
    pub path: String,
    pub history: Vec<HistoryItem>,
    pub options: SearchOptions,
    pub settings: Settings,
    pub mode: Mode,
    pub pinned: Vec<String>,
    /// The names pinned places were given in the sidebar ("nShare" for `\\192.168.1.6\share`), by their path as it
    /// is in `pinned`; the rest go by their own. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_names: BTreeMap<String, String>,
    pub saved_searches: Vec<SavedSearch>,
    pub remotes: Vec<RemoteConnection>,
    pub last_folder: Option<String>,
    pub session: Option<Session>,
    /// Layouts kept under a name, in the order they were first saved. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<Workspace>,
    /// Folders opened, for ranking in the command palette.
    pub visits: OrderedMap<Visit>,
    /// Each folder's own view, by its path in lower case.
    pub folder_views: OrderedMap<FolderView>,
    /// The tags used lately, most recent first. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_tags: Vec<String>,
    /// The notices already shown, by key, and the value each was shown for. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<String, String>,
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            query: String::new(),
            path: String::new(),
            history: Vec::new(),
            options: SearchOptions::default(),
            settings: Settings::default(),
            mode: Mode::Files,
            pinned: Vec::new(),
            pin_names: BTreeMap::new(),
            saved_searches: Vec::new(),
            remotes: Vec::new(),
            last_folder: None,
            session: None,
            workspaces: Vec::new(),
            visits: OrderedMap::new(),
            folder_views: OrderedMap::new(),
            recent_tags: Vec::new(),
            notices: BTreeMap::new(),
        }
    }
}

lenient_deserialize!(FolderView { "columns" => columns, "sort" => sort, "view" => view, "at" => at });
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
    "savedSearches" => saved_searches,
    "remotes" => remotes,
    "lastFolder" => last_folder,
    "session" => session,
    "workspaces" => workspaces,
    "visits" => visits,
    "folderViews" => folder_views,
    "recentTags" => recent_tags,
    "notices" => notices,
});

impl AppState {
    /// Whether `value` (a version, say) is new for the notice `key`, and remembers it: a notice shown once per
    /// value. `"offer-instant-search"` with `"1"` is once ever.
    pub fn first_notice(&mut self, key: &str, value: &str) -> bool {
        if self.notices.get(key).is_some_and(|seen| seen == value) {
            return false;
        }
        self.notices.insert(key.to_string(), value.to_string());
        true
    }

    /// Remembers a search at the top, once: an older one with the same text and folder moves up. Kept
    /// only if `settings.save_search_history`; `now` is Unix milliseconds.
    pub fn add_to_history(&mut self, query: &str, path: &str, now: i64) {
        if !self.settings.text_search.save_search_history {
            return;
        }
        let mut history = vec![HistoryItem {
            query: query.to_string(),
            path: path.to_string(),
            timestamp: now,
        }];
        history.extend(
            self.history
                .iter()
                .filter(|h| h.query != query || h.path != path)
                .cloned(),
        );
        // Never let a bad value wipe history: at least 10 are kept.
        let keep = (self.settings.max_history_items as usize).max(10);
        history.truncate(keep);
        self.history = history;
    }

    /// Forgets one search (a recent search's × button, or Delete on it).
    pub fn remove_from_history(&mut self, query: &str, path: &str) {
        self.history.retain(|h| h.query != query || h.path != path);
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

    /// Pins a folder, or unpins it if it's pinned (and forgets the name it was given in the sidebar).
    pub fn toggle_pin(&mut self, path: &str) {
        if self.pinned.iter().any(|p| p == path) {
            self.pinned.retain(|p| p != path);
            self.pin_names.remove(path);
        } else {
            self.pinned.push(path.to_string());
        }
    }

    /// The name a pinned place was given in the sidebar, if it was given one.
    pub fn pin_name(&self, path: &str) -> Option<&str> {
        self.pin_names.get(path).map(String::as_str)
    }

    /// Gives a pinned place a name of its own in the sidebar: its words with single spaces between, at most
    /// [`LONGEST_PIN_NAME`] characters. A name with nothing in it gives the place back its own. `false` for a path
    /// that isn't pinned.
    pub fn name_pin(&mut self, path: &str, name: &str) -> bool {
        if !self.pinned.iter().any(|p| p == path) {
            return false;
        }
        let name = clean_pin_name(name);
        if name.is_empty() {
            self.pin_names.remove(path);
        } else {
            self.pin_names.insert(path.to_string(), name);
        }
        true
    }

    /// The workspace with this id.
    #[must_use]
    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id && !w.id.is_empty())
    }

    /// Keeps `layout` (its id and name are ignored) under `name`. A name another workspace has, in any case,
    /// replaces that workspace's layout and keeps its place, id and the name as it is now typed. Returns the id,
    /// or `None` for a name with nothing in it, a layout without a tab, or a new name when [`MOST_WORKSPACES`]
    /// are kept already.
    pub fn save_workspace(&mut self, name: &str, mut layout: Workspace) -> Option<String> {
        let name = clean_workspace_name(name);
        if name.is_empty() || layout.session.panes.iter().all(|p| p.paths.is_empty()) {
            return None;
        }
        layout.name.clone_from(&name);
        // What an older or hand-edited file left without an id or a name is not a workspace.
        self.workspaces.retain(|w| !w.id.is_empty() && !w.name.is_empty());
        let lower = name.to_lowercase();
        if let Some(kept) = self.workspaces.iter_mut().find(|w| w.name.to_lowercase() == lower) {
            layout.id.clone_from(&kept.id);
            *kept = layout;
            return Some(kept.id.clone());
        }
        if self.workspaces.len() >= MOST_WORKSPACES {
            return None;
        }
        let next = self
            .workspaces
            .iter()
            .filter_map(|w| w.id.strip_prefix("ws-").and_then(|n| n.parse::<u64>().ok()))
            .max()
            .map_or(1, |n| n + 1);
        layout.id = format!("ws-{next}");
        let id = layout.id.clone();
        self.workspaces.push(layout);
        Some(id)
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

    /// Keeps the search in the sidebar, or takes it out if it's there. The folder compares ignoring case.
    pub fn toggle_saved_search(&mut self, search: SavedSearch) {
        let folder = search.folder.to_lowercase();
        let same = |s: &SavedSearch| s.query == search.query && s.folder.to_lowercase() == folder;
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

    /// Changes a folder's own view (`None` for none: it's like other folders of its kind again). Past
    /// [`MAX_FOLDER_VIEWS`], the least lately set are forgotten. `now` is Unix milliseconds.
    pub fn set_folder_view(&mut self, path: &str, view: Option<FolderViewPatch>, now: i64) {
        let key = path.to_lowercase();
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

    /// Counts a visit to a folder. Past [`MAX_VISITS`], the least used are forgotten, as zoxide ages its
    /// database. `now` is Unix milliseconds.
    pub fn record_visit(&mut self, path: &str, now: i64) {
        let count = self.visits.get(path).map_or(0, |v| v.count).saturating_add(1);
        self.visits.insert(path.to_string(), Visit { count, last: now });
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
