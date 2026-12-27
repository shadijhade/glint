//! The tabs of a list, with the sets among them, as the session keeps them, and back.

use super::model::{ClosedFolder, ClosedTab, Explorer, Was};
use super::mosaic::side_by_side;
use super::sets::TabSet;
use super::tab::Tab;
use super::types::{ExplorerEvent, Pane, TabId, ViewMode};
use crate::persistence;
use glint_model::grid::TileSize;
use glint_model::location::Location;
use glint_model::mosaic::Mosaic;
use glint_model::store::{FolderSet, SessionPane, SessionSet};
use gpui_kit::Context;
use std::collections::HashMap;

/// How a tab of a saved list is to be made.
pub(super) struct Wanted<'a> {
    /// Its folder.
    pub location: &'a Location,
    pub view: ViewMode,
    pub tiles: Option<TileSize>,
    /// Its number in the list; none for a further folder of a set.
    pub index: Option<usize>,
}

/// The tabs of a saved list, each made by `tab_for`, and the sets that some of them stand for. None for a list with no tab.
pub(super) fn open_list(
    saved: &SessionPane,
    mut tab_for: impl FnMut(&Wanted<'_>) -> TabId,
) -> Option<(Pane, HashMap<TabId, TabSet>)> {
    let tabs: Vec<TabId> = (0..saved.paths.len())
        .filter_map(|index| wanted(saved, index, Some(index)))
        .map(|wanted| tab_for(&wanted))
        .collect();
    let active = *tabs.get(saved.active.min(tabs.len().saturating_sub(1)))?;
    let mut sets = HashMap::new();
    for kept in saved.sets.iter().flatten() {
        let Some(&lead) = tabs.get(kept.tab).filter(|lead| !sets.contains_key(*lead)) else {
            continue;
        };
        if let Some(mut set) = open_set(&kept.set, Some((kept.own, lead)), &mut tab_for) {
            set.pin.clone_from(&kept.pin);
            sets.insert(lead, set);
        }
    }
    Some((Pane { tabs, active }, sets))
}

/// The tabs of a saved set's folders, each made by `tab_for` but for the one there is already (`own`: its number, and the
/// tab). None for a set of fewer than two folders.
pub(super) fn open_set(
    saved: &FolderSet,
    own: Option<(usize, TabId)>,
    mut tab_for: impl FnMut(&Wanted<'_>) -> TabId,
) -> Option<TabSet> {
    let folders = &saved.folders;
    let count = folders.paths.len();
    if count < 2 || own.is_some_and(|(own, _)| own >= count) {
        return None;
    }
    let laid = saved
        .mosaic
        .as_ref()
        .and_then(|kept| Mosaic::from_saved(kept, count))
        .unwrap_or_else(|| side_by_side(count));
    let tabs: Vec<TabId> = (0..count)
        .filter_map(|number| match own {
            Some((own, tab)) if own == number => Some(tab),
            _ => wanted(folders, number, None).map(|wanted| tab_for(&wanted)),
        })
        .collect();
    let tab = |number: usize| tabs.get(number).copied().unwrap_or(TabId(0));
    Some(TabSet {
        active: tab(folders.active.min(count - 1)),
        homes: folders
            .paths
            .iter()
            .cloned()
            .enumerate()
            .map(|(number, home)| (tab(number), home))
            .collect(),
        laid: laid.map(tab),
        pin: None,
    })
}

/// How the tab with `number` in `saved` is to be made.
fn wanted(saved: &SessionPane, number: usize, index: Option<usize>) -> Option<Wanted<'_>> {
    Some(Wanted {
        location: saved.paths.get(number)?,
        view: saved.view_of(number),
        tiles: saved.tiles_of(number),
        index,
    })
}

/// `folders` as the tabs of a pane are kept, the one numbered `active` in front.
fn kept(folders: &[ClosedFolder], active: usize) -> SessionPane {
    let tiles: Vec<Option<TileSize>> = folders.iter().map(|folder| folder.tiles).collect();
    SessionPane {
        paths: folders.iter().map(|folder| folder.location.clone()).collect(),
        active,
        views: Some(folders.iter().map(|folder| folder.usual.view()).collect()),
        tiles: tiles.iter().any(Option::is_some).then_some(tiles),
        sets: None,
    }
}

impl Explorer {
    /// The closed tabs as the session keeps them. A folder that was closed out of a set is kept as a tab at the end of
    /// the list: the next start has no set to put it back in.
    pub(super) fn closed_kept(&self) -> Vec<SessionSet> {
        let list = self.panes.get(self.list_of(self.active_pane));
        let end = list.map_or(0, |list| list.tabs.len());
        let keep = |closed: &ClosedTab| SessionSet {
            tab: match closed.was {
                Was::Listed { index, .. } => index,
                Was::Tiled { .. } => end,
            },
            own: closed.own,
            set: FolderSet {
                folders: kept(&closed.folders, closed.active),
                mosaic: (closed.folders.len() > 1).then(|| closed.laid.saved()),
            },
            pin: closed.pin.clone(),
        };
        self.closed_tabs.iter().map(keep).collect()
    }

    /// Has Ctrl+Shift+T bring back `closed`, tabs that a session kept, once the tabs closed since then are back.
    pub fn remember_closed_tabs(&mut self, closed: &[SessionSet], cx: &mut Context<Self>) {
        let since = std::mem::take(&mut self.closed_tabs);
        for closed in closed {
            let list = &closed.set.folders;
            let count = list.paths.len();
            if closed.own >= count {
                continue;
            }
            let laid = closed.set.mosaic.as_ref();
            let folders = (0..count).filter_map(|number| wanted(list, number, None));
            let folders = folders.map(|folder| ClosedFolder {
                id: self.new_tab_id(),
                location: folder.location.clone(),
                usual: self.view_setting.usual_of(folder.view),
                tiles: folder.tiles,
            });
            let closed = ClosedTab {
                folders: folders.collect(),
                laid: laid
                    .and_then(|kept| Mosaic::from_saved(kept, count))
                    .unwrap_or_else(|| side_by_side(count)),
                own: closed.own,
                active: list.active.min(count - 1),
                pin: closed.pin.clone(),
                was: Was::Listed {
                    list: 0,
                    index: closed.tab,
                },
            };
            self.remember_closed(closed);
        }
        for closed in since {
            self.remember_closed(closed);
        }
        self.changed(cx);
    }

    /// Forgets the tabs that Ctrl+Shift+T would bring back. Gives them, for
    /// [`remember_closed_tabs`](Self::remember_closed_tabs).
    pub fn forget_closed_tabs(&mut self, cx: &mut Context<Self>) -> Vec<SessionSet> {
        let closed = self.closed_kept();
        self.closed_tabs.clear();
        self.changed(cx);
        closed
    }

    /// The list of tabs in `pane`, for the next start or a workspace.
    pub(super) fn saved_list(&self, pane: &Pane) -> SessionPane {
        let sets = pane.tabs.iter().enumerate().filter_map(|(tab, lead)| {
            let set = self.sets.get(lead)?;
            let folders = set.laid.panes();
            Some(SessionSet {
                tab,
                own: folders.iter().position(|folder| folder == lead)?,
                set: self.saved_set(set, false),
                pin: set.pin.clone(),
            })
        });
        let sets: Vec<SessionSet> = sets.collect();
        SessionPane {
            sets: (!sets.is_empty()).then_some(sets),
            ..self.saved_tabs(&pane.tabs, pane.active)
        }
    }

    /// `set` as it is saved, its folders in reading order: each where its tab is now, or for a pin (`at_home`) where it was
    /// when it became one of the set's.
    pub(super) fn saved_set(&self, set: &TabSet, at_home: bool) -> FolderSet {
        let tabs = set.laid.panes();
        let mut folders = self.saved_tabs(&tabs, set.active);
        if at_home {
            for (path, tab) in folders.paths.iter_mut().zip(&tabs) {
                if let Some(home) = set.homes.get(tab) {
                    path.clone_from(home);
                }
            }
        }
        let number = |tab: TabId| tabs.iter().position(|&here| here == tab).unwrap_or(0);
        FolderSet {
            folders,
            mosaic: Some(set.laid.map(number).saved()),
        }
    }

    /// The pinned sets that are open are kept as they are now: what was moved, brought in or closed stays so.
    pub(super) fn keep_pinned(&self, cx: &mut Context<Self>) {
        for set in self.sets.values() {
            let Some(pin) = &set.pin else {
                continue;
            };
            let kept = persistence::pinned_sets(cx).iter().find(|kept| kept.id == *pin);
            let now = self.saved_set(set, true);
            if kept.is_some_and(|kept| kept.set != now) {
                persistence::change_pinned_sets(cx, |app| app.keep_pinned_set(pin, now));
            }
        }
    }

    /// Pins the set of tab `lead` in the sidebar, its folders as they are now. False when it isn't one, is pinned already,
    /// or can't be: enough are.
    pub fn pin_set(&mut self, lead: TabId, cx: &mut Context<Self>) -> bool {
        let Some(set) = self.sets.get(&lead).filter(|set| set.pin.is_none()) else {
            return false;
        };
        let now = self.saved_set(set, false);
        let pinned = persistence::change_pinned_sets(cx, |app| app.pin_set(now, None)).flatten();
        let Some(id) = pinned else {
            return false;
        };
        let tabs = &self.tabs;
        if let Some(set) = self.sets.get_mut(&lead) {
            set.pin = Some(id);
            let at = |tab: &TabId| tabs.get(tab).map(|held| (*tab, held.location.clone()));
            set.homes = set.laid.panes().iter().filter_map(at).collect();
        }
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
        true
    }

    /// Takes a pinned set off the sidebar. If it is open it stays so, as a set like any other.
    pub fn unpin_set(&mut self, id: &str, cx: &mut Context<Self>) {
        persistence::change_pinned_sets(cx, |app| app.unpin_set(id));
        for set in self.sets.values_mut() {
            if set.pin.as_deref() == Some(id) {
                set.pin = None;
            }
        }
        cx.emit(ExplorerEvent::TabsChanged);
        self.changed(cx);
    }

    /// The tab that stands for the pinned set `id` while it is open.
    #[must_use]
    pub fn tab_of_pinned(&self, id: &str) -> Option<TabId> {
        let is = |set: &TabSet| set.pin.as_deref() == Some(id);
        self.sets.iter().find(|(_, set)| is(set)).map(|(lead, _)| *lead)
    }

    /// Opens a pinned set as it was left, in a tab after the one in front, or shows it when it is open already.
    pub fn open_pinned(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(None, cx) {
            return;
        }
        if let Some(tab) = self.tab_of_pinned(id) {
            self.activate_tab(tab, cx);
            return;
        }
        let Some(kept) = persistence::pinned_sets(cx).iter().find(|kept| kept.id == id).cloned() else {
            return;
        };
        let opened = open_set(&kept.set, None, |wanted| {
            let id = self.new_tab_id();
            let usual = self.view_setting.usual_of(wanted.view);
            let tab = Tab::blank(id, wanted.location.clone(), None).shown_as(usual, wanted.tiles);
            self.tabs.insert(id, tab);
            id
        });
        let Some(mut set) = opened else {
            return;
        };
        set.pin = Some(kept.id);
        // Any of them can stand for the set: the first in reading order does.
        let Some(&lead) = set.laid.panes().first() else {
            return;
        };
        let list = self.list_of(self.active_pane);
        if let Some(pane) = self.panes.get_mut(list) {
            let at = pane
                .tabs
                .iter()
                .position(|&tab| tab == pane.active)
                .map_or(0, |at| at + 1);
            pane.tabs.insert(at, lead);
        }
        self.sets.insert(lead, set);
        self.activate_tab(lead, cx);
    }

    /// What `tabs` show, and how.
    fn saved_tabs(&self, tabs: &[TabId], active: TabId) -> SessionPane {
        let nowhere = |id| ClosedFolder {
            id,
            location: Location::default(),
            usual: self.view_setting.usual(),
            tiles: None,
        };
        let folder = |&id: &TabId| self.tabs.get(&id).map_or_else(|| nowhere(id), ClosedFolder::of);
        let folders: Vec<ClosedFolder> = tabs.iter().map(folder).collect();
        kept(&folders, tabs.iter().position(|&tab| tab == active).unwrap_or(0))
    }
}
