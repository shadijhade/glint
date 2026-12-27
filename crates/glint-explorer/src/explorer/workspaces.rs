//! A workspace's layout, taken from the explorer and put back: its panes, their tabs and folders, how each tab shows
//! the folders without a view of their own, its tile size, and where it was scrolled. Named workspaces are kept in the
//! saved state (`glint_model::store::Workspace`); the sidebar's Workspaces control and the palette do the asking.
//!
//! Switching is not a restart. A tab that already shows the folder a workspace names keeps its listing, its
//! selection and its history and just moves to its place in the new layout, so a folder open in both layouts is
//! not read again; the others open as at start-up (each folder when its tab is first on screen), and tabs the new
//! layout has no place for close, as `close_tab` closes them.

use super::model::Explorer;
use super::saved_sets::open_list;
use super::sets::TabSet;
use super::tab::{ScrollMemo, Tab};
use super::types::{ExplorerEvent, TabId};
use glint_model::location::Location;
use glint_model::store::{Session, SessionPane, TabScroll, Workspace};
use gpui_kit::Context;
use std::collections::{HashMap, HashSet};

impl Explorer {
    /// The panes and tabs as they are now, and where each tab's list was scrolled (`scrolls[pane][tab]`, in the
    /// order of the session's panes and paths).
    #[must_use]
    pub fn workspace_layout(&self) -> (Session, Vec<Vec<Option<TabScroll>>>) {
        let scrolls = self
            .lists
            .iter()
            .filter_map(|&list| self.panes.get(list))
            .map(|pane| {
                pane.tabs
                    .iter()
                    .map(|id| {
                        self.tabs.get(id).and_then(|t| t.scroll.as_ref()).map(|memo| TabScroll {
                            key: memo.key.clone(),
                            top: memo.top,
                        })
                    })
                    .collect()
            })
            .collect();
        (self.session_now(), scrolls)
    }

    /// Puts `workspace`'s layout on screen. Returns `false`, changing nothing, when it has no tabs at all, or the window
    /// answers a program's dialog and so keeps to one.
    pub fn apply_workspace(&mut self, workspace: &Workspace, cx: &mut Context<Self>) -> bool {
        if self.keeps_to_one_tab(None, cx) {
            return false;
        }
        let wanted: Vec<(usize, &SessionPane)> = workspace
            .session
            .panes
            .iter()
            .enumerate()
            .filter(|(_, p)| !p.paths.is_empty())
            .take(2)
            .collect();
        if wanted.is_empty() {
            return false;
        }
        let before = self.active_pane;
        // The tabs on screen that have their folder, or are getting it.
        let shows = |id: &TabId| self.tabs.get(id).is_some_and(|tab| tab.ready || tab.loading);
        let was_shown: HashSet<TabId> = self.visible_tabs().into_iter().filter(shows).collect();
        // The tabs open now, in the order of their panes: the first with a folder wanted is the one that stays.
        let folders = |id: &TabId| self.sets.get(id).map_or_else(|| vec![*id], |set| set.laid.panes());
        let listed = self.panes.iter().flat_map(|p| p.tabs.iter());
        let order: Vec<TabId> = listed.flat_map(folders).collect();
        // Where each tab was, for Ctrl+Shift+T.
        let mut was: Vec<(TabId, (usize, usize))> = Vec::new();
        for (list, pane) in self.lists.iter().filter_map(|&list| self.panes.get(list)).enumerate() {
            was.extend(pane.tabs.iter().enumerate().map(|(index, &id)| (id, (list, index))));
        }
        let mut old_sets = std::mem::take(&mut self.sets);
        let mut old = std::mem::take(&mut self.tabs);
        let mut tabs = HashMap::new();
        let mut panes = Vec::new();
        let mut changed_view = Vec::new();
        let mut sets = HashMap::new();
        for (index, pane) in wanted {
            let opened = open_list(pane, |wanted| {
                let scroll = wanted
                    .index
                    .and_then(|tab| workspace.scrolls.get(index)?.get(tab)?.as_ref())
                    .map(|s| ScrollMemo {
                        key: s.key.clone(),
                        top: s.top,
                    });
                let kept = order
                    .iter()
                    .copied()
                    .find(|id| old.get(id).is_some_and(|t| reusable(t, wanted.location)));
                if let Some(mut tab) = kept.and_then(|id| old.remove(&id)) {
                    let usual = self.view_setting.usual_of(wanted.view);
                    if (tab.usual, tab.tiles) != (usual, wanted.tiles) {
                        tab.usual = usual;
                        tab.tiles = wanted.tiles;
                        changed_view.push(tab.id);
                    }
                    if scroll.is_some() {
                        tab.scroll = scroll;
                    }
                    let id = tab.id;
                    tabs.insert(id, tab);
                    id
                } else {
                    let id = self.new_tab_id();
                    let usual = self.view_setting.usual_of(wanted.view);
                    let mut tab = Tab::blank(id, wanted.location.clone(), None).shown_as(usual, wanted.tiles);
                    tab.scroll = scroll;
                    tabs.insert(id, tab);
                    id
                }
            });
            if let Some((pane, its)) = opened {
                panes.push(pane);
                sets.extend(its);
            }
        }
        self.tabs = tabs;
        self.put_lists_back(panes, sets, &workspace.session);
        self.set_quick_look(false, cx);
        self.editing_address = false;

        // What the layout has no place for is closed, as any tab closes: Ctrl+Shift+T brings it back.
        for (id, was) in was {
            self.close_left_over(id, old_sets.remove(&id), was, &mut old, cx);
        }
        for id in changed_view {
            self.show_as_kept(id, None, cx);
            self.rebuild_rows(id, cx);
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
        // Tabs coming on screen open their folder (the first time) or read it again: out of sight, nobody watched.
        for id in self.visible_tabs() {
            if !was_shown.contains(&id) {
                self.show_tab(id, cx);
            }
        }
        self.sync_watches();
        self.remember_current_folder(cx);
        cx.emit(ExplorerEvent::TabsChanged);
        self.tell_of_keyboard(before, cx);
        self.changed(cx);
        true
    }

    /// Closes the tab `id`, which was at place `was`, or of its `set` the folders that are still in `old`: those that a
    /// new layout has no place for.
    fn close_left_over(
        &mut self,
        id: TabId,
        set: Option<TabSet>,
        was: (usize, usize),
        old: &mut HashMap<TabId, Tab>,
        cx: &mut Context<Self>,
    ) {
        let folders = set.as_ref().map_or_else(|| vec![id], |set| set.laid.panes());
        let left: Vec<(TabId, Tab)> = folders.iter().filter_map(|folder| old.remove_entry(folder)).collect();
        let ids: Vec<TabId> = left.iter().map(|(id, _)| *id).collect();
        self.tabs.extend(left);
        if ids == folders {
            self.let_listed_go(id, set, was, cx);
        } else {
            // The layout took a folder of the set: each of the others closes as a tab of its own.
            for id in ids {
                self.let_listed_go(id, None, was, cx);
            }
        }
    }
}

/// Whether `tab` can stand in for a tab of the new layout on `location`: it is on that folder already, with the
/// listing read or not opened yet, and is not showing the results of a search.
fn reusable(tab: &Tab, location: &Location) -> bool {
    tab.find.is_none() && (tab.listing.is_some() || !tab.ready) && tab.location.same(location)
}
