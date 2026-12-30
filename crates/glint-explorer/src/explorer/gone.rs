//! What an operation took from where it was leaves the lists at once, what Undo puts back returns to them, and what was
//! renamed has its new name in the results of every search.
//!
//! Reading a folder again can take seconds on the disk that has just moved or deleted something, and nothing reads a
//! search's results again. The operation's report says which items went, so every list that has them loses them as the
//! notice comes up. The read that follows only confirms it. A tab on screen in a folder that went is read again too, which
//! takes it to the nearest folder that is still there.

use super::history::checkable;
use super::in_comments;
use super::model::{Explorer, ROWS_IN_BACKGROUND, let_go};
use super::nav::same_item;
use super::ops::gone_along;
use super::ops_types::{FileOp, ItemResult, MoveItem, Performed};
use super::tab::{PathSet, Selection, Tab};
use super::types::{ExplorerEvent, FindRun, Inside, TabId};
use super::undo_types::UndoAction;
use crate::persistence;
use glint_model::entries::{FileEntry, child_path};
use glint_model::location::{Location, Moves};
use glint_model::paths::{into_text, name_there, path_key};
use gpui_kit::{AppContext as _, Context};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How long after an operation on a phone the tabs that show it are read again: by then, the read that selects what the
/// operation did has begun.
const READ_BY_THEN: Duration = Duration::from_millis(250);

/// Some items, each with everything in it.
#[derive(Default)]
pub(super) struct Items {
    paths: PathSet,
    /// The length of the shortest path. No folder with a shorter one is among them.
    shortest: usize,
}

impl<'a> FromIterator<&'a Path> for Items {
    fn from_iter<I: IntoIterator<Item = &'a Path>>(paths: I) -> Self {
        let paths: PathSet = paths.into_iter().collect();
        let shortest = paths.iter().map(|path| path.as_os_str().len()).min();
        Self {
            shortest: shortest.unwrap_or_default(),
            paths,
        }
    }
}

impl Items {
    /// Whether `path` is one of them, or in one.
    fn have(&self, path: &Path) -> bool {
        let long_enough = |at: &&Path| at.as_os_str().len() >= self.shortest;
        let mut at = path.ancestors().take_while(long_enough);
        at.any(|at| self.paths.contains(at))
    }
}

/// What the lists follow.
#[derive(Default)]
struct Change {
    /// What isn't where it was any more.
    went: Items,
    /// What is back where it was, maybe in place of something that went for it.
    back: Items,
    /// What has another name, which comes alone.
    renamed: Moves,
}

impl Change {
    /// What `op` did, as `performed` says. One deleted for good has no new place in that, and neither has one that was
    /// skipped. So when not everything was done, all that `op` was given may have gone. One moved to where it was is
    /// still there.
    fn of(op: &FileOp, performed: &Performed) -> Self {
        let (given, puts_back): (&[PathBuf], bool) = match op {
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => (paths, false),
            FileOp::Move { sources, .. } if !performed.completed => (sources, false),
            FileOp::Move { .. } => (&[], false),
            FileOp::MoveBack { .. } | FileOp::Restore { .. } => (&[], true),
            FileOp::Copy { .. } | FileOp::CopyInto { .. } | FileOp::Rename { .. } => return Self::default(),
        };
        let items = performed.items.iter();
        let elsewhere = |item: &&ItemResult| item.to.as_deref().is_some_and(|to| !same_item(to, &item.from));
        let moved = items.clone().filter(elsewhere).map(|item| &item.from);
        let into_others = restored_into_others(op, performed);
        Self {
            went: moved.chain(given).map(PathBuf::as_path).collect(),
            back: items
                .filter(|_| puts_back)
                .filter_map(|item| item.to.as_deref())
                .chain(into_others.iter().map(PathBuf::as_path))
                .collect(),
            renamed: Moves::default(),
        }
    }

    fn takes(&self, path: &Path) -> bool {
        self.went.have(path) && !self.back.have(path)
    }

    /// `list` once it has followed, if anything in it changes.
    fn applied(&self, list: &List) -> Option<List> {
        if !self.renamed.is_empty() {
            return self.with_names(list);
        }
        let (went, stay): (Vec<_>, Vec<_>) = list.entries.iter().partition(|entry| self.takes(&entry.path));
        let (back, away): (Vec<_>, Vec<_>) = list.lost.iter().partition(|entry| self.back.have(&entry.path));
        (!went.is_empty() || !back.is_empty()).then(|| List {
            entries: stay.into_iter().chain(back).cloned().collect(),
            lost: away.into_iter().chain(went).cloned().collect(),
            renamed: Vec::new(),
        })
    }

    /// `list` with the new names, if anything in it has one.
    fn with_names(&self, list: &List) -> Option<List> {
        let there = list.entries.iter().map(|entry| self.renamed.path(&entry.path));
        let there: Vec<Option<PathBuf>> = there.collect();
        if there.iter().all(Option::is_none) {
            return None;
        }
        let mut renamed = Vec::new();
        let entries = list.entries.iter().zip(there).map(|(entry, there)| {
            let Some(there) = there else {
                return entry.clone();
            };
            if let (Some(was), Some(now)) = (entry.path.to_str(), there.to_str()) {
                renamed.push((was.to_owned(), now.to_owned()));
            }
            entry.at(there)
        });
        Some(List {
            entries: entries.collect(),
            lost: list.lost.clone(),
            renamed,
        })
    }
}

/// Where the folders are that `op` restored into one of their name. `performed` has only what went in, each from the
/// path of its folder in the Recycle Bin, and nothing of an empty one.
fn restored_into_others(op: &FileOp, performed: &Performed) -> HashSet<PathBuf> {
    let FileOp::Restore { items, .. } = op else {
        return HashSet::new();
    };
    let went: HashMap<&Path, &Path> = performed.went().into_iter().collect();
    let into_other = |item: &&MoveItem| match went.get(item.path.as_path()) {
        Some(to) => to.parent().is_some_and(|folder| !same_item(folder, &item.folder)),
        None => performed.completed,
    };
    let items = items.iter().filter(into_other);
    items.map(|item| child_path(&item.folder, &item.name)).collect()
}

/// The results of a tab's search, or its folder's list.
#[derive(Clone)]
struct List {
    entries: Arc<[FileEntry]>,
    /// What went from the results, for Undo to bring back. A folder is read again for that.
    lost: Arc<[FileEntry]>,
    /// The path that each renamed item had, with the one it has. Those that aren't valid Unicode are left out.
    renamed: Vec<(String, String)>,
}

/// The results of `tab`'s search, if they are what was `found`, or else its folder's list.
pub(super) fn entries_of(tab: &mut Tab, found: bool) -> Option<&mut Arc<[FileEntry]>> {
    if found {
        tab.find.as_mut().map(|find| &mut find.entries)
    } else {
        tab.listing.as_mut().map(|listing| &mut listing.entries)
    }
}

impl Explorer {
    /// The lists follow what `op` did, as `performed` says, and views that list folders themselves list them again. When
    /// it was cancelled, or failed partway, that doesn't say what became of everything, and a folder that was moved into
    /// one of its name is still there if a file in it was skipped: what may have gone is looked for on disk.
    pub(super) fn follow(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let mut change = Change::of(op, performed);
        if !performed.completed {
            self.drop_missing(std::mem::take(&mut change.went), cx);
        }
        self.follow_merged(op, performed, cx);
        self.change_lists(change, cx);
        self.read_devices_again(op, cx);
        cx.emit(ExplorerEvent::ListAgain);
    }

    /// The tabs on screen that show a folder of a phone are read again once `op` was on one: Windows doesn't tell what
    /// changes there. One that is being read by then anyway, for what `op` did to be selected in it, isn't.
    fn read_devices_again(&self, op: &FileOp, cx: &mut Context<Self>) {
        if !op.changes_a_device() {
            return;
        }
        let on_device = |id| {
            let tab = self.tabs.get(&id)?;
            (tab.location.is_on_device() && tab.find.is_none()).then_some((id, tab.nav.seq))
        };
        let shown: Vec<(TabId, u64)> = self.visible_tabs().into_iter().filter_map(on_device).collect();
        if shown.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(READ_BY_THEN).await;
            this.update(cx, |this, cx| {
                for (id, seq) in shown {
                    if this.tabs.get(&id).is_some_and(|tab| tab.nav.seq == seq) {
                        this.reload(Some(id), cx).detach();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Of a folder that was moved into one of its name, Windows tells only what was in it. When nothing is left of it, what
    /// Glint knows of the folder goes along as well, and the lists let go of it. Undo takes that back, unless something
    /// was known of the other folder too, which would go with it.
    fn follow_merged(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let FileOp::Move { sources, dest } = op else {
            return;
        };
        let told: HashSet<&Path> = performed.items.iter().map(|item| item.from.as_path()).collect();
        let along = gone_along(sources, dest);
        let untold = sources
            .iter()
            .filter(|from| !told.contains(from.as_path()) && !along(from));
        let into = |from: &PathBuf| Some((from.clone(), dest.join(name_there(from)?)));
        let merged: HashMap<PathBuf, PathBuf> = untold.filter_map(into).collect();
        if merged.is_empty() {
            return;
        }
        let gone = self.source.missing(merged.keys().cloned().collect());
        cx.spawn(async move |this, cx| {
            let gone = gone.await;
            let along: Vec<_> = gone.iter().filter_map(|from| Some((from, merged.get(from)?))).collect();
            this.update(cx, |this, cx| {
                let was_in = |item: &MoveItem| along.iter().any(|(from, _)| item.folder.starts_with(from));
                if let Some(step) = this.ops.undo.last()
                    && let UndoAction::MoveBack(items) = &step.action
                    && items.iter().any(was_in)
                {
                    // What was in the folder has taken along what is known of it already.
                    let back = items.iter().map(|item| (&item.path, item.folder.join(&item.name)));
                    let back = back.collect();
                    let unshared = along.iter().filter(|(_, to)| !persistence::knows(cx, to, &back));
                    let back = unshared.map(|(from, to)| (to, from)).collect();
                    this.ops.merged.insert(step.id, back);
                }
                this.take_along(&along.iter().copied().collect(), cx);
                this.drop_gone(&gone, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Takes those of `items`, and of what searches found in them, that aren't on disk out of the lists.
    pub(super) fn drop_missing(&mut self, items: Items, cx: &mut Context<Self>) {
        if items.paths.is_empty() {
            return;
        }
        let finds = self.tabs.values().filter_map(|tab| tab.find.as_ref());
        let found: Vec<Arc<[FileEntry]>> = finds.map(|find| find.entries.clone()).collect();
        let source = self.source.clone();
        let looked_for = cx.background_spawn(async move {
            let found = found.iter().flat_map(|entries| entries.iter());
            let in_them = found.map(|entry| entry.path.as_path()).filter(|path| items.have(path));
            let all: HashSet<&Path> = items.paths.iter().chain(in_them).collect();
            let on_disk = |path: &&Path| checkable(&Location::from_path(path)).is_some();
            all.into_iter().filter(on_disk).map(Path::to_path_buf).collect()
        });
        cx.spawn(async move |this, cx| {
            let gone = source.missing(looked_for.await).await;
            this.update(cx, |this, cx| this.drop_gone(&gone, cx)).ok();
        })
        .detach();
    }

    /// Takes the items at `gone`, which aren't on disk any more, out of the lists.
    pub(super) fn drop_gone(&mut self, gone: &[PathBuf], cx: &mut Context<Self>) {
        let went = gone.iter().map(PathBuf::as_path).collect();
        let change = Change {
            went,
            ..Change::default()
        };
        self.change_lists(change, cx);
    }

    /// Everything selected that has another name in `moves` stays selected, and the lists of items from many folders have
    /// its new name: the results of searches, the Gallery and Recent. A folder is read again for that, and what the tabs
    /// `along` show is looked for anew.
    pub(super) fn follow_names(&mut self, moves: &Moves, along: &[TabId], cx: &mut Context<Self>) {
        let change = Arc::new(Change {
            renamed: moves.renamed(),
            ..Change::default()
        });
        if change.renamed.is_empty() {
            return;
        }
        let of_many = |tab: &Tab| !tab.location.is_folder_path();
        let tabs = self.tabs.values().filter(|tab| !along.contains(&tab.id));
        let tabs = tabs.filter(|tab| tab.find.is_some() || of_many(tab) || change.renamed.touches(&tab.location));
        let tabs: Vec<(TabId, bool)> = tabs.map(|tab| (tab.id, of_many(tab))).collect();
        for (id, has) in tabs {
            self.change_tab(id, has, &change, cx);
        }
    }

    /// Has every list follow `change`, on screen or not. A folder on screen is read again as well. Recent and the
    /// Gallery have items of many folders, and are read again only for what came back.
    fn change_lists(&mut self, change: Change, cx: &mut Context<Self>) {
        let change = Arc::new(change);
        let items = change.went.paths.iter().chain(change.back.paths.iter());
        let folders: HashSet<&Path> = items.filter_map(Path::parent).collect();
        if folders.is_empty() {
            return;
        }
        let on_screen = self.visible_tabs();
        let tabs: Vec<TabId> = self.tabs.keys().copied().collect();
        for id in tabs {
            let Some(tab) = self.tabs.get(&id) else {
                continue;
            };
            let (has, read) = match &tab.location {
                Location::Disk(folder) | Location::Device(folder) => {
                    let has = folders.iter().any(|at| same_item(at, folder));
                    (has, has)
                }
                Location::Place(_) => (true, !change.back.paths.is_empty()),
                Location::Archive { .. } => (false, false),
            };
            if has || tab.find.is_some() {
                self.change_tab(id, has, &change, cx);
            }
            if read && on_screen.contains(&id) {
                self.confirm_soon(id, cx);
            }
        }
        self.leave_gone(change.went.paths.iter().filter(|path| change.takes(path)), cx);
    }

    /// Reads the folder of every tab on screen again that is one of `went`, or in one. Windows tells nothing when a folder
    /// above the one that is watched goes. The way back down of any tab ends that led into one of them.
    fn leave_gone<'a>(&mut self, went: impl Iterator<Item = &'a Path>, cx: &mut Context<Self>) {
        // As text, as a tab's folder can be spelled in other letters.
        let key = |path: &Path| path_key(&into_text(path));
        let way = |id: TabId, to: &Location| -> Option<(TabId, HashSet<String>)> {
            let folder = to.is_folder_path().then(|| to.to_path_buf())?;
            Some((id, folder.ancestors().map(key).collect()))
        };
        let shown = self.visible_tabs().into_iter();
        let shown: Vec<_> = shown.filter_map(|id| way(id, &self.tabs.get(&id)?.location)).collect();
        let down = self.tabs.values().filter_map(|tab| way(tab.id, tab.below.as_ref()?));
        let down: Vec<_> = down.collect();
        if shown.is_empty() && down.is_empty() {
            return;
        }
        let went: HashSet<String> = went.map(key).collect();
        for (id, above) in shown {
            if !above.is_disjoint(&went) {
                self.confirm_soon(id, cx);
            }
        }
        for (id, way) in down {
            if !way.is_disjoint(&went) {
                self.update_tab(id, |tab| tab.below = None);
                self.tab_changed(id, cx);
            }
        }
    }

    /// Has tab `id`'s selection follow `change`, the results of its search, and its folder's list if that `has` some of
    /// it. A frozen folder keeps what went in its place, and dims it once it is read again.
    fn change_tab(&mut self, id: TabId, has: bool, change: &Arc<Change>, cx: &mut Context<Self>) {
        let Some(was) = self.tabs.get(&id).map(|tab| tab.selection.clone()) else {
            return;
        };
        if was.iter().any(|path| change.takes(path)) {
            let left: Vec<&Path> = was.iter().filter(|path| !change.takes(path)).collect();
            let keep = |path: Option<&Path>| path.filter(|path| !change.takes(path)).map(Path::to_path_buf);
            let focus = keep(was.focus()).or_else(|| left.last().map(|path| path.to_path_buf()));
            let focus = focus.or_else(|| self.instead_of(was.focus()?, id, change));
            let anchor = keep(was.anchor()).or_else(|| focus.clone());
            let selection = Selection {
                paths: Arc::new(left.into_iter().collect()),
                anchor,
                focus,
            };
            // What went is back only with Undo: it doesn't take the place of a selection lost before.
            if let Some(tab) = self.tabs.get_mut(&id).filter(|tab| tab.lost.is_none()) {
                tab.keep_if_lost(&selection);
            }
            self.replace_selection(id, selection, cx);
        } else if !change.renamed.is_empty() {
            let mut selection = was;
            selection.follow(&change.renamed);
            self.replace_selection(id, selection, cx);
        }

        let has = has && !self.freezes.holds(id);
        let lists = [true, false].into_iter().filter(move |&found| found || has);
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let long = |found| entries_of(tab, found).is_some_and(|entries| entries.len() > ROWS_IN_BACKGROUND);
        let long = lists.clone().any(long);
        let before = tab.changing.take().filter(|pass| !pass.is_ready());
        if !long && before.is_none() {
            for found in lists {
                if let Some(list) = self.list(id, found) {
                    self.list_instead(id, found, &list, change.applied(&list), cx);
                }
            }
            return;
        }
        // Copying what stays of 100,000 items takes some 50 ms. One pass comes after the other: at the same time, each
        // would throw away what the other did.
        let change = change.clone();
        tab.changing = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            for found in lists {
                while let Ok(Some(list)) = this.update(cx, |this, _| this.list(id, found)) {
                    let (change, from) = (change.clone(), list.clone());
                    let now = cx.background_spawn(async move { change.applied(&from) }).await;
                    let done = this.update(cx, |this, cx| this.list_instead(id, found, &list, now, cx));
                    if done.unwrap_or(true) {
                        break;
                    }
                }
            }
        }));
    }

    /// The item that comes to the place of `path` in tab `id`'s list, or the last one that `change` leaves before it. The
    /// keyboard stands there when all that was selected went, and nothing is selected.
    fn instead_of(&self, path: &Path, id: TabId, change: &Change) -> Option<PathBuf> {
        let rows = &self.tabs.get(&id)?.rows;
        let at = rows.position_of(path)?;
        let stays = |at: &usize| rows.get(*at).is_some_and(|entry| !change.takes(&entry.path));
        let next = (at..rows.len()).find(stays).or_else(|| (0..at).rev().find(stays))?;
        Some(rows.get(next)?.path.clone())
    }

    fn list(&mut self, id: TabId, found: bool) -> Option<List> {
        let tab = self.tabs.get_mut(&id)?;
        let entries = entries_of(tab, found)?.clone();
        let lost = tab.find.as_ref().filter(|_| found).map(|find| find.lost.clone());
        Some(List {
            entries,
            lost: lost.unwrap_or_default(),
            renamed: Vec::new(),
        })
    }

    /// Has tab `id` show `now`, if there is one, instead of `was`. Another list is there by now if the folder was read
    /// again, which is newer, or if the search has found more: `false`, as that has to follow too.
    fn list_instead(&mut self, id: TabId, found: bool, was: &List, now: Option<List>, cx: &mut Context<Self>) -> bool {
        let tab = self.tabs.get_mut(&id);
        let (Some(now), Some(tab)) = (now, tab) else {
            return true;
        };
        let Some(entries) = entries_of(tab, found) else {
            return true;
        };
        if !Arc::ptr_eq(entries, &was.entries) {
            let_go(Some(now.entries), cx);
            return !found;
        }
        let_go(Some(std::mem::replace(entries, now.entries)), cx);
        if let Some(find) = tab.find.as_mut().filter(|_| found) {
            find.lost = now.lost;
            rename_inside(&mut find.inside, &now.renamed);
        }
        self.rebuild_rows(id, cx);
        self.tab_changed(id, cx);
        true
    }

    /// Reads tab `id`'s folder again, unless what follows the operation does so first. A read that began before the
    /// operation would bring back what went, until the next one.
    fn confirm_soon(&mut self, id: TabId, cx: &mut Context<Self>) {
        let folder = self.tabs.get(&id).filter(|tab| tab.find.is_none());
        let Some(seq) = folder.map(|tab| tab.nav.seq) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            this.update(cx, |this, cx| {
                if this.tabs.get(&id).is_some_and(|tab| tab.nav.seq == seq) {
                    this.reload(Some(id), cx).detach();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Gives what a search found and isn't on screen the names of `moves`. Back brings it back as it is, and takes out what it
/// doesn't find under its name.
pub(super) fn name_results(run: &mut FindRun, moves: &Moves) {
    let change = Change {
        renamed: moves.renamed(),
        ..Change::default()
    };
    if change.renamed.is_empty() {
        return;
    }
    let list = List {
        entries: run.entries.clone(),
        lost: run.lost.clone(),
        renamed: Vec::new(),
    };
    if let Some(now) = change.with_names(&list) {
        run.entries = now.entries;
        rename_inside(&mut run.inside, &now.renamed);
    }
}

/// What was found inside files is kept by their paths: `renamed` has the one that each had, with the one it has.
fn rename_inside(inside: &mut Inside, renamed: &[(String, String)]) {
    let marked = |(was, now): &(String, String)| (in_comments::key(was), in_comments::key(now));
    let all: Vec<_> = renamed.iter().cloned().chain(renamed.iter().map(marked)).collect();
    for paths in [&mut inside.only, &mut inside.expanded] {
        if all.iter().any(|(was, _)| paths.contains(was)) {
            let paths = Arc::make_mut(paths);
            // All of them go first: two can have changed names.
            let went: Vec<_> = all.iter().filter(|(was, _)| paths.remove(was)).collect();
            paths.extend(went.into_iter().map(|(_, now)| now.clone()));
        }
    }
    if renamed.iter().any(|(was, _)| inside.hits.contains_key(was)) {
        let hits = Arc::make_mut(&mut inside.hits);
        let went = renamed
            .iter()
            .filter_map(|(was, now)| Some((now.clone(), hits.remove(was)?)));
        let went: Vec<_> = went.collect();
        hits.extend(went);
    }
}

#[cfg(test)]
mod tests {
    use super::super::ops_types::{Confirmation, Deleting, MoveItem, Taken};
    use super::*;

    #[test]
    fn an_item_is_taken_once_it_left_its_place_with_nothing_there_instead() {
        let paths = || vec![PathBuf::from("C:\\a\\1"), PathBuf::from("C:\\a\\2")];
        let taken = |op: &FileOp, completed: bool, items: &[(&str, Option<&str>)]| -> Vec<PathBuf> {
            let items = items.iter().map(|(from, to)| ItemResult {
                from: from.into(),
                to: to.map(PathBuf::from),
            });
            let performed = Performed {
                completed,
                cancelled: false,
                items: items.collect(),
                uncarried: Vec::new(),
            };
            let change = Change::of(op, &performed);
            paths().into_iter().filter(|path| change.takes(path)).collect()
        };
        let without_a_place = ("C:\\a\\2", None);
        let delete = FileOp::Delete {
            paths: paths(),
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        };
        let binned = ("C:\\a\\1", Some("C:\\$Recycle.Bin\\1"));
        assert_eq!(taken(&delete, true, &[binned, without_a_place]), paths());
        assert_eq!(taken(&FileOp::Purge { paths: paths() }, true, &[]), paths());
        let to = |dest: &str| FileOp::Move {
            sources: paths(),
            dest: dest.into(),
        };
        let moved = ("C:\\a\\1", Some("C:\\b\\1"));
        assert_eq!(taken(&to("C:\\b"), true, &[moved, without_a_place]), paths()[..1]);
        assert_eq!(taken(&to("C:\\b"), false, &[moved]), paths(), "the other may have gone");
        let in_place = ("C:\\a\\1", Some("C:\\A\\1"));
        assert_eq!(taken(&to("C:\\a"), true, &[in_place]), paths()[..0]);
        let copy = FileOp::Copy {
            sources: paths(),
            dest: "C:\\b".into(),
        };
        assert_eq!(taken(&copy, true, &[moved]), paths()[..0]);
        let binned = Path::new("C:\\$Recycle.Bin\\1");
        let restore = FileOp::Restore {
            items: MoveItem::back(&paths()[0], binned.into()).into_iter().collect(),
            taken: Taken::Replace,
        };
        let restored = ("C:\\$Recycle.Bin\\1", Some("C:\\a\\1"));
        let replaced = ("C:\\a\\1", Some("C:\\$Recycle.Bin\\2"));
        assert_eq!(taken(&restore, true, &[restored, replaced]), paths()[..0]);
    }

    #[test]
    fn items_have_what_is_in_them_and_no_more() {
        let items: Items = ["C:\\a\\1", "C:\\long\\way\\down"].map(Path::new).into_iter().collect();
        for (path, has) in [
            ("C:\\a\\1", true),
            ("C:\\a\\1\\in\\it", true),
            ("C:\\a\\10", false),
            ("C:\\a", false),
            ("C:\\long\\way", false),
        ] {
            assert_eq!(items.have(Path::new(path)), has, "{path}");
        }
        assert!(!Items::default().have(Path::new("C:\\a")));
    }
}
