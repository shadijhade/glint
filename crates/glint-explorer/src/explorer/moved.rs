//! What Glint renamed or moved itself takes along what Glint knows of it: the tabs in it with their Back and Forward, the
//! closed tabs, and all that is saved of it: pins, its own view, saved searches, workspaces and visits. What another
//! program does is followed once somebody goes there ([`Explorer::go_after`]): Windows tells that a folder went, and only
//! instant search where to.

use super::gone::name_results;
use super::history::Visit;
use super::model::{Explorer, ROWS_IN_BACKGROUND};
use super::tab::{ScrollMemo, Selection, Tab, folder_key, is_above};
use super::types::{ExplorerEvent, FindRun, NavOptions, Notice, TabId};
use crate::persistence;
use glint_core::index::Elsewhere;
use glint_model::location::{Location, Moves, Place};
use gpui_kit::{Context, Task};
use std::path::PathBuf;
use std::sync::Arc;

impl Explorer {
    /// Says where what was at `location` is ([`Notice::Elsewhere`]), after the notice that it isn't there: when somebody
    /// knows. Tab `id` showed it, or was to.
    pub(super) fn say_where_it_went(&self, id: TabId, location: &Location, cx: &mut Context<Self>) {
        let was = location.to_path_buf();
        if !was.is_absolute() {
            return;
        }
        let looking = self.source.elsewhere(was);
        let path = location.text().into_owned();
        cx.spawn(async move |this, cx| {
            if let Some(elsewhere) = looking.await {
                let notice = Notice::Elsewhere {
                    path,
                    tab: id,
                    elsewhere,
                };
                this.update(cx, |_, cx| cx.emit(ExplorerEvent::Notice(notice))).ok();
            }
        })
        .detach();
    }

    /// Opens what was at `path` where it is now, or the Recycle Bin, in tab `id`, or in the one shown when that is closed.
    /// What Glint knows of the item that went goes along, as if Glint had moved it itself. The task resolves whether a
    /// folder opened.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_after(&mut self, id: TabId, path: &str, elsewhere: &Elsewhere, cx: &mut Context<Self>) -> Task<bool> {
        self.activate_tab(id, cx);
        let Some(now) = &elsewhere.now else {
            return self.navigate_task(Location::Place(Place::RecycleBin), NavOptions::default(), cx);
        };
        let moves = Moves::from_iter([(&elsewhere.item, now)]);
        self.take_along(&moves, cx);
        let there = moves.text(path).unwrap_or_else(|| path.to_owned());
        self.go_to(&there, cx)
    }

    /// Takes what Glint knows of the items in `moves` along to where they are now.
    pub(super) fn take_along(&mut self, moves: &Moves, cx: &mut Context<Self>) {
        if moves.is_empty() {
            return;
        }
        // Glint's own list of recent files is a file of its own, which every Glint writes. Recent is read again once
        // it has them where they are now.
        let following = self.source.recent_follows(moves.clone());
        cx.spawn(async move |this, cx| {
            following.await;
            this.update(cx, Self::reload_recents).ok();
        })
        .detach();
        // The saved state and the explorer each have a copy, and the explorer's is saved over the other one.
        persistence::follow(cx, moves);
        if self.memory.follow(moves) {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
        let closed = self.closed_tabs.iter_mut().flat_map(|closed| &mut closed.folders);
        let homes = self.sets.values_mut().flat_map(|set| set.homes.values_mut());
        let compared = self.compare.pair.iter_mut().flatten();
        for location in closed.map(|folder| &mut folder.location).chain(homes).chain(compared) {
            go_along(location, moves);
        }
        for held in &mut self.ops.basket {
            if let Some(there) = moves.text(held) {
                *held = there;
            }
        }
        let tabs = self.tabs.iter_mut();
        let along: Vec<TabId> = tabs.filter_map(|(id, tab)| tab.follow(moves).then_some(*id)).collect();
        for &id in &along {
            self.freezes.release(id, &self.ops.cut);
            let find = self.tabs.get(&id).and_then(|tab| tab.find.as_ref());
            if let Some((query, wider)) = find.map(|find| (find.query.clone(), find.again())) {
                self.run_find_again(id, &query, &wider, cx).detach();
            } else if self.visible_tabs().contains(&id) {
                // Its items are listed by the paths they had. A tab that isn't on screen is read when it is shown.
                self.reload(Some(id), cx).detach();
            }
            cx.emit(ExplorerEvent::TabChanged(id));
        }
        self.follow_names(moves, &along, cx);
        self.sync_watches();
        // Also for the closed tabs, which are saved with the session.
        self.changed(cx);
    }
}

/// Takes `location` along, and says whether it went.
fn go_along(location: &mut Location, moves: &Moves) -> bool {
    let there = moves.location(location);
    let went = there.is_some();
    if let Some(there) = there {
        *location = there;
    }
    went
}

/// Takes `path` along.
fn path_along(path: &mut PathBuf, moves: &Moves) {
    if let Some(there) = moves.path(path) {
        *path = there;
    }
}

impl Tab {
    /// Takes the tab along, with its history. Whether the folder it shows, or the one its search is in, has another path.
    fn follow(&mut self, moves: &Moves) -> bool {
        for visit in self.back.iter_mut().chain(&mut self.forward) {
            visit.follow(moves);
        }
        let was = self.folder_key();
        let mut went = go_along(&mut self.location, moves);
        if let Some(find) = &mut self.find {
            went |= go_along(&mut find.scope, moves);
        }
        if let Some(below) = &mut self.below {
            go_along(below, moves);
        }
        // It can have gone out of the folder shown.
        self.below.take_if(|below| !is_above(&self.location, below));
        if went {
            self.selection.follow(moves);
            if let Some(lost) = &mut self.lost {
                lost.follow(moves);
            }
            let changed = self.changed.iter_mut().flat_map(|changed| &mut changed.files);
            for path in self.newest.iter_mut().chain(changed) {
                path_along(path, moves);
            }
            let now = self.folder_key();
            follow_scroll(&mut self.scroll, &was, &now);
            // The folder of its archive is watched by what the listing says, before it is read again.
            if let Some(archive) = self.listing.as_mut().and_then(|listing| listing.archive.as_mut()) {
                path_along(&mut archive.outer, moves);
            }
            // A read that is under way is of the path it had. One of a folder that the tab is on its way to goes on.
            if !self.loading {
                self.nav.overtake();
            }
        }
        went
    }
}

impl Visit {
    fn follow(&mut self, moves: &Moves) {
        // What was selected can be the item that moved, in a folder that didn't. It can also be 100,000 items, so a folder
        // that nothing went from isn't gone through. The results of a search, and what the Gallery shows, are of any folder.
        let is_folder = self.search.is_none() && self.location.is_folder_path();
        if !is_folder || moves.touches(&self.location) {
            self.selection.follow(moves);
        }
        let was = folder_key(&self.location);
        go_along(&mut self.location, moves);
        follow_scroll(&mut self.scroll, &was, &folder_key(&self.location));
        if let Some(search) = &mut self.search {
            let went = go_along(&mut search.scope, moves);
            let long = |run: &FindRun| run.entries.len() > ROWS_IN_BACKGROUND && moves.any_in(&search.scope);
            if went || search.run.as_ref().is_some_and(long) {
                // Its results have the paths they had, or are too many to go through here: it is searched for again.
                search.run = None;
            } else if let Some(run) = &mut search.run {
                name_results(run, moves);
            }
        }
    }
}

/// Where the folder `was` was scrolled is where it is as `now`, in a list and in a grid.
fn follow_scroll(scroll: &mut Option<ScrollMemo>, was: &str, now: &str) {
    if let Some(memo) = scroll
        && let Some(shown_as) = memo.key.strip_prefix(was)
        && (shown_as.is_empty() || shown_as.starts_with(':'))
    {
        memo.key = format!("{now}{shown_as}");
    }
}

impl Selection {
    pub(super) fn follow(&mut self, moves: &Moves) {
        if self.iter().any(|path| moves.path(path).is_some()) {
            let there: Vec<_> = self
                .iter()
                .map(|path| moves.path(path).unwrap_or_else(|| path.into()))
                .collect();
            self.paths = Arc::new(there.iter().map(PathBuf::as_path).collect());
        }
        for path in [&mut self.anchor, &mut self.focus].into_iter().flatten() {
            path_along(path, moves);
        }
    }
}
