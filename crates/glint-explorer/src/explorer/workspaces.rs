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
use super::tab::{ScrollMemo, Tab};
use super::types::{ExplorerEvent, TabId};
use super::view_mode::Usual;
use glint_model::location::Location;
use glint_model::store::{Session, SessionPane, TabScroll, Workspace};
use gpui_kit::Context;
use std::collections::HashSet;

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
        let was_shown: HashSet<TabId> = self.visible_tabs().into_iter().collect();
        // The tabs open now, in the order of their panes: the first with a folder wanted is the one that stays.
        let folders = |id: &TabId| self.sets.get(id).map_or_else(|| vec![*id], |set| set.laid.panes());
        let listed = self.panes.iter().flat_map(|p| p.tabs.iter());
        let order: Vec<TabId> = listed.flat_map(folders).collect();
        let mut old = std::mem::take(&mut self.tabs);
        let mut tabs = std::collections::HashMap::new();
        let mut panes = Vec::new();
        let mut changed_view = Vec::new();
        let mut sets = std::collections::HashMap::new();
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
                    let usual = Usual::of(wanted.view);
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
                    let mut tab = Tab::blank(id, wanted.location.clone(), wanted.view, None).with_tiles(wanted.tiles);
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

        // What the layout has no place for is closed, as any tab closes.
        for (id, tab) in old {
            self.let_tab_go(id, Some(tab), cx);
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
        self.changed(cx);
        true
    }
}

/// Whether `tab` can stand in for a tab of the new layout on `location`: it is on that folder already, with the
/// listing read, and is not showing the results of a search.
fn reusable(tab: &Tab, location: &Location) -> bool {
    tab.ready && tab.find.is_none() && tab.listing.is_some() && tab.location.same(location)
}
