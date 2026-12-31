//! Folded groups: of a group that is folded only its title shows, with how many items it has.
//!
//! Which groups are folded is kept for as long as Glint runs, for each folder (or search) and what it is grouped by: Back
//! finds them as they were, and so does another tab of the same folder. The items of a folded group stay among the rows
//! ([`Rows`](super::Rows)), so Select all takes them too. An item that is selected by itself is always to be seen: its
//! group unfolds ([`Explorer::unfold_to`]). Items that only arrive leave a folded group folded.

use super::model::Explorer;
use super::tab::{PathSet, Selection, Tab};
use super::types::TabId;
use glint_model::groups::{Folds, GroupBy, GroupHeader};
use gpui_kit::Context;
use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

impl Explorer {
    /// The groups that are folded in what `tab` shows.
    pub(super) fn folds_of(&self, tab: &Tab) -> Folds {
        // The key is made only where there may be some.
        if self.folds.is_empty() || tab.group == GroupBy::None {
            return Folds::default();
        }
        self.folds
            .get(&(tab.view_key(), tab.group))
            .cloned()
            .unwrap_or_default()
    }

    /// Folds the group `key` ([`GroupHeader::key`]) of what tab `id` shows, or unfolds it.
    pub fn fold_group(&mut self, id: TabId, key: &str, folded: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let mut folds = BTreeSet::clone(&self.folds_of(tab));
        let changed = if folded {
            !key.is_empty() && folds.insert(key.to_owned())
        } else {
            folds.remove(key)
        };
        if changed {
            self.set_folds(id, folds, cx);
        }
    }

    /// Folds every group of what tab `id` shows, or unfolds them all.
    pub fn fold_groups(&mut self, id: TabId, folded: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let named = tab.rows.headers().iter().filter(|header| !header.key.is_empty());
        let folds: BTreeSet<String> = if folded {
            named.map(|header| header.key.clone()).collect()
        } else {
            BTreeSet::new()
        };
        if folds != *self.folds_of(tab) {
            self.set_folds(id, folds, cx);
        }
    }

    /// Folds the group that the keyboard is in, or unfolds it: that of the focused item, or the first one with no focus.
    pub fn fold_focused_group(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let focused = tab.selection.focus().and_then(|focus| tab.rows.position_of(focus));
        let Some(header) = tab.rows.header_of(focused.unwrap_or(0)) else {
            return;
        };
        let (id, key, folded) = (tab.id, header.key.clone(), !header.folded);
        self.fold_group(id, &key, folded, cx);
    }

    /// The keyboard goes to the title of the folded group that row `at` of the active tab is in, and nothing is selected.
    /// With `keep` (Ctrl) what is selected stays so.
    pub fn focus_folded(&mut self, at: usize, keep: bool, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let Some(path) = tab.rows.get(at).map(|entry| entry.path.clone()) else {
            return;
        };
        let was = &tab.selection;
        let selection = Selection {
            paths: if keep { was.paths.clone() } else { Arc::default() },
            anchor: if keep { was.anchor.clone() } else { Some(path.clone()) },
            focus: Some(path),
        };
        self.apply_selection(id, selection, cx);
    }

    /// The keyboard is on the title of a folded group of the active tab: it unfolds, and the item that the keyboard is on
    /// then is selected, unless some are. False where it is on no such title.
    pub fn open_folded(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.active_tab() else {
            return false;
        };
        let at = tab.selection.focus().and_then(|focus| tab.rows.position_of(focus));
        let Some(key) = at
            .and_then(|at| tab.rows.folded_at(at))
            .map(|header| header.key.clone())
        else {
            return false;
        };
        let (id, focus) = (tab.id, tab.selection.focus().map(Path::to_path_buf));
        if tab.selection.is_empty() {
            self.select_only(focus.as_deref(), cx);
        } else {
            self.fold_group(id, &key, false, cx);
        }
        true
    }

    /// The items at `paths`, just selected in tab `id`, are to be seen: their groups unfold. Where the rows are still being
    /// put in order, once they are.
    pub(super) fn unfold_to(&mut self, id: TabId, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.to_see = paths;
            self.unfold_waiting(id, cx);
        }
    }

    /// Unfolds the groups of the items that wait to be seen in tab `id` ([`Explorer::unfold_to`]), if its rows have them.
    pub(super) fn unfold_waiting(&mut self, id: TabId, cx: &mut Context<Self>) {
        /// The most items that are looked for one by one.
        const FEW: usize = 8;
        let Some(tab) = self.tabs.get_mut(&id).filter(|tab| !tab.to_see.is_empty()) else {
            return;
        };
        let mut open: HashSet<String> = HashSet::new();
        let rows = &tab.rows;
        if rows.has_folds() && tab.to_see.len() <= FEW {
            let at = tab.to_see.iter().filter_map(|path| rows.position_of(path));
            open.extend(at.filter_map(|at| rows.folded_at(at)).map(|header| header.key.clone()));
        } else if rows.has_folds() {
            let wanted: HashSet<&OsStr> = tab.to_see.iter().map(|path| path.as_os_str()).collect();
            let has_one = |header: &&GroupHeader| {
                let mut of_it = (header.first..header.first + header.count).filter_map(|at| rows.get(at));
                header.folded && of_it.any(|entry| wanted.contains(entry.path.as_os_str()))
            };
            open.extend(rows.headers().iter().filter(has_one).map(|header| header.key.clone()));
        }
        if tab.rows_on_their_way().is_none() {
            tab.to_see.clear();
        }
        if open.is_empty() {
            return;
        }
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let folds = self.folds_of(tab);
        let left = folds.iter().filter(|key| !open.contains(*key)).cloned().collect();
        self.set_folds(id, left, cx);
    }

    /// `path` selected in tab `id`; where it is out of sight in a folded group, nothing, with the keyboard on that group's
    /// title.
    pub(super) fn selection_at(&self, id: TabId, path: &Path) -> Selection {
        let rows = self.tabs.get(&id).map(|tab| &tab.rows);
        let is_folded = rows.is_some_and(|rows| rows.position_of(path).is_some_and(|at| rows.folded_at(at).is_some()));
        let only = Selection::only(path);
        if is_folded {
            Selection {
                paths: Arc::default(),
                ..only
            }
        } else {
            only
        }
    }

    /// `folds` are the groups folded from now on in what tab `id` shows, here and in every other tab of it.
    fn set_folds(&mut self, id: TabId, folds: BTreeSet<String>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let (place, group) = (tab.view_key(), tab.group);
        let new: Vec<String> = folds.difference(&self.folds_of(tab)).cloned().collect();
        let key = (place, group);
        let tabs = self.tabs.values();
        let shown: Vec<TabId> = tabs
            .filter(|tab| tab.group == group && tab.view_key() == key.0)
            .map(|tab| tab.id)
            .collect();
        if folds.is_empty() {
            self.folds.remove(&key);
        } else {
            self.folds.insert(key, Arc::new(folds));
        }
        for id in shown {
            self.rebuild_rows(id, cx);
            self.leave_folded(id, &new, cx);
        }
        cx.notify();
    }

    /// The groups `new` of tab `id` were folded. What was selected in one of them isn't any more, or the next command would
    /// work on items that nobody sees; a group that is selected as a whole stays so, and its title shows it.
    fn leave_folded(&mut self, id: TabId, new: &[String], cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(&id).filter(|tab| !tab.selection.is_empty()) else {
            return;
        };
        let (rows, was) = (&tab.rows, &tab.selection);
        let mut gone: HashSet<&Path> = HashSet::new();
        for header in rows.headers().iter().filter(|header| new.contains(&header.key)) {
            let of_it = (header.first..header.first + header.count).filter_map(|at| rows.get(at));
            let chosen: Vec<&Path> = of_it
                .map(|entry| entry.path.as_path())
                .filter(|path| was.contains(path))
                .collect();
            if chosen.len() < header.count {
                gone.extend(chosen);
            }
        }
        if gone.is_empty() {
            return;
        }
        let paths: PathSet = was.iter().filter(|path| !gone.contains(path)).collect();
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: was.anchor.clone(),
            focus: was.focus.clone(),
        };
        self.apply_selection(id, selection, cx);
    }
}
