//! Tabs and panes: adding, closing, moving, switching and the dual-pane view. A tab can stand for several folders:
//! that is in `sets.rs`.
//!
//! A tab coming on screen opens its folder the first time and re-reads it after that (`show_tab`): folders
//! out of sight aren't watched, so they may have changed.

use super::model::{ClosedFolder, ClosedTab, DualView, Explorer, Was};
use super::sets::TabSet;
use super::tab::{Selection, Tab};
use super::types::{ExplorerEvent, LaunchTarget, NavOptions, Pane, TabId};
use glint_model::location::{Location, Place};
use glint_model::store::NewTabAt;
use gpui_kit::{App, Context, Task};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

/// How many closed tabs Ctrl+Shift+T can reopen.
const CLOSED_TABS: usize = 25;

/// The tab that takes the place of the one at `at` after it leaves `tabs` (the one now at `at`, or the one
/// before it at the end), like a browser.
pub(super) fn neighbour(tabs: &[TabId], at: usize) -> Option<TabId> {
    tabs.get(at.min(tabs.len().saturating_sub(1))).copied()
}

impl Explorer {
    /// Adds a tab for `location` to the list that `pane` goes by, after `after` (default: the tab in front there). Its
    /// folders are shown as in `like` (default: the active tab), but for those with a view of their own, and its tiles are
    /// that one's size. Does not show it.
    pub(super) fn add_tab(
        &mut self,
        location: Location,
        pane: usize,
        after: Option<TabId>,
        like: Option<TabId>,
    ) -> TabId {
        let id = self.new_tab_like(like.unwrap_or_else(|| self.active_tab_id()), location);
        let after = after.map(|after| self.lead_of(after));
        let list = self.list_of(pane);
        if let Some(p) = self.panes.get_mut(list) {
            let reference = after.unwrap_or(p.active);
            // After the reference tab; at the end when it isn't in this pane.
            let at = p
                .tabs
                .iter()
                .position(|&t| t == reference)
                .map_or(p.tabs.len(), |i| i + 1);
            p.tabs.insert(at, id);
        }
        id
    }

    /// A tab on `location` that shows folders as `like` does, in no list yet.
    pub(super) fn new_tab_like(&mut self, like: TabId, location: Location) -> TabId {
        let way = self.tabs.get(&like).map(|tab| (tab.usual, tab.tiles));
        let (usual, tiles) = way.unwrap_or_else(|| (self.view_setting.usual(), None));
        let id = self.new_tab_id();
        self.tabs
            .insert(id, Tab::blank(id, location, None).shown_as(usual, tiles));
        id
    }

    /// Finds each folder handed over from outside its tab, and returns the last one's: the tab that shows the folder already
    /// (at start a restored one, as an update restarts the app with the folders it was first started with), or else a new
    /// one at the end of the active pane. What the targets name in a folder is selected in its tab.
    pub(super) fn place_outside_tabs(&mut self, targets: &[LaunchTarget], cx: &mut Context<Self>) -> Option<TabId> {
        let mut last = None;
        let mut asked: HashMap<TabId, Vec<PathBuf>> = HashMap::new();
        for target in targets {
            let id = self.tab_showing(&target.path).unwrap_or_else(|| {
                let pane = self.list_of(self.active_pane);
                let end = self.panes.get(pane).and_then(|p| p.tabs.last().copied());
                self.add_tab(target.path.clone(), pane, end, None)
            });
            asked.entry(id).or_default().extend(target.select.clone());
            last = Some(id);
        }
        for (id, items) in asked {
            self.select_once_read(id, items, cx);
        }
        last
    }

    /// Selects `items` in tab `id` once its folder is read: it is read again for them when the tab shows it already, as
    /// they can be newer than what it shows.
    fn select_once_read(&mut self, id: TabId, items: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id).filter(|_| !items.is_empty()) else {
            return;
        };
        if !tab.ready {
            let items = items.iter().map(PathBuf::as_path);
            tab.selection = Selection::of(tab.selection.iter().chain(items));
            return;
        }
        let location = tab.location.clone();
        let options = NavOptions {
            select: Some(items),
            quiet: true,
            ..NavOptions::in_tab(id)
        };
        self.navigate_task(location, options, cx).detach();
    }

    /// The tab that shows `folder` with all that is in it, among the lists on screen: the one in front of the person, or
    /// else one beside it, or else the one they were in last.
    fn tab_showing(&self, folder: &Location) -> Option<TabId> {
        let shows = |id: &TabId| self.tabs.get(id).is_some_and(|tab| tab.shows_all_of(folder));
        let in_sight = std::iter::once(self.active_tab_id()).chain(self.visible_tabs());
        in_sight.chain(self.other_tabs()).find(shows)
    }

    /// At start, before any folder opens: makes `id` the tab on screen in its pane, and that pane the active
    /// one.
    pub(super) fn show_on_start(&mut self, id: Option<TabId>) {
        if let Some(id) = id {
            self.bring_forward(id);
        }
    }

    /// A tab coming on screen: opens its folder the first time, else re-reads it (folders out of sight aren't
    /// watched).
    pub(super) fn show_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if !tab.ready {
            self.open_tab(id, cx).detach();
            return;
        }
        tab.nav.started = Some(Instant::now());
        if tab.find.is_none() {
            self.reload(Some(id), cx).detach();
        }
    }

    /// Shows tab `id` in its pane and makes that pane the active one. The tab of a set shows all of its folders, with the
    /// keyboard in the one that had it last.
    pub fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        let before = self.before();
        if self.bring_forward(id) {
            self.settle(&before, cx);
        }
    }

    /// The tabs of the lists on screen but the one in front of the person, a set's as each of its folders. The one left
    /// last comes first, and those that nobody was in come after the others.
    #[must_use]
    pub fn other_tabs(&self) -> Vec<TabId> {
        let here = self.lead_of(self.active_tab_id());
        let lists = self.lists().iter().filter_map(|&list| self.panes.get(list));
        let leads = lists.flat_map(|pane| &pane.tabs).filter(|&&lead| lead != here);
        let folders = |lead: &TabId| self.sets.get(lead).map_or_else(|| vec![*lead], |set| set.laid.panes());
        let mut tabs: Vec<TabId> = leads.flat_map(folders).collect();
        tabs.sort_by_key(|id| Reverse(self.left_tabs.iter().position(|left| left == id)));
        tabs
    }

    /// The tab that the person was in before the one in front of them.
    #[must_use]
    pub fn came_from(&self) -> Option<TabId> {
        let last = self.other_tabs().first().copied();
        last.filter(|id| self.left_tabs.contains(id))
    }

    /// What a new tab opens on that nobody said a folder for: the one that is open, or what Settings say.
    fn new_tab_opens(&self, cx: &App) -> Location {
        let tabs = &crate::state::settings(cx).tabs;
        match tabs.opens_at {
            NewTabAt::Home => self.home_folder(),
            NewTabAt::ThisPc => Location::Place(Place::ThisPc),
            NewTabAt::Recent => Location::Place(Place::Recent),
            NewTabAt::Picked if !tabs.folder.as_os_str().is_empty() => Location::from_path(&tabs.folder),
            NewTabAt::Here | NewTabAt::Picked => self.current_location().clone(),
        }
    }

    /// Ctrl+T: a new tab on `location`, or on what Settings say a new one opens, shown at once.
    pub fn new_tab(&mut self, location: Option<Location>, cx: &mut Context<Self>) {
        let is_beside = location
            .as_ref()
            .is_some_and(|location| self.shows_beside(location, cx));
        if is_beside || self.keeps_to_one_tab(location.clone(), cx) {
            return;
        }
        let location = location.unwrap_or_else(|| self.new_tab_opens(cx));
        let shown = self.active_tab_id();
        let id = self.add_tab(location, self.active_pane, None, None);
        self.open_like(id, shown, cx);
        self.activate_tab(id, cx);
    }

    /// Middle-click on a folder: a new tab for it next to the current one, staying where you are unless Settings say to
    /// go there. Several in a row go after each other, as in a browser.
    pub fn open_in_new_tab(&mut self, location: Location, cx: &mut Context<Self>) {
        self.open_in_tabs(vec![location], cx);
    }

    /// Opens each of `folders` in a tab of its own ([`Explorer::open_in_new_tab`]). The first of them is the one gone to.
    pub fn open_in_tabs(&mut self, folders: Vec<Location>, cx: &mut Context<Self>) {
        let mut first = None;
        for folder in folders {
            let added = self.add_next_tab(folder, cx);
            first = first.or(added);
        }
        let Some(first) = first else { return };
        if crate::state::settings(cx).tabs.new_in_front {
            self.activate_tab(first, cx);
        } else {
            cx.emit(ExplorerEvent::TabsChanged);
            self.changed(cx);
        }
    }

    /// Middle-click on a folder of the sidebar's tree, which nothing else opens there: the same, and the new tab is shown
    /// whatever Settings say.
    pub fn show_in_new_tab(&mut self, location: Location, cx: &mut Context<Self>) {
        if let Some(added) = self.add_next_tab(location, cx) {
            self.activate_tab(added, cx);
        }
    }

    /// Adds a tab for `location` next to the current one. None when it is shown without one.
    fn add_next_tab(&mut self, location: Location, cx: &mut Context<Self>) -> Option<TabId> {
        if self.shows_beside(&location, cx) || self.keeps_to_one_tab(Some(location.clone()), cx) {
            return None;
        }
        let pane = self.list_of(self.active_pane);
        let from = self.panes.get(pane).map(|p| p.active)?;
        let after = match self.opened_from {
            Some((origin, last)) if origin == from && self.panes.get(pane).is_some_and(|p| p.tabs.contains(&last)) => {
                last
            }
            _ => from,
        };
        let added = self.add_tab(location, pane, Some(after), None);
        self.opened_from = Some((from, added));
        Some(added)
    }

    /// A copy of tab `id` beside it, shown. The tab of a set is copied with all of its folders.
    pub fn duplicate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(None, cx) {
            return;
        }
        let Some(list) = self.list_with(self.lead_of(id)) else {
            return;
        };
        let Some(location) = self.tabs.get(&id).map(|tab| tab.location.clone()) else {
            return;
        };
        let added = self.add_tab(location, list, Some(id), Some(id));
        self.open_like(added, id, cx);
        if let Some(set) = self.set_of(id).cloned() {
            let twins = set.laid.panes().into_iter().map(|tab| {
                let copy = if tab == id { Some(added) } else { self.copy_of(tab) };
                (tab, copy.unwrap_or(tab))
            });
            let twins: Vec<(TabId, TabId)> = twins.collect();
            for &(tab, copy) in &twins {
                self.open_like(copy, tab, cx);
            }
            let copy_of = |tab: TabId| twins.iter().find(|(old, _)| *old == tab).map_or(tab, |(_, new)| *new);
            let set = TabSet {
                laid: set.laid.map(copy_of),
                active: copy_of(set.active),
                pin: None,
                homes: set.homes.into_iter().map(|(tab, home)| (copy_of(tab), home)).collect(),
            };
            self.sets.insert(added, set);
        }
        self.activate_tab(added, cx);
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab: the next or previous tab in the active pane's list.
    pub fn cycle_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get(self.list_of(self.active_pane)) else {
            return;
        };
        let count = isize::try_from(pane.tabs.len()).unwrap_or(isize::MAX);
        let here = pane
            .tabs
            .iter()
            .position(|&t| t == pane.active)
            .and_then(|i| isize::try_from(i).ok())
            .unwrap_or(0);
        if count == 0 {
            return;
        }
        let to = (here + step).rem_euclid(count);
        if let Some(id) = usize::try_from(to).ok().and_then(|i| pane.tabs.get(i)).copied() {
            self.activate_tab(id, cx);
        }
    }

    /// Ctrl+1…8: that tab of the active pane's list; Ctrl+9: its last one. `n` counts from 1.
    pub fn select_tab(&mut self, n: usize, cx: &mut Context<Self>) {
        let Some(pane) = self.panes.get(self.list_of(self.active_pane)) else {
            return;
        };
        let id = if n >= 9 {
            pane.tabs.last()
        } else {
            n.checked_sub(1).and_then(|i| pane.tabs.get(i))
        };
        if let Some(id) = id.copied() {
            self.activate_tab(id, cx);
        }
    }

    /// Lets a closed tab go, whichever way it closed (`tab` is what it held, taken out of the tabs): its freeze ends,
    /// a running search ends, the folder sizes it was measuring stop, the window hears it closed, and what it held
    /// is freed off the UI thread.
    pub(super) fn let_tab_go(&mut self, id: TabId, tab: Option<Tab>, cx: &mut Context<Self>) {
        self.freezes.release(id, &self.ops.cut);
        let find_running = tab.as_ref().is_some_and(|t| t.find.as_ref().is_some_and(|f| f.running));
        super::model::let_go(tab.as_ref().and_then(Tab::shared_entries), cx);
        self.stop_find_job(id, find_running);
        self.stop_unwanted_sizes(Some(id));
        cx.emit(ExplorerEvent::TabClosed { tab: id, find_running });
        if let Some(tab) = tab {
            super::model::let_go_any(tab, cx);
        }
    }

    /// Keeps a closed tab for Ctrl+Shift+T.
    pub(super) fn remember_closed(&mut self, closed: ClosedTab) {
        self.closed_tabs.push(closed);
        if self.closed_tabs.len() > CLOSED_TABS {
            self.closed_tabs.remove(0);
        }
    }

    /// Lets go of the tabs of `id`, which was at place `index` of list `list` (0 or 1) and is in none any more: its own,
    /// and with a set those of all its folders. Ctrl+Shift+T brings them back as they were.
    pub(super) fn let_listed_go(
        &mut self,
        id: TabId,
        set: Option<TabSet>,
        (list, index): (usize, usize),
        cx: &mut Context<Self>,
    ) {
        let set = set.unwrap_or_else(|| TabSet::of(id));
        let tabs = set.laid.panes();
        let closed: Vec<(TabId, Option<Tab>)> = tabs.iter().map(|&tab| (tab, self.tabs.remove(&tab))).collect();
        let folders: Vec<ClosedFolder> = closed
            .iter()
            .filter_map(|(_, tab)| tab.as_ref().map(ClosedFolder::of))
            .collect();
        if folders.len() == tabs.len() {
            let number = |tab: TabId| tabs.iter().position(|&here| here == tab).unwrap_or(0);
            self.remember_closed(ClosedTab {
                folders,
                laid: set.laid.map(number),
                own: number(id),
                active: number(set.active),
                pin: set.pin,
                was: Was::Listed { list, index },
            });
        }
        for (tab, held) in closed {
            self.let_tab_go(tab, held, cx);
        }
    }

    /// Closes a tab, one with a set together with all of its folders. By default it is what has the keyboard: the active
    /// tab, or of a set only the folder. A pane's only tab closes that pane in dual-pane view; the last tab of all stays.
    pub fn close_tab(&mut self, id: Option<TabId>, cx: &mut Context<Self>) {
        let active = self.active_tab_id();
        let one_folder = match id {
            None => self.is_in_set(self.active_pane).then_some(active),
            Some(id) => (self.lead_of(id) != id).then_some(id),
        };
        if let Some(folder) = one_folder {
            self.close_folder(folder, cx);
            return;
        }
        let id = id.unwrap_or(active);
        let Some(list) = self.list_with(id) else {
            return;
        };
        if self.panes.get(list).is_some_and(|pane| pane.tabs.len() == 1) {
            self.close_side(list, cx);
            return;
        }
        let before = self.before();
        let had_keyboard =
            self.list_of(self.active_pane) == list && self.panes.get(list).is_some_and(|p| p.active == id);
        // Like a browser: the tab that takes its place, or the one before it at the end.
        let Some(was) = self.leave_list(id) else {
            return;
        };
        if had_keyboard && let Some(next) = self.panes.get(list).map(|pane| pane.active) {
            self.bring_forward(next);
        }
        let set = self.sets.remove(&id);
        self.let_listed_go(id, set, was, cx);
        self.settle(&before, cx);
    }

    /// Closes a pane: a folder of a set, whose room the others share, or in dual-pane view a pane with its tabs, which
    /// leaves the other one on its own.
    pub fn close_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        if self.is_in_set(pane) && self.is_on_screen(pane) {
            if let Some(id) = self.panes.get(pane).map(|pane| pane.active) {
                self.close_folder(id, cx);
            }
            return;
        }
        self.close_side(pane, cx);
    }

    /// Dual-pane view: closes the side whose list pane `pane` has, with all of its tabs. The other one is left on its own.
    pub fn close_side(&mut self, pane: usize, cx: &mut Context<Self>) {
        let Some(order) = self
            .lists()
            .iter()
            .position(|&list| list == pane)
            .filter(|_| self.dual_view.shown)
        else {
            return;
        };
        let before = self.before();
        let tabs = self.panes.get(pane).map(|pane| pane.tabs.clone()).unwrap_or_default();
        self.close_list(pane);
        for (index, id) in tabs.into_iter().enumerate() {
            let set = self.sets.remove(&id);
            self.let_listed_go(id, set, (order, index), cx);
        }
        self.settle(&before, cx);
    }

    /// Takes a pane with a list away in dual-pane view, whatever it has in its list. The other one is left on its own.
    pub(super) fn close_list(&mut self, list: usize) {
        self.put_away(list);
        let hidden = self.lists.get(1).copied().filter(|_| !self.dual_view.shown);
        self.lists.retain(|&here| here != list);
        self.remove_pane(list);
        self.dual_view = DualView::default();
        // The one that is left was hidden: it is on screen now, with all that is in front of it.
        if hidden.is_some_and(|hidden| hidden != list) {
            self.bring_out(self.main_list());
        }
        self.lay_out();
        if !self.is_on_screen(self.active_pane) {
            let kept = self.main_list();
            let front = self.panes.get(kept).map_or(TabId(0), |pane| pane.active);
            let active = self.sets.get(&front).map_or(front, |set| set.active);
            let to = self.pane_showing(active).unwrap_or(kept);
            self.give_keyboard(to);
        }
    }

    /// Closes every tab of `id`'s list but `id`.
    pub fn close_other_tabs(&mut self, id: TabId, cx: &mut Context<Self>) {
        let lead = self.lead_of(id);
        let Some(list) = self.list_with(lead) else {
            return;
        };
        // Shown first, so closing the others never brings up one that's about to go.
        self.activate_tab(id, cx);
        let others: Vec<TabId> = self
            .panes
            .get(list)
            .map(|p| p.tabs.iter().copied().filter(|&t| t != lead).collect())
            .unwrap_or_default();
        for other in others {
            self.close_tab(Some(other), cx);
        }
    }

    /// The closed tabs that can come back, the one closed last first: the id [`Explorer::reopen_closed`] takes, and the
    /// tab's folders.
    pub fn closed_tabs(&self) -> impl Iterator<Item = (TabId, Vec<&Location>)> {
        self.closed_tabs.iter().rev().filter_map(|closed| {
            let folders = closed.folders.iter().map(|folder| &folder.location);
            Some((closed.id()?, folders.collect()))
        })
    }

    /// Ctrl+Shift+T: brings back the last closed tab.
    pub fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(closed) = self.closed_tabs.pop() {
            self.bring_back(closed, cx);
        }
    }

    /// Brings back the closed tab `id` ([`Explorer::closed_tabs`]).
    pub fn reopen_closed(&mut self, id: TabId, cx: &mut Context<Self>) {
        if let Some(at) = self.closed_tabs.iter().position(|closed| closed.id() == Some(id)) {
            let closed = self.closed_tabs.remove(at);
            self.bring_back(closed, cx);
        }
    }

    /// Puts a closed tab where it was (after the current tab if its list is gone), one with a set as it was, and a folder
    /// closed out of a set in its place among the others.
    fn bring_back(&mut self, closed: ClosedTab, cx: &mut Context<Self>) {
        let before = self.before();
        if let Was::Tiled { id, laid } = &closed.was
            && let Some(folder) = closed.folders.first()
            && let Some(new) = self.reopen_in_set(*id, laid, folder)
        {
            self.bring_forward(new);
            self.settle(&before, cx);
            return;
        }
        let was = match closed.was {
            Was::Listed { list, index } => self.lists().get(list).map(|&list| (list, index)),
            Was::Tiled { .. } => None,
        };
        let list = was.map_or_else(|| self.list_of(self.active_pane), |(list, _)| list);
        let ids: Vec<TabId> = closed.folders.iter().map(|_| self.new_tab_id()).collect();
        let Some(&own) = ids.get(closed.own) else {
            return;
        };
        let Some(p) = self.panes.get_mut(list) else {
            return;
        };
        let at = match was {
            Some((_, index)) => index.min(p.tabs.len()),
            None => p.tabs.iter().position(|&t| t == p.active).map_or(0, |i| i + 1),
        };
        p.tabs.insert(at, own);
        for (folder, &id) in closed.folders.iter().zip(&ids) {
            self.tabs.insert(id, folder.tab(id));
            self.closed_as(folder.id, id);
        }
        if ids.len() > 1 {
            let tab = |number: usize| ids.get(number).copied().unwrap_or(own);
            let homes = ids.iter().zip(&closed.folders);
            let set = TabSet {
                laid: closed.laid.map(tab),
                active: tab(closed.active),
                pin: closed.pin,
                homes: homes.map(|(&id, folder)| (id, folder.location.clone())).collect(),
            };
            self.sets.insert(own, set);
        }
        self.bring_forward(own);
        self.settle(&before, cx);
    }

    /// A tab dragged to `index` among the tabs of pane `to`'s list (counted with it still where it was): along its own
    /// list, or into the other one (not a list's only tab).
    pub fn place_tab(&mut self, id: TabId, to: usize, index: usize, cx: &mut Context<Self>) {
        let Some(from) = self.list_with(id) else {
            return;
        };
        if !self.lists().contains(&to) {
            return;
        }
        let Some(source) = self.panes.get_mut(from) else {
            return;
        };
        let at = source.tabs.iter().position(|&t| t == id).unwrap_or(0);
        if from == to {
            source.tabs.remove(at);
            let place = if at < index { index - 1 } else { index };
            source.tabs.insert(place.min(source.tabs.len()), id);
            cx.emit(ExplorerEvent::TabsChanged);
            self.changed(cx);
            return;
        }
        if source.tabs.len() < 2 {
            return;
        }
        let before = self.before();
        self.leave_list(id);
        if let Some(target) = self.panes.get_mut(to) {
            target.tabs.insert(index.min(target.tabs.len()), id);
        }
        self.bring_forward(id);
        self.settle(&before, cx);
    }

    /// Dual-pane view: moves a tab to the other pane (not a pane's only tab).
    pub fn move_tab_to_other_pane(&mut self, id: TabId, cx: &mut Context<Self>) {
        let from = self.list_with(id);
        let Some(to) = self.lists().iter().copied().find(|&list| Some(list) != from) else {
            return;
        };
        let after = self
            .panes
            .get(to)
            .map(|pane| pane.tabs.iter().position(|&t| t == pane.active).map_or(0, |i| i + 1));
        self.place_tab(id, to, after.unwrap_or(0), cx);
    }

    /// Makes `pane` the one the keyboard and toolbar act on (a click in it does this).
    pub fn focus_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        if pane == self.active_pane || !self.is_on_screen(pane) {
            return;
        }
        let left = self.active_tab_id();
        self.give_keyboard(pane);
        self.note_left(left);
        self.set_quick_look(false, cx);
        self.editing_address = false;
        self.remember_current_folder(cx);
        cx.emit(ExplorerEvent::PaneFocused);
        self.changed(cx);
    }

    /// Gives the keyboard to the panes of list pane `list`, if they don't have it.
    pub fn focus_list(&mut self, list: usize, cx: &mut Context<Self>) {
        if self.list_of(self.active_pane) != list {
            self.focus_pane(list, cx);
        }
    }

    /// F6: the next pane in reading order, the first after the last.
    pub fn switch_pane(&mut self, cx: &mut Context<Self>) {
        let order = self.arranged.panes();
        let at = order.iter().position(|&pane| pane == self.active_pane);
        let next = at.and_then(|at| order.iter().cycle().nth(at + 1).copied());
        if let Some(next) = next {
            self.focus_pane(next, cx);
        }
    }

    /// Ctrl+Shift+U: the active pane and the other one trade places; the keyboard stays with its folder.
    pub fn swap_panes(&mut self, cx: &mut Context<Self>) {
        let Some(other) = self.other_pane(self.active_pane) else {
            return;
        };
        if self.arranged.swap(self.active_pane, other) {
            self.editing_address = false;
            self.keep_arranged();
            cx.emit(ExplorerEvent::TabsChanged);
            self.changed(cx);
        }
    }

    /// `location` in the pane beside pane `from` (the active one), in the tab showing there; the keyboard stays where it
    /// was. While there is one pane, the folder is tiled beside it, in the same tab.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn open_in_other_pane(
        &mut self,
        location: Location,
        from: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        if self.choosing.is_some() {
            return self.navigate_task(location, NavOptions::default(), cx);
        }
        let was = self.active_pane;
        if !self.is_split() {
            self.tile_folder(location, &self.spot_beside(was), cx);
            self.focus_pane(was, cx);
            return Task::ready(true);
        }
        let here = from.filter(|&from| self.is_on_screen(from)).unwrap_or(was);
        let Some(tab) = self.other_pane(here).map(|other| self.pane_tab_id(other)) else {
            return Task::ready(false);
        };
        self.focus_pane(was, cx);
        self.navigate_task(location, NavOptions::in_tab(tab), cx)
    }

    /// Ctrl+Shift+O: the place shown in the active pane, in the other one too ([`Explorer::open_in_other_pane`]).
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn show_in_other_pane(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        if self.keeps_to_one_tab(None, cx) {
            return Task::ready(false);
        }
        self.open_in_other_pane(self.current_location().clone(), None, cx)
    }

    /// The place shown in the pane that is the other one for `pane`, in `pane` too, in the tab showing there. The keyboard
    /// stays where it was. Nothing while there is one pane.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn show_the_others_in(&mut self, pane: usize, cx: &mut Context<Self>) -> Task<bool> {
        let other = self.other_pane(pane).and_then(|other| self.pane_tab(other));
        let Some(location) = other.map(|tab| tab.location.clone()) else {
            return Task::ready(false);
        };
        self.navigate_task(location, NavOptions::in_tab(self.pane_tab_id(pane)), cx)
    }

    /// Ctrl+Shift+D: two panes side by side, or back to one. The right pane keeps its tabs while hidden.
    pub fn toggle_dual(&mut self, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(None, cx) {
            return;
        }
        let before = self.before();
        if self.dual_view.shown {
            if let Some(&second) = self.lists.get(1) {
                self.put_away(second);
            }
            self.dual_view = DualView::default();
            self.lay_out();
            if !self.is_on_screen(self.active_pane) {
                let front = self.panes.get(self.main_list()).map_or(TabId(0), |pane| pane.active);
                self.bring_forward(front);
            }
        } else {
            if self.lists.len() < 2 {
                // A new second pane starts on the folder you're in.
                let location = self.current_location().clone();
                let id = self.new_tab_like(self.active_tab_id(), location);
                let second = self.add_pane(Pane::of(id));
                self.lists.push(second);
            }
            if let Some(front) = self
                .lists
                .get(1)
                .and_then(|&second| self.panes.get(second))
                .map(|pane| pane.active)
            {
                self.bring_forward(front);
            }
        }
        self.settle(&before, cx);
    }
}
