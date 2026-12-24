//! Several folders in one tab: a set. Its folders are tiled where the tab's list has its pane, for as long as that tab is
//! in front ([`glint_model::mosaic`]).
//!
//! Each folder has a tab of its own ([`Tab`]) and, on screen, a pane of its own. Only one of them is in the
//! list: it stands for the set, and is the key the set is kept under. When another tab comes in front, the panes of the
//! other folders go and their tabs are kept with how they were laid out; they come back with it. When the one that
//! stands for the set is closed or taken out, another takes its place in the list and the list goes on in that one's
//! pane, so nothing that stays on screen is drawn anew.

use super::model::{ClosedFolder, ClosedTab, Explorer, Was};
use super::tab::Tab;
use super::types::{ExplorerEvent, Pane, TabId, ViewMode};
use glint_model::location::Location;
use glint_model::mosaic::{Mosaic, Side, Spot};
use gpui_kit::Context;
use std::collections::HashMap;

/// Several folders tiled in one tab.
#[derive(Clone, Debug, PartialEq)]
pub struct TabSet {
    /// Where each folder is, by its tab. The one that stands for the set in the list is one of them.
    pub laid: Mosaic<TabId>,
    /// The folder that has the keyboard, or had it last.
    pub active: TabId,
    /// The pinned set that it is, if it is one ([`glint_model::store::PinnedSet::id`]).
    pub pin: Option<String>,
    /// The folder each tab was on when it became one of the set's, or when the set was pinned: what a pin opens.
    pub homes: HashMap<TabId, Location>,
}

impl TabSet {
    /// A set that has only `tab` as yet.
    pub(super) fn of(tab: TabId) -> Self {
        Self {
            laid: Mosaic::of(tab),
            active: tab,
            pin: None,
            homes: HashMap::new(),
        }
    }
}

/// What was on screen before a change, to tell what came and whether the keyboard went elsewhere.
pub(super) struct Before {
    shown: Vec<TabId>,
    pane: usize,
    tab: TabId,
}

impl Explorer {
    /// The panes on screen, each by its number, the lowest first.
    #[must_use]
    pub fn on_screen(&self) -> Vec<usize> {
        let shown = (0..self.panes.len()).filter(|&pane| self.is_on_screen(pane));
        shown.collect()
    }

    /// Whether there is a pane with this number on screen.
    #[must_use]
    pub fn is_on_screen(&self, pane: usize) -> bool {
        let hidden = self.lists.get(1).filter(|_| !self.dual_view.shown);
        self.panes.get(pane).is_some_and(|pane| !pane.is_free()) && Some(&pane) != hidden
    }

    /// Whether several panes are on screen: the two of dual-pane view, or the folders of a set.
    #[must_use]
    pub fn is_split(&self) -> bool {
        self.on_screen().len() > 1
    }

    /// The panes on screen that have a list of tabs, each by its number: one, or two in dual-pane view.
    #[must_use]
    pub fn lists(&self) -> &[usize] {
        let shown = if self.dual_view.shown { self.lists.len() } else { 1 };
        self.lists.get(..shown).unwrap_or(&self.lists)
    }

    /// The pane whose list of tabs goes for `pane`: the pane itself, or for a further folder of a set the one that has the
    /// set's tab in its list.
    #[must_use]
    pub fn list_of(&self, pane: usize) -> usize {
        if self.lists.contains(&pane) {
            return pane;
        }
        let lead = self.panes.get(pane).map(|pane| self.lead_of(pane.active));
        lead.and_then(|lead| self.list_with(lead))
            .unwrap_or_else(|| self.main_list())
    }

    /// The first pane with a list of tabs.
    pub(super) fn main_list(&self) -> usize {
        self.lists.first().copied().unwrap_or(0)
    }

    /// The pane that has tab `id` in its list.
    pub(super) fn list_with(&self, id: TabId) -> Option<usize> {
        let has = |list: &usize| self.panes.get(*list).is_some_and(|pane| pane.tabs.contains(&id));
        self.lists.iter().copied().find(has)
    }

    /// The tab in a list that stands for `id`: the one whose set it is a folder of, or else the tab itself.
    #[must_use]
    pub fn lead_of(&self, id: TabId) -> TabId {
        let of = self.sets.iter().find(|(_, set)| set.laid.has(id));
        of.map_or(id, |(lead, _)| *lead)
    }

    /// The set that tab `lead` stands for in its list.
    #[must_use]
    pub fn set_of(&self, lead: TabId) -> Option<&TabSet> {
        self.sets.get(&lead)
    }

    /// Whether the folder in `pane` is one of a set's.
    #[must_use]
    pub fn is_in_set(&self, pane: usize) -> bool {
        let tab = self.panes.get(pane).map(|pane| pane.active);
        tab.is_some_and(|tab| self.sets.contains_key(&self.lead_of(tab)))
    }

    /// The pane on screen that shows tab `id`.
    pub(super) fn pane_showing(&self, id: TabId) -> Option<usize> {
        let shows = |pane: &usize| self.panes.get(*pane).is_some_and(|pane| pane.active == id);
        self.on_screen().into_iter().find(shows)
    }

    /// The pane that "the other pane" is for `pane`: the one that had the keyboard last before it, or else the next one in
    /// reading order.
    #[must_use]
    pub fn other_pane(&self, pane: usize) -> Option<usize> {
        let order = self.arranged.panes();
        let visited = self.visited.iter().rev().copied();
        visited
            .into_iter()
            .find(|&other| other != pane && order.contains(&other))
            .or_else(|| {
                let at = order.iter().position(|&here| here == pane)?;
                let next = order.iter().cycle().nth(at + 1).copied();
                next.filter(|&next| next != pane)
            })
    }

    /// Gives `pane` the keyboard. Nothing is told of it here.
    pub(super) fn give_keyboard(&mut self, pane: usize) {
        self.active_pane = pane;
        self.visited.retain(|&visited| visited != pane);
        self.visited.push(pane);
        let tab = self.active_tab_id();
        let lead = self.lead_of(tab);
        if let Some(set) = self.sets.get_mut(&lead) {
            set.active = tab;
        }
    }

    pub(super) fn before(&self) -> Before {
        Before {
            shown: self.visible_tabs(),
            pane: self.active_pane,
            tab: self.active_tab_id(),
        }
    }

    /// What follows a change of the panes or of what they show: folders that came on screen are opened, or read again,
    /// and everyone hears of it.
    pub(super) fn settle(&mut self, before: &Before, cx: &mut Context<Self>) {
        let moved = (before.pane, before.tab) != (self.active_pane, self.active_tab_id());
        if moved {
            self.set_quick_look(false, cx);
            self.editing_address = false;
        }
        self.note_left(before.tab);
        for id in self.visible_tabs() {
            if !before.shown.contains(&id) {
                self.show_tab(id, cx);
            }
        }
        self.sync_watches();
        if moved {
            self.remember_current_folder(cx);
        }
        cx.emit(ExplorerEvent::TabsChanged);
        if before.pane != self.active_pane {
            cx.emit(ExplorerEvent::PaneFocused);
        }
        self.changed(cx);
    }

    /// Keeps `tab` as the one left last, if another has the keyboard now.
    pub(super) fn note_left(&mut self, tab: TabId) {
        if tab != self.active_tab_id() {
            let tabs = &self.tabs;
            self.left_tabs.retain(|left| *left != tab && tabs.contains_key(left));
            self.left_tabs.push(tab);
        }
    }

    /// Puts a pane where there is none, and gives its number.
    pub(super) fn add_pane(&mut self, pane: Pane) -> usize {
        // A pane with no tab yet would be taken for a free number.
        debug_assert!(!pane.is_free());
        if let Some(free) = self.panes.iter().position(Pane::is_free) {
            if let Some(slot) = self.panes.get_mut(free) {
                *slot = pane;
            }
            return free;
        }
        self.panes.push(pane);
        self.panes.len() - 1
    }

    /// Takes a pane away. Its number is free for another one.
    pub(super) fn remove_pane(&mut self, pane: usize) {
        if let Some(slot) = self.panes.get_mut(pane) {
            *slot = Pane::free();
        }
        while self.panes.len() > 1 && self.panes.last().is_some_and(Pane::is_free) {
            self.panes.pop();
        }
        self.visited.retain(|&visited| visited != pane);
        self.stop_comparing(pane);
    }

    /// Lays out what is on screen: the panes with a list as they are beside each other, and in the place of each the
    /// folders of the set in front there.
    pub(super) fn lay_out(&mut self) {
        let lists = self.lists().to_vec();
        let mut arranged = match lists.as_slice() {
            [first, second] => self.beside.map(|list| if list == 0 { *first } else { *second }),
            _ => Mosaic::of(self.main_list()),
        };
        for list in lists {
            let front = self.panes.get(list).map(|pane| pane.active);
            if let Some(set) = front.and_then(|front| self.sets.get(&front)) {
                let laid = set.laid.map(|tab| self.pane_showing(tab).unwrap_or(list));
                arranged.graft(list, &laid);
            }
        }
        self.arranged = arranged;
    }

    /// Keeps how the panes on screen are laid out with what they belong to: the sets in front, or the two panes with a
    /// list where there is none.
    pub(super) fn keep_arranged(&mut self) {
        let lists = self.lists().to_vec();
        let mut whole = false;
        for list in &lists {
            let front = self.panes.get(*list).map(|pane| pane.active);
            let Some(set) = front.and_then(|front| self.sets.get_mut(&front)) else {
                continue;
            };
            whole = true;
            let panes = &self.panes;
            let tab_in = |pane: usize| panes.get(pane).map_or(TabId(0), |pane| pane.active);
            if let Some(only) = self.arranged.only(|pane| set.laid.has(tab_in(pane))) {
                set.laid = only.map(tab_in);
            }
        }
        if !whole && let [first, second] = lists.as_slice() {
            let (first, second) = (*first, *second);
            if self.arranged.has(first) && self.arranged.has(second) {
                self.beside = self.arranged.map(|pane| usize::from(pane == second));
            }
        }
    }

    /// The set in front of `list` comes on screen: a pane for each of its folders.
    pub(super) fn bring_out(&mut self, list: usize) {
        let front = self.panes.get(list).map(|pane| pane.active);
        let tabs = front
            .and_then(|front| self.sets.get(&front))
            .map(|set| set.laid.panes());
        for tab in tabs.unwrap_or_default() {
            if Some(tab) != front {
                self.add_pane(Pane::of(tab));
            }
        }
    }

    /// The set in front of `list` goes: only the pane with the list is left of it.
    pub(super) fn put_away(&mut self, list: usize) {
        let front = self.panes.get(list).map(|pane| pane.active);
        let tabs = front
            .and_then(|front| self.sets.get(&front))
            .map(|set| set.laid.panes());
        for tab in tabs.unwrap_or_default() {
            if Some(tab) != front
                && let Some(pane) = self.pane_showing(tab)
            {
                self.remove_pane(pane);
            }
        }
    }

    /// Puts what tab `id` belongs to in front of its list, with the keyboard in that tab's folder, or for a set in the
    /// folder that had it last. False for a tab that isn't there. Nothing is told of it here ([`Explorer::settle`]).
    pub(super) fn bring_forward(&mut self, id: TabId) -> bool {
        let lead = self.lead_of(id);
        let here = self.active_tab_id();
        let Some(list) = self.list_with(lead) else {
            return false;
        };
        if self.lists.get(1) == Some(&list) && !self.dual_view.shown {
            self.dual_view.shown = true;
            self.bring_out(list);
            self.lay_out();
        }
        if self.panes.get(list).is_some_and(|pane| pane.active != lead) {
            self.put_away(list);
            if let Some(pane) = self.panes.get_mut(list) {
                pane.active = lead;
            }
            self.bring_out(list);
            self.lay_out();
        }
        let active = match self.sets.get(&lead) {
            // The tab of a set as a whole: the folder of it that has the keyboard keeps it.
            Some(set) if id == lead => {
                if set.laid.has(here) {
                    here
                } else {
                    set.active
                }
            }
            _ => id,
        };
        let pane = self.pane_showing(active).unwrap_or(list);
        self.give_keyboard(pane);
        true
    }

    /// Takes tab `id` out of its list, which has others. If it was in front there, the one that takes its place comes in
    /// front. Gives which list it was in, 0 or 1, and at which place.
    pub(super) fn leave_list(&mut self, id: TabId) -> Option<(usize, usize)> {
        let list = self.list_with(id)?;
        let order = self.lists.iter().position(|&here| here == list)?;
        let pane = self.panes.get(list)?;
        let at = pane.tabs.iter().position(|&tab| tab == id)?;
        let in_front = pane.active == id;
        let shown = self.lists().contains(&list);
        if in_front && shown {
            self.put_away(list);
        }
        let pane = self.panes.get_mut(list)?;
        pane.tabs.remove(at);
        if in_front && let Some(next) = super::tabs::neighbour(&pane.tabs, at) {
            pane.active = next;
            if shown {
                self.bring_out(list);
                self.lay_out();
            }
        }
        Some((order, at))
    }

    /// Takes the folder of tab `id` out of its set, and its pane off the screen. The tab is in no list then. Where it stood
    /// for the set, the folder nearest to it does from now on, and the list goes on in that one's pane. A set of one
    /// folder is none any more: a tab like any other.
    pub(super) fn leave_set(&mut self, id: TabId) {
        let lead = self.lead_of(id);
        let Some(mut set) = self.sets.remove(&lead) else {
            return;
        };
        let next = nearest(&set.laid, id).unwrap_or(lead);
        let pane = self.pane_showing(id);
        set.laid.take_out(id);
        set.homes.remove(&id);
        if set.active == id {
            set.active = next;
        }
        let lead = if id == lead {
            self.hand_the_list_on(id, next);
            next
        } else {
            lead
        };
        if set.laid.count() > 1 {
            self.sets.insert(lead, set);
        }
        if let Some(pane) = pane {
            self.arranged.take_out(pane);
            let had_keyboard = self.active_pane == pane;
            self.remove_pane(pane);
            if had_keyboard {
                let to = self.pane_showing(next).unwrap_or_else(|| self.main_list());
                self.give_keyboard(to);
            }
        }
    }

    /// The list that has tab `old` gets `new` in its place, a folder of the same set. If the two are on screen, the list is
    /// `new`'s pane's from now on.
    fn hand_the_list_on(&mut self, old: TabId, new: TabId) {
        let Some(list) = self.list_with(old) else {
            return;
        };
        let to = self.pane_showing(new);
        let Some(pane) = self.panes.get_mut(list) else {
            return;
        };
        for tab in &mut pane.tabs {
            if *tab == old {
                *tab = new;
            }
        }
        if pane.active != old {
            return;
        }
        let Some(to) = to.filter(|&to| to != list) else {
            pane.active = new;
            return;
        };
        let tabs = std::mem::replace(&mut pane.tabs, vec![old]);
        if let Some(pane) = self.panes.get_mut(to) {
            *pane = Pane { tabs, active: new };
        }
        for here in &mut self.lists {
            if *here == list {
                *here = to;
            }
        }
    }

    /// Tiles the folders of `incoming`, whose tabs are in no list, at `spot` among the panes on screen. They are folders of
    /// the set in front of `list` from then on, which there is one of now. Gives the pane of the first.
    fn join(&mut self, list: usize, incoming: &Mosaic<TabId>, spot: &Spot<usize>) -> Option<usize> {
        let front = self.panes.get(list)?.active;
        let tabs = incoming.panes();
        let panes: Vec<(TabId, usize)> = tabs.iter().map(|&tab| (tab, self.add_pane(Pane::of(tab)))).collect();
        let pane_of = |tab: TabId| {
            panes
                .iter()
                .find(|(here, _)| *here == tab)
                .map_or(list, |(_, pane)| *pane)
        };
        let first = pane_of(*tabs.first()?);
        // The spot can be beside a pane that has gone with the tab that was in front.
        if !self.arranged.place(first, spot) {
            self.arranged.place(first, &Spot::Edge(Side::End));
        }
        self.arranged.graft(first, &incoming.map(pane_of));
        let set = self.sets.entry(front).or_insert_with(|| TabSet::of(front));
        for tab in tabs {
            // Where it is, `keep_arranged` says.
            set.laid.place(tab, &Spot::Edge(Side::End));
        }
        for tab in set.laid.panes() {
            if let Some(held) = self.tabs.get(&tab) {
                set.homes.entry(tab).or_insert_with(|| held.location.clone());
            }
        }
        self.keep_arranged();
        Some(first)
    }

    /// The pane whose list a folder tiled at `spot` belongs to.
    fn list_at(&self, spot: &Spot<usize>) -> usize {
        let beside = match spot {
            Spot::Beside(pane, _) | Spot::Swap(pane) => *pane,
            Spot::Between(_) | Spot::Edge(_) => self.active_pane,
        };
        self.list_of(beside)
    }

    /// Tiles tab `id` at `spot` among the panes on screen: it leaves its list, and its folder is one of those of the tab in
    /// front there. A tab that stands for a set brings all of its folders. The tab in front gives its place to the one
    /// beside it in the list first, and as the only one it stays and is tiled with a copy of itself.
    pub fn tile_tab(&mut self, id: TabId, spot: &Spot<usize>, cx: &mut Context<Self>) {
        let Some(from) = self.list_with(id) else {
            return;
        };
        if self.choosing.is_some() {
            return;
        }
        let in_front = self.pane_showing(id).is_some();
        // A set over its own folders goes nowhere.
        if in_front && self.sets.contains_key(&id) {
            return;
        }
        let before = self.before();
        let alone = self.panes.get(from).is_some_and(|pane| pane.tabs.len() == 1);
        // A second list that is hidden doesn't take the place of the only tab there is to see.
        let incoming = if alone && self.lists() == [from] {
            let Some(copy) = self.copy_of(id) else {
                return;
            };
            self.open_like(copy, id, cx);
            Mosaic::of(copy)
        } else {
            let set = self.sets.remove(&id);
            if alone {
                self.close_list(from);
            } else {
                self.leave_list(id);
            }
            set.map_or_else(|| Mosaic::of(id), |set| set.laid)
        };
        let list = self.list_at(spot);
        if let Some(pane) = self.join(list, &incoming, spot) {
            self.give_keyboard(pane);
        }
        self.settle(&before, cx);
    }

    /// Tiles a folder at `spot` among the panes on screen, as one more of the tab in front there. Its items are shown as the
    /// active tab's are.
    pub fn tile_folder(&mut self, location: Location, spot: &Spot<usize>, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(Some(location.clone()), cx) {
            return;
        }
        let before = self.before();
        let (view, tiles) = self
            .active_tab()
            .map_or((ViewMode::List, None), |tab| (tab.usual.view(), tab.tiles));
        let id = self.new_tab_id();
        self.tabs
            .insert(id, Tab::blank(id, location, view, None).with_tiles(tiles));
        self.open_like(id, self.active_tab_id(), cx);
        let list = self.list_at(spot);
        if let Some(pane) = self.join(list, &Mosaic::of(id), spot) {
            self.give_keyboard(pane);
        }
        self.settle(&before, cx);
    }

    /// Tiles several folders: the first at `spot`, and each further one beside the one before it.
    pub fn tile_folders(
        &mut self,
        locations: impl IntoIterator<Item = Location>,
        spot: &Spot<usize>,
        cx: &mut Context<Self>,
    ) {
        let mut spot = spot.clone();
        for location in locations {
            self.tile_folder(location, &spot, cx);
            spot = self.spot_beside(self.active_pane);
        }
    }

    /// A new tab on the folder of `id`, in no list yet.
    pub(super) fn copy_of(&mut self, id: TabId) -> Option<TabId> {
        let tab = self.tabs.get(&id)?;
        let (location, view, tiles) = (tab.location.clone(), tab.usual.view(), tab.tiles);
        let copy = self.new_tab_id();
        self.tabs
            .insert(copy, Tab::blank(copy, location, view, None).with_tiles(tiles));
        Some(copy)
    }

    /// Gives the folder in `pane` a tab of its own again: at place `index` of the list of its set, or right after the set.
    /// The rest of the set stays in front.
    pub fn untile(&mut self, pane: usize, index: Option<usize>, cx: &mut Context<Self>) {
        if !self.is_in_set(pane) {
            return;
        }
        let Some(id) = self.panes.get(pane).map(|pane| pane.active) else {
            return;
        };
        let before = self.before();
        let lead = self.lead_of(id);
        self.leave_set(id);
        let lead = if id == lead { self.active_lead(lead) } else { lead };
        let list = self.list_with(lead).unwrap_or_else(|| self.main_list());
        if let Some(pane) = self.panes.get_mut(list) {
            let after = pane.tabs.iter().position(|&tab| tab == lead).map_or(0, |at| at + 1);
            let at = index.unwrap_or(after).min(pane.tabs.len());
            pane.tabs.insert(at, id);
        }
        self.settle(&before, cx);
    }

    /// The tab in front of the list that `gone` stood in front of, now that it has left it.
    fn active_lead(&self, gone: TabId) -> TabId {
        let list = self.list_of(self.active_pane);
        self.panes.get(list).map_or(gone, |pane| pane.active)
    }

    /// Gives every folder of the set of tab `lead` a tab of its own, in the order they read in. The one that has the
    /// keyboard stays on screen.
    pub fn split_up(&mut self, lead: TabId, cx: &mut Context<Self>) {
        let Some(set) = self.sets.get(&lead) else {
            return;
        };
        let before = self.before();
        let (tabs, stays) = (set.laid.panes(), set.active);
        for &tab in tabs.iter().filter(|&&tab| tab != stays) {
            self.leave_set(tab);
        }
        if let Some(list) = self.list_with(stays)
            && let Some(pane) = self.panes.get_mut(list)
            && let Some(at) = pane.tabs.iter().position(|&tab| tab == stays)
        {
            pane.tabs.splice(at..=at, tabs);
        }
        self.settle(&before, cx);
    }

    /// Closes the folder of tab `id`, one of a set's: the others share its room.
    pub(super) fn close_folder(&mut self, id: TabId, cx: &mut Context<Self>) {
        let lead = self.lead_of(id);
        let Some(laid) = self.sets.get(&lead).map(|set| set.laid.clone()) else {
            return;
        };
        let before = self.before();
        self.leave_set(id);
        let closed = self.tabs.remove(&id);
        if let Some(folder) = closed.as_ref().map(ClosedFolder::of) {
            self.remember_closed(ClosedTab::folder(folder, Was::Tiled { id, laid }));
        }
        self.let_tab_go(id, closed, cx);
        self.settle(&before, cx);
    }

    /// Tab `old` came back as `new`: what was closed out of its set before it finds it again.
    pub(super) fn closed_as(&mut self, old: TabId, new: TabId) {
        for closed in &mut self.closed_tabs {
            if let Was::Tiled { laid, .. } = &mut closed.was {
                laid.rename(old, new);
            }
        }
    }

    /// Puts a folder that was closed out of a set back where it was, if the set's other folders are still the same ones.
    /// Gives its new tab.
    pub(super) fn reopen_in_set(&mut self, id: TabId, laid: &Mosaic<TabId>, folder: &ClosedFolder) -> Option<TabId> {
        let mut rest = laid.clone();
        rest.take_out(id);
        let lead = self.lead_of(*rest.panes().first()?);
        let there = match self.sets.get(&lead) {
            Some(set) => set.laid.clone(),
            None => Mosaic::of(lead),
        };
        let same = there.count() == rest.count() && rest.panes().into_iter().all(|tab| there.has(tab));
        if !same || self.list_with(lead).is_none() {
            return None;
        }
        let new = self.new_tab_id();
        self.tabs.insert(new, folder.tab(new));
        self.closed_as(id, new);
        let mut laid = laid.clone();
        laid.rename(id, new);
        let set = self.sets.entry(lead).or_insert_with(|| TabSet::of(lead));
        set.homes.insert(new, folder.location.clone());
        set.active = new;
        set.laid = laid;
        if let Some(list) = self.list_with(lead).filter(|list| self.lists().contains(list))
            && self.panes.get(list).is_some_and(|pane| pane.active == lead)
        {
            self.add_pane(Pane::of(new));
            self.lay_out();
        }
        Some(new)
    }
}

/// The folder of `laid` next to `id` in reading order: the one after it, or before the last.
fn nearest(laid: &Mosaic<TabId>, id: TabId) -> Option<TabId> {
    let tabs = laid.panes();
    let at = tabs.iter().position(|&tab| tab == id)?;
    tabs.get(at + 1).or_else(|| tabs.get(at.checked_sub(1)?)).copied()
}
