//! Compare panes: in two panes, each pane's items say how they differ from the same name in the other pane (Only here,
//! Newer, Different, Older), and "diff only" hides the identical ones. The comparing is glint-model's
//! [`compare_entries`].
//!
//! # How it works
//!
//! [`Comparison`] is the answer for one pane: the status of every item by lowercase name, the counts of each status,
//! and the paths that differ and that a sync would copy (only here and newer). [`compare_listings_deep`] is the pure
//! function that makes it from two listings. The explorer keeps one per pane ([`Explorer::comparison_of`]) and
//! refreshes them from its `changed` hook, so nothing has to ask: a folder opened in either pane, a listing that
//! changed on disk, Show hidden items, Folder sizes arriving, a pane switching tabs, or the flags turned on all make
//! the answer again. A refresh whose inputs are the same as the last one's does nothing (the inputs are compared by
//! identity: the listings' `Arc`s, the sizes' versions).
//!
//! Up to [`IN_BACKGROUND`] entries are compared on the spot (a hash lookup each: well under a millisecond a
//! thousand), so the first frame after a folder opens already has its marks; more than that are compared on a
//! background thread and the marks arrive when it is done. A newer refresh makes an older answer stale. An answer is
//! kept with the two folders it is for: while a pane that moved is compared again, the last answer stays for the
//! same folders (a listing that changed), and is read for no other (the bar says it is comparing, and Sync waits).
//!
//! When there is no comparison: not in two panes; the flag off; the pane shows a search, or something that is not a
//! folder, or the other pane has no listing; both panes show the same folder.
//!
//! Diff only is a filter of the rows ([`RowDiffs`] in the [`RowSpec`](super::rows::RowSpec)): the pane's rows leave
//! out the items that are the same, after the hidden items (so the hidden count is the same) and before the box's
//! text. When it leaves nothing, `Tab::rows` is empty and the views say "No differences in this pane".
//!
//! # Compared deeper
//!
//! With Subfolders or Contents on in the compare bar's options, the left pane asks glint-core to compare the
//! two folders all the way down ([`glint_core::compare::compare_folders`]), on core's threads. Its answer
//! ([`DeepAnswer`]) says how each top-level item compares (a folder is "different" when anything inside differs) and
//! what Sync copies each way, into the folder each goes in. The rows' statuses then come from it (an item it covers
//! takes its status; any other is compared as usual), and Sync uses its copies ([`Explorer::sync_pane`]).
//!
//! - It is asked only while the panes are compared, the left pane shows a folder on disk and the right one a folder
//!   it can write to, and one of the two options is on. Whatever the left pane's listing, the right pane's listing,
//!   the options, Show hidden items or the exclusions change, it is asked again; a newer ask stops the older one in
//!   core (`cancel_compare`), and so does turning it off or leaving compare panes.
//! - The last answer stays while it is worked out again for the same folders and options, so the marks don't
//!   flicker; another pair of folders or other options clears it at once.
//! - An error is kept for the bar to say ("Couldn't compare deeper: ..."), but a cancel is not one.
//! - Core is reached through [`DeepCore`], which tests replace.

use super::Tab;
use super::model::{Explorer, Prefs};
use super::ops::{notify_failed, run_op_busy};
use super::ops_types::{CopyingInto, Failing, FileOp, JobKind, MoveItem, OpNotice, OtherPane, Working};
use super::source::Fut;
use super::tab::{PathSet, Selection};
use super::types::{ExplorerEvent, TabId};
use crate::core_bridge::CallError;
use glint_model::entries::{DiffStatus, FileEntry, compare_entries, is_hidden, is_link};
use glint_model::location::Location;
use glint_model::paths::path_key;
use gpui_kit::{AppContext as _, Context, Task};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// Listings with more entries than this (both panes together) are compared on a background thread.
const IN_BACKGROUND: usize = 20_000;

/// The answer for one pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Comparison {
    /// Every item of the pane (hidden ones only while they are shown), by lowercase name.
    pub diffs: HashMap<String, DiffStatus>,
    /// Items the other pane doesn't have (or has as another kind).
    pub unique: usize,
    /// Items modified later than their match in the other pane.
    pub newer: usize,
    /// Items with the same date as their match but another size.
    pub differ: usize,
    /// Items modified earlier than their match in the other pane.
    pub older: usize,
    /// Items that match the other pane's in date and size.
    pub same: usize,
    /// Folders that both panes have, by lowercase name, of which nobody knows whether they are the same, as the size of one
    /// isn't known. They are the same in [`Self::diffs`], and left out where only differences are shown.
    pub uncompared: HashSet<String>,
    /// "Subfolders too" leaves the uncompared ones out: it has looked inside the others, or they are links.
    pub left_out: bool,
    /// "Subfolders too" can't look inside any: one of the panes shows an archive, a phone, a search or a folder that is
    /// closed to this account, or it was tried and failed.
    pub out_of_reach: bool,
    /// The paths of every item that is not the same, in the pane's listing order.
    pub diff_paths: Vec<PathBuf>,
    /// The paths a sync into the other pane would copy: only here, and newer.
    pub sync_paths: Vec<PathBuf>,
}

/// What of a pane isn't different from the other pane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Alike {
    /// [`Comparison::same`].
    pub same: usize,
    /// How many [`Comparison::uncompared`] has.
    pub uncompared: usize,
    /// [`Comparison::left_out`].
    pub left_out: bool,
    /// [`Comparison::out_of_reach`].
    pub out_of_reach: bool,
}

impl Alike {
    /// Whether there is any item that is the same, or may be.
    #[must_use]
    pub fn any(self) -> bool {
        self.same + self.uncompared > 0
    }
}

impl Comparison {
    /// What isn't different.
    #[must_use]
    pub fn alike(&self) -> Alike {
        Alike {
            same: self.same,
            uncompared: self.uncompared.len(),
            left_out: self.left_out,
            out_of_reach: self.out_of_reach,
        }
    }

    /// How `entry` differs from its namesake in the other pane; `None` for a name the comparison has no entry for
    /// (a hidden item that isn't shown), and for a folder that nobody compared.
    #[must_use]
    pub fn status(&self, entry: &FileEntry) -> Option<DiffStatus> {
        if self.uncompared.contains(&entry.lower) {
            return None;
        }
        self.diffs.get(&entry.lower).copied()
    }

    /// How many items are not the same.
    #[cfg(test)]
    #[must_use]
    pub fn differences(&self) -> usize {
        self.unique + self.newer + self.differ + self.older
    }
}

/// [`compare_listings_deep`] without a deeper comparison.
#[cfg(test)]
pub(super) fn compare_listings(
    own: &[FileEntry],
    other: &[FileEntry],
    show_hidden: bool,
    own_sizes: Option<&HashMap<String, u64>>,
    other_sizes: Option<&HashMap<String, u64>>,
) -> Comparison {
    compare_listings_deep(own, other, show_hidden, own_sizes, other_sizes, None, false)
}

/// Compares the items of `own` with the namesakes in `other` (`comparison`): `own_sizes` and `other_sizes` are the
/// folders' sizes "Folder sizes" measured, by name, which decide whether two folders of the same name differ.
/// Hidden items are left out of both unless `show_hidden`. `deep` has the deeper comparison's statuses for this pane
/// (by lowercase name): an item it covers takes its status; any other is compared by name, kind, date and size. It has
/// looked inside the folders when `looked_inside`, and knows of one without a status that something is left out there.
pub(super) fn compare_listings_deep(
    own: &[FileEntry],
    other: &[FileEntry],
    show_hidden: bool,
    own_sizes: Option<&HashMap<String, u64>>,
    other_sizes: Option<&HashMap<String, u64>>,
    deep: Option<&HashMap<String, DiffStatus>>,
    looked_inside: bool,
) -> Comparison {
    let others: HashMap<&str, &FileEntry> = other
        .iter()
        .filter(|e| show_hidden || !is_hidden(e))
        .map(|e| (e.lower.as_str(), e))
        .collect();
    let mut out = Comparison {
        left_out: true,
        ..Comparison::default()
    };
    for entry in own {
        if !show_hidden && is_hidden(entry) {
            continue;
        }
        let namesake = others.get(entry.lower.as_str()).copied();
        let own_size = own_sizes
            .filter(|_| entry.dir)
            .and_then(|s| s.get(&entry.name))
            .copied();
        let other_size = namesake
            .filter(|o| o.dir)
            .and_then(|o| other_sizes.and_then(|s| s.get(&o.name)).copied());
        let deeper = deep.and_then(|d| d.get(&entry.lower).copied());
        // What is measured of a link is nothing, wherever it leads.
        let is_linked = is_link(entry) || namesake.is_some_and(is_link);
        let [own_size, other_size] = [own_size, other_size].map(|size| size.filter(|_| !is_linked));
        let status = deeper.unwrap_or_else(|| compare_entries(entry, namesake, own_size, other_size));
        let is_left_out = looked_inside || is_linked;
        let is_guess = entry.dir && deeper.is_none() && (is_left_out || own_size.and(other_size).is_none());
        out.diffs.insert(entry.lower.clone(), status);
        match status {
            DiffStatus::Unique => {
                out.unique += 1;
                out.diff_paths.push(entry.path.clone());
                out.sync_paths.push(entry.path.clone());
            }
            DiffStatus::Newer => {
                out.newer += 1;
                out.diff_paths.push(entry.path.clone());
                out.sync_paths.push(entry.path.clone());
            }
            DiffStatus::Differ => {
                out.differ += 1;
                out.diff_paths.push(entry.path.clone());
            }
            DiffStatus::Older => {
                out.older += 1;
                out.diff_paths.push(entry.path.clone());
            }
            DiffStatus::Same if is_guess => {
                out.uncompared.insert(entry.lower.clone());
                out.left_out &= is_left_out;
            }
            DiffStatus::Same => out.same += 1,
        }
    }
    out
}

/// The comparison a [`RowSpec`](super::rows::RowSpec) filters by when "diff only" is on. Equal when it is the same
/// answer (`version`), so a spec compare never walks the map.
#[derive(Clone, Debug)]
pub struct RowDiffs {
    pub version: u64,
    pub comparison: Arc<Comparison>,
}

impl PartialEq for RowDiffs {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
    }
}

/// One pane's answer, and the tab and folders it is for.
#[derive(Clone, Debug)]
struct Compared {
    tab: TabId,
    /// The folders compared: the pane's, then the other pane's.
    at: (Location, Location),
    version: u64,
    comparison: Arc<Comparison>,
}

/// One pane's answer as it is worked out, before it is numbered.
struct Answer {
    tab: TabId,
    at: (Location, Location),
    comparison: Comparison,
}

/// What one pane puts in a comparison: the tab, its listing and sizes (`None` when it can't be compared).
#[derive(Clone)]
struct Side {
    tab: TabId,
    location: Location,
    /// The listing's entries; `None` for a search, or no listing.
    entries: Option<Arc<[FileEntry]>>,
    sizes: Option<Arc<HashMap<String, u64>>>,
    sizes_version: u64,
    /// The listing, even under a search (the other pane's side of a comparison).
    listed: Option<Arc<[FileEntry]>>,
    /// The tab has opened its first folder.
    ready: bool,
    /// A search's results are shown (`find`).
    searching: bool,
    /// What keeps the deeper comparison out of the folder.
    barred: Barred,
}

/// What keeps the deeper comparison, which reads files and folders by their paths, out of a folder.
#[derive(Clone, Copy)]
struct Barred {
    /// The folder is inside an archive or on a phone.
    off_disk: bool,
    /// Windows keeps the folder closed to this account.
    closed: bool,
}

/// What a refresh was made from, to tell a second refresh with the same inputs from a real change.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    show_hidden: bool,
    panes: Vec<(TabId, Location, usize, usize, u64, usize, usize)>,
    /// The deeper answer's number, and whether each pane reads it.
    deep: (u64, bool, bool),
    /// [`Comparison::out_of_reach`].
    out_of_reach: bool,
}

/// The folder that one of the two panes is in and the other isn't, although it has it too, when a person goes through two
/// trees side by side and has taken only the first of two steps: what the two sides show has nothing to do with each other
/// then. `pair` are the folders that last belonged together, `now` those shown, with what is in them. `None` for any other
/// two, which are meant to be compared.
fn step_ahead(pair: &[Location; 2], now: &[Location; 2], listed: [&[FileEntry]; 2]) -> Option<String> {
    let names = |at: &Location| -> Vec<String> { path_key(&at.text()).split(['\\', '/']).map(str::to_owned).collect() };
    let (mut pair, now) = (pair.each_ref().map(names), now.each_ref().map(names));
    // Compared with itself, or with one in it, a folder is where a person sets out to find the other one.
    if pair[0].starts_with(&pair[1]) || pair[1].starts_with(&pair[0]) {
        return None;
    }
    loop {
        if let [Some(one), Some(other)] = [0, 1].map(|side| now[side].strip_prefix(pair[side].as_slice())) {
            let next = |ahead: &[String], behind: &[String], there: &[FileEntry]| {
                let next = ahead.strip_prefix(behind)?.first()?;
                let folder = there.iter().find(|entry| entry.dir && entry.lower == *next)?;
                Some(folder.name.clone())
            };
            return next(one, other, listed[1]).or_else(|| next(other, one, listed[0]));
        }
        // Up from folders of one name: those above belong together too.
        let [one, other] = pair.each_mut().map(Vec::pop);
        if one.is_none() || one != other {
            return None;
        }
    }
}

/// The explorer's comparison state (a field of [`Explorer`]).
#[derive(Default)]
pub(super) struct CompareState {
    /// The panes that are compared, or were last.
    sides: Option<[usize; 2]>,
    /// The answer for each of the two.
    panes: [Option<Compared>; 2],
    /// The two folders shown that last belonged together.
    pub(super) pair: Option<[Location; 2]>,
    /// The folder only one of the panes went into from there ([`step_ahead`]).
    ahead: Option<String>,
    key: Option<Key>,
    /// Numbers the refreshes, so a background answer to an older one is dropped.
    seq: u64,
    /// Numbers the answers ([`RowDiffs::version`]).
    version: u64,
    /// The deeper comparison (Subfolders, Contents).
    deep: DeepState,
    /// How the deeper comparison reaches core.
    core: DeepCore,
}

impl Explorer {
    /// The two panes that are compared, while a comparison is on.
    #[must_use]
    pub fn compared_panes(&self) -> Option<[usize; 2]> {
        self.compare.sides.filter(|_| self.dual_view.compare)
    }

    /// Which side of the comparison `pane` is, 0 or 1, while one is on.
    #[must_use]
    pub fn compared_side(&self, pane: usize) -> Option<usize> {
        self.compared_panes()?.iter().position(|&side| side == pane)
    }

    /// Whether `pane` is one of the two that a comparison would be of now: the panes on screen when there are two, and
    /// of more than two the active one and the one used before it.
    fn pair(&self) -> Option<[usize; 2]> {
        let (one, other) = match *self.on_screen().as_slice() {
            [first, second] => (first, second),
            [] | [_] => return None,
            _ => (self.active_pane, self.other_pane(self.active_pane)?),
        };
        Some([one.min(other), one.max(other)])
    }

    /// Ends the comparison when `pane`, which is going, is one of the two compared.
    pub(super) fn stop_comparing(&mut self, pane: usize) {
        if self.compare.sides.is_some_and(|sides| sides.contains(&pane)) {
            self.compare.sides = None;
            self.dual_view.compare = false;
            self.dual_view.diff_only = false;
        }
    }

    /// Ctrl+Shift+M: compare two panes, or stop. In one pane it opens the second pane (on the folder you're in)
    /// with the comparison on. Turning it on or off starts with every item shown.
    pub fn toggle_compare_panes(&mut self, cx: &mut Context<Self>) {
        if self.keeps_to_one_tab(None, cx) {
            return;
        }
        if !self.is_split() {
            self.toggle_dual(cx);
        }
        self.dual_view.compare = !self.dual_view.compare;
        if self.dual_view.compare {
            self.compare.sides = self.pair();
            self.compare.pair = None;
            self.compare.ahead = None;
        }
        self.dual_view.diff_only = false;
        self.settle_comparison(cx);
    }

    /// "Show only the differences" in the compare bar, and "Show identical items" in the empty
    /// state.
    pub fn toggle_diff_only(&mut self, cx: &mut Context<Self>) {
        self.dual_view.diff_only = !self.dual_view.diff_only;
        self.settle_comparison(cx);
    }

    /// Previous versions' Compare for a folder: two panes, `now` on the left and `then` on the right, compared. The
    /// second navigation happens once the first folder is in.
    pub fn compare_with_version(&mut self, now: Location, then: Location, cx: &mut Context<Self>) -> Task<()> {
        if self.keeps_to_one_tab(Some(then.clone()), cx) {
            return Task::ready(());
        }
        if !self.is_split() {
            self.toggle_dual(cx);
        }
        let sides = self.pair();
        // Now and not once the folders are in: by then something else can have the keyboard.
        if let Some([_, right]) = sides {
            self.focus_pane(right, cx);
        }
        let panes: Vec<TabId> = sides.iter().flatten().map(|&pane| self.pane_tab_id(pane)).collect();
        cx.spawn(async move |this, cx| {
            let Some(&left) = panes.first() else {
                return;
            };
            let first = this.update(cx, |this, cx| {
                let options = super::types::NavOptions {
                    tab: Some(left),
                    ..Default::default()
                };
                this.navigate_task(now, options, cx)
            });
            if let Ok(first) = first {
                first.await;
            }
            if let Some(&right) = panes.get(1) {
                let second = this.update(cx, |this, cx| {
                    let options = super::types::NavOptions {
                        tab: Some(right),
                        ..Default::default()
                    };
                    this.navigate_task(then, options, cx)
                });
                if let Ok(second) = second {
                    second.await;
                }
            }
            this.update(cx, |this, cx| {
                this.dual_view.compare = sides.is_some();
                this.compare.sides = sides;
                this.dual_view.diff_only = false;
                this.settle_comparison(cx);
            })
            .ok();
        })
    }

    /// How the items of `tab` differ from the other pane's: the answer for the tab on screen in a pane while the
    /// panes are being compared; `None` otherwise (and when the answer for the folders the panes show isn't in
    /// yet).
    #[must_use]
    pub fn comparison_of(&self, tab: TabId) -> Option<Arc<Comparison>> {
        self.answer_for(tab).map(|compared| compared.comparison.clone())
    }

    /// The comparison a tab's rows are filtered by: the answer, while "diff only" is on.
    pub(super) fn diff_filter(&self, tab: TabId) -> Option<RowDiffs> {
        if !self.dual_view.diff_only {
            return None;
        }
        self.answer_for(tab).map(|compared| RowDiffs {
            version: compared.version,
            comparison: compared.comparison.clone(),
        })
    }

    /// The answer for `tab` while the panes are being compared, if it is for the folders the two panes show now. A
    /// pane that moved keeps the answer for its last folders while a big pair is compared again in the background;
    /// that answer says nothing about the new ones, and Sync must not copy by it.
    fn answer_for(&self, tab: TabId) -> Option<&Compared> {
        let side = self.compared_side(self.pane_of(tab)?)?;
        let compared = self.compare.panes.get(side)?.as_ref().filter(|c| c.tab == tab)?;
        let other = self.pane_tab_id(*self.compared_panes()?.get(1 - side)?);
        let shows = |tab: TabId, at: &Location| self.tabs.get(&tab).is_some_and(|t| t.location == *at);
        (shows(tab, &compared.at.0) && shows(other, &compared.at.1)).then_some(compared)
    }

    /// After a flag changed: the comparison is made again, the rows of both panes follow, everyone is told.
    fn settle_comparison(&mut self, cx: &mut Context<Self>) {
        self.refresh_comparison(cx);
        for tab in self.visible_tabs() {
            self.rebuild_rows(tab, cx);
        }
        cx.notify();
    }

    /// Makes the comparison again if anything it is made from changed. Called by `changed`; cheap when nothing did.
    pub(super) fn refresh_comparison(&mut self, cx: &mut Context<Self>) {
        let _span = crate::perf::span("refresh comparison");
        let Some(compared) = self
            .compared_panes()
            .filter(|sides| sides.iter().all(|&side| self.is_on_screen(side)))
        else {
            self.stop_deep();
            self.clear_comparison(cx);
            return;
        };
        let prefs = Prefs::read(cx);
        let show_hidden = prefs.list.show_hidden;
        let sides: Vec<Side> = compared
            .iter()
            .map(|&pane| self.side_of(self.pane_tab_id(pane)))
            .collect();
        // The deeper comparison first: its answer is part of what the comparison is made from.
        self.refresh_deep(&sides, &prefs, cx);
        let deep: Vec<Option<Arc<HashMap<String, DiffStatus>>>> =
            (0..2).map(|i| self.deep_statuses(&sides, i, &prefs)).collect();
        self.compare.deep.valid = [deep[0].is_some(), deep[1].is_some()];
        let has_failed = prefs.compare.subfolders && !self.compare.deep.error.is_empty();
        let out_of_reach = has_failed
            || sides
                .iter()
                .any(|side| side.barred.off_disk || side.barred.closed || side.searching);
        let key = Key {
            show_hidden,
            panes: sides
                .iter()
                .map(|s| {
                    let ptr = |e: &Option<Arc<[FileEntry]>>| e.as_ref().map_or(0, |e| e.as_ptr() as usize);
                    (
                        s.tab,
                        s.location.clone(),
                        ptr(&s.entries),
                        s.entries.as_ref().map_or(0, |e| e.len()),
                        s.sizes_version,
                        ptr(&s.listed),
                        s.listed.as_ref().map_or(0, |e| e.len()),
                    )
                })
                .collect(),
            deep: (self.compare.deep.version, deep[0].is_some(), deep[1].is_some()),
            out_of_reach,
        };
        if self.compare.key.as_ref() == Some(&key) {
            return;
        }
        self.compare.key = Some(key);
        self.compare.seq += 1;
        let seq = self.compare.seq;
        if let [Some(one), Some(other)] = [&sides[0].listed, &sides[1].listed] {
            let now = [sides[0].location.clone(), sides[1].location.clone()];
            let pair = self.compare.pair.as_ref();
            self.compare.ahead = pair.and_then(|pair| step_ahead(pair, &now, [one, other]));
            if self.compare.ahead.is_none() {
                self.compare.pair = Some(now);
            }
        }

        // Each pane's job: its entries, the other pane's listing, and both folders' sizes.
        let mut jobs: Vec<Option<Job>> = Vec::new();
        for i in 0..2 {
            let (own, other) = (&sides[i], &sides[1 - i]);
            let same_folder = own.location.same(&other.location);
            let job = match (&own.entries, &other.listed) {
                (Some(entries), Some(listed)) if own.location.is_folder_path() && !same_folder => Some(Job {
                    tab: own.tab,
                    at: (own.location.clone(), other.location.clone()),
                    own: entries.clone(),
                    other: listed.clone(),
                    own_sizes: own.sizes.clone(),
                    other_sizes: other.sizes.clone(),
                    deep: deep[i].clone(),
                    looked_inside: deep[i].is_some() && prefs.compare.subfolders,
                    out_of_reach,
                }),
                _ => None,
            };
            jobs.push(job);
        }
        let total: usize = jobs.iter().flatten().map(|j| j.own.len() + j.other.len()).sum();
        if total <= IN_BACKGROUND {
            let answers = jobs.iter().map(|j| j.as_ref().map(|j| j.run(show_hidden))).collect();
            self.apply_comparison(answers, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let answers: Vec<Option<Answer>> = cx
                .background_spawn(async move { jobs.iter().map(|j| j.as_ref().map(|j| j.run(show_hidden))).collect() })
                .await;
            this.update(cx, |this, cx| {
                if this.compare.seq == seq {
                    this.apply_comparison(answers, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Everything about one pane that a comparison reads.
    fn side_of(&self, tab: TabId) -> Side {
        let t = self.tabs.get(&tab);
        let location = t.map(|t| t.location.clone()).unwrap_or_default();
        let searching = t.is_some_and(|t| t.find.is_some());
        let listed = t.and_then(Tab::shared_entries);
        let run = self.size_run(&location);
        Side {
            tab,
            entries: listed.clone().filter(|_| !searching),
            sizes: run.map(|r| r.sizes.clone()),
            sizes_version: run.map_or(0, |r| r.version),
            listed,
            location,
            ready: t.is_some_and(|t| t.ready),
            searching,
            barred: Barred {
                off_disk: t.is_some_and(|t| t.archive().is_some() || t.location.is_on_device()),
                closed: t.is_some_and(Tab::is_closed),
            },
        }
    }

    /// Puts the answers in, and rebuilds the rows that read them.
    fn apply_comparison(&mut self, answers: Vec<Option<Answer>>, cx: &mut Context<Self>) {
        let mut touched: Vec<TabId> = Vec::new();
        for (i, answer) in answers.into_iter().enumerate().take(2) {
            if let Some(old) = &self.compare.panes[i] {
                touched.push(old.tab);
            }
            self.compare.panes[i] = answer.map(|Answer { tab, at, comparison }| {
                self.compare.version += 1;
                touched.push(tab);
                Compared {
                    tab,
                    at,
                    version: self.compare.version,
                    comparison: Arc::new(comparison),
                }
            });
        }
        if self.dual_view.diff_only {
            touched.sort();
            touched.dedup();
            for tab in touched {
                self.rebuild_rows(tab, cx);
            }
        }
        cx.notify();
    }

    /// The flag went off, or there is one pane: no answers, and the rows come back whole.
    fn clear_comparison(&mut self, cx: &mut Context<Self>) {
        self.compare.key = None;
        self.compare.seq += 1;
        self.compare.deep.valid = [false, false];
        let had: Vec<TabId> = self
            .compare
            .panes
            .iter_mut()
            .filter_map(|p| p.take().map(|c| c.tab))
            .collect();
        if had.is_empty() {
            return;
        }
        for tab in had {
            self.rebuild_rows(tab, cx);
        }
        cx.notify();
    }
}

/// One pane's comparison, ready to run anywhere.
struct Job {
    tab: TabId,
    /// The folders compared: the pane's, then the other pane's.
    at: (Location, Location),
    own: Arc<[FileEntry]>,
    other: Arc<[FileEntry]>,
    own_sizes: Option<Arc<HashMap<String, u64>>>,
    other_sizes: Option<Arc<HashMap<String, u64>>>,
    /// The deeper comparison's statuses for this pane.
    deep: Option<Arc<HashMap<String, DiffStatus>>>,
    /// That has looked inside the folders.
    looked_inside: bool,
    /// [`Comparison::out_of_reach`].
    out_of_reach: bool,
}

impl Job {
    fn run(&self, show_hidden: bool) -> Answer {
        let comparison = compare_listings_deep(
            &self.own,
            &self.other,
            show_hidden,
            self.own_sizes.as_deref(),
            self.other_sizes.as_deref(),
            self.deep.as_deref(),
            self.looked_inside,
        );
        Answer {
            tab: self.tab,
            at: self.at.clone(),
            comparison: Comparison {
                out_of_reach: self.out_of_reach,
                ..comparison
            },
        }
    }
}

/// What the deeper comparison is asked: the arguments of `compare_folders`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct DeepRequest {
    /// The left pane's folder, as text: glint-core compares folders given so.
    pub left: String,
    /// The right pane's folder.
    pub right: String,
    /// Compare what is inside the subfolders too.
    pub subfolders: bool,
    /// Read the files' contents when their sizes and dates don't settle it.
    pub contents: bool,
    /// Hidden items count (Show hidden items).
    pub hidden: bool,
    /// Names the comparison skips (Settings, Find files, Exclusions).
    pub exclude: Vec<String>,
}

impl DeepRequest {
    /// The folders with the options that change the answer: an answer is for that key only.
    pub(super) fn key(&self) -> String {
        // Debug quotes each name, so no two requests share a key.
        format!(
            "{:?}",
            (
                self.left.to_lowercase(),
                self.right.to_lowercase(),
                self.subfolders,
                self.contents,
                self.hidden,
                &self.exclude
            )
        )
    }
}

/// Core's answer to a deeper comparison (`FolderDiff`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct DeepAnswer {
    /// How each item at the top of the left folder compares, by lowercase name. An item not here (a folder, while
    /// Subfolders is off) is compared by name, kind, date and size as usual.
    pub left: Arc<HashMap<String, DiffStatus>>,
    /// The same for the right folder.
    pub right: Arc<HashMap<String, DiffStatus>>,
    /// What Sync copies to the right: what is missing there, and files newer here, each into the folder it goes in.
    pub to_right: Arc<[MoveItem]>,
    /// What Sync copies to the left.
    pub to_left: Arc<[MoveItem]>,
}

/// A status as core words it.
fn status_of(word: &str) -> Option<DiffStatus> {
    Some(match word {
        "unique" => DiffStatus::Unique,
        "newer" => DiffStatus::Newer,
        "older" => DiffStatus::Older,
        "differ" => DiffStatus::Differ,
        "same" => DiffStatus::Same,
        _ => return None,
    })
}

impl From<glint_core::compare::FolderDiff> for DeepAnswer {
    fn from(diff: glint_core::compare::FolderDiff) -> Self {
        let statuses = |words: HashMap<String, &'static str>| -> Arc<HashMap<String, DiffStatus>> {
            Arc::new(
                words
                    .into_iter()
                    .filter_map(|(name, word)| status_of(word).map(|status| (name, status)))
                    .collect(),
            )
        };
        // Each copy goes into its folder under the name it has.
        let copies = |list: Vec<glint_core::compare::Copy>| -> Arc<[MoveItem]> {
            list.into_iter()
                .map(|c| MoveItem {
                    name: c.path.file_name().unwrap_or_default().to_os_string(),
                    path: c.path,
                    folder: c.folder,
                })
                .collect()
        };
        DeepAnswer {
            left: statuses(diff.left),
            right: statuses(diff.right),
            to_right: copies(diff.to_right),
            to_left: copies(diff.to_left),
        }
    }
}

/// How the deeper comparison reaches glint-core: the real one in the app, a fake in tests.
#[derive(Clone)]
pub(super) struct DeepCore {
    /// Compares the folders. `Err(CallError::Cancelled)` when a newer ask or a stop overtook it.
    pub compare: Rc<dyn Fn(DeepRequest) -> Fut<Result<DeepAnswer, CallError>>>,
    /// Stops the comparison running, if any.
    pub cancel: Rc<dyn Fn()>,
}

impl Default for DeepCore {
    fn default() -> Self {
        DeepCore {
            compare: Rc::new(core_compare),
            cancel: Rc::new(glint_core::compare::cancel_compare),
        }
    }
}

/// `compare_folders` on core's runtime, so the UI thread never waits for the disk.
fn core_compare(request: DeepRequest) -> Fut<Result<DeepAnswer, CallError>> {
    Box::pin(async move {
        let DeepRequest {
            left,
            right,
            subfolders,
            contents,
            hidden,
            exclude,
        } = request;
        glint_core::host::async_runtime::spawn(glint_core::compare::compare_folders(
            left.into(),
            right.into(),
            subfolders,
            contents,
            hidden,
            exclude,
        ))
        .await
        .map_err(CallError::from)
        .and_then(|answer| answer.map_err(CallError::new))
        .map(DeepAnswer::from)
    })
}

/// What an ask was made from, to tell a repeat from a change: the request, and the two listings by identity.
#[derive(Clone, Debug, PartialEq)]
struct Asked {
    key: String,
    left: (usize, usize),
    right: (usize, usize),
}

/// The deeper comparison's state.
#[derive(Default)]
pub(super) struct DeepState {
    /// What was asked last (`DeepRequest::key`); the answer is for that and nothing else. Empty when nothing is.
    key: String,
    running: bool,
    result: Option<Arc<DeepAnswer>>,
    /// Why it failed; empty when it didn't, or was stopped.
    error: String,
    /// Numbers the asks: an answer to an older one is dropped.
    seq: u64,
    /// Numbers the changes of `result`, which the comparisons are made from.
    version: u64,
    asked: Option<Asked>,
    /// Waits for the answer; dropping it stops waiting.
    task: Option<Task<()>>,
    /// Whether each pane's comparison reads `result` now (it is for the folders and options the pane is in).
    valid: [bool; 2],
}

impl Explorer {
    /// Whether the deeper comparison is being worked out (the bar's spinner).
    #[must_use]
    pub fn deep_running(&self) -> bool {
        self.compare.deep.running
    }

    /// Why the deeper comparison failed, for the bar to say; empty if it didn't (a stop is no failure).
    #[must_use]
    pub fn deep_error(&self) -> &str {
        &self.compare.deep.error
    }

    /// What Sync in `pane` copies when the folders were compared deeper: the items, each into its folder (subfolders
    /// too). `None` when they weren't, or the answer is for other folders or options.
    #[must_use]
    pub fn deep_sync_items(&self, pane: usize) -> Option<Arc<[MoveItem]>> {
        if !self.compare.deep.valid.get(pane).copied().unwrap_or(false) {
            return None;
        }
        let result = self.compare.deep.result.as_ref()?;
        Some(if pane == 0 {
            result.to_right.clone()
        } else {
            result.to_left.clone()
        })
    }

    /// Replaces how the deeper comparison reaches core (tests).
    #[cfg(test)]
    pub(super) fn set_deep_core(&mut self, core: DeepCore) {
        self.compare.core = core;
    }

    /// The compare bar's Select differences: every item of `pane` that isn't the same, selected, the first focused.
    pub fn select_differences(&mut self, pane: usize, cx: &mut Context<Self>) {
        let tab = self.pane_tab_id(pane);
        let Some(comparison) = self.comparison_of(tab) else {
            return;
        };
        let Some(first) = comparison.diff_paths.first().cloned() else {
            return;
        };
        let paths: PathSet = comparison.diff_paths.iter().map(PathBuf::as_path).collect();
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: Some(first.clone()),
            focus: Some(first),
        };
        self.apply_selection(tab, selection, cx);
    }

    /// The folder that only one of the two compared panes is in, though the other one has it too: Sync waits until that one
    /// opens it, as it would copy into the wrong folder.
    #[must_use]
    pub fn sync_waits_for(&self) -> Option<&str> {
        self.compare.ahead.as_deref()
    }

    /// The compare bar's Sync in `pane`: copies to the other pane what is only here and what is newer here. Deeper
    /// (Subfolders or Contents on) it is what core said, into the folders it goes in, subfolders too; otherwise the
    /// top level's unique and newer items go to the other pane's folder. Nothing while it waits ([`Self::sync_waits_for`]).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn sync_pane(&mut self, pane: usize, cx: &mut Context<Self>) -> Task<()> {
        self.focus_pane(pane, cx);
        if self.sync_waits_for().is_some() {
            return Task::ready(());
        }
        if let Some(items) = self.deep_sync_items(pane) {
            return Self::sync_into(items.to_vec(), cx);
        }
        let paths: Vec<PathBuf> = self
            .comparison_of(self.pane_tab_id(pane))
            .map(|c| c.sync_paths.clone())
            .unwrap_or_default();
        if paths.is_empty() {
            return Task::ready(());
        }
        // An archive would keep what is older there beside what is newer here, under a number.
        let other = self.other_pane_folder();
        if other.is_some_and(|(_, folder)| self.adds_to_archive(&folder)) {
            cx.emit(ExplorerEvent::Operation(OpNotice::OtherPane(OtherPane::ReadOnly)));
            return Task::ready(());
        }
        self.copy_to_other_pane(JobKind::Copy, Some(paths), cx)
    }

    /// Sync, deeper: each item copied into the folder it goes in through Windows' file engine, then both panes read
    /// again. Says "Copying N items..." while it runs, "Synced N items" with Undo when it's done, and "Couldn't copy N
    /// items" if it fails.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn sync_into(items: Vec<MoveItem>, cx: &mut Context<Self>) -> Task<()> {
        if items.is_empty() {
            return Task::ready(());
        }
        let count = items.len();
        cx.spawn(async move |this, cx| {
            let by = CopyingInto::Sync;
            if let Err(error) = run_op_busy(&this, cx, FileOp::CopyInto { items, by }, Working::Copying(count)).await {
                let what = Failing::CopyOrMove {
                    kind: JobKind::Copy,
                    count,
                };
                notify_failed(&this, cx, what, error);
            }
            this.update(cx, |this, cx| {
                for id in this.visible_tabs() {
                    this.reload(Some(id), cx).detach();
                }
            })
            .ok();
        })
    }

    /// What the left pane asks of core, when it asks: the panes are compared (the caller checks that), one of
    /// Subfolders and Contents is on, the left pane shows a folder on disk and the right one a folder it can copy
    /// into, and they aren't the same folder.
    fn deep_request(sides: &[Side], prefs: &Prefs) -> Option<DeepRequest> {
        if !(prefs.compare.subfolders || prefs.compare.contents) {
            return None;
        }
        let (own, other) = (sides.first()?, sides.get(1)?);
        let other_ready = other.ready && other.location.is_folder_path() && !other.searching;
        let own_ok = !own.searching && own.location.is_folder_path() && own.listed.is_some() && !own.barred.off_disk;
        (other_ready && !other.barred.off_disk && !other.barred.closed && own_ok && !own.location.same(&other.location))
            .then(|| DeepRequest {
                left: own.location.text().into_owned(),
                right: other.location.text().into_owned(),
                subfolders: prefs.compare.subfolders,
                contents: prefs.compare.contents,
                hidden: prefs.list.show_hidden,
                exclude: prefs.find.exclusions.clone(),
            })
    }

    /// The key of the folders pane `i` would read a deeper answer for: the left pane's folder and the right pane's,
    /// with today's options; none while the other pane isn't a folder it can compare with.
    fn pair_key(sides: &[Side], i: usize, prefs: &Prefs) -> Option<String> {
        let other = sides.get(1usize.saturating_sub(i))?;
        if !(other.ready && other.location.is_folder_path() && !other.searching) {
            return None;
        }
        Some(
            DeepRequest {
                left: sides.first()?.location.text().into_owned(),
                right: sides.get(1)?.location.text().into_owned(),
                subfolders: prefs.compare.subfolders,
                contents: prefs.compare.contents,
                hidden: prefs.list.show_hidden,
                exclude: prefs.find.exclusions.clone(),
            }
            .key(),
        )
    }

    /// The deeper statuses pane `i` reads: the answer's, while it is for the folders and options the panes are in.
    fn deep_statuses(&self, sides: &[Side], i: usize, prefs: &Prefs) -> Option<Arc<HashMap<String, DiffStatus>>> {
        let result = self.compare.deep.result.as_ref()?;
        let key = Self::pair_key(sides, i, prefs)?;
        (key == self.compare.deep.key).then(|| {
            if i == 0 {
                result.left.clone()
            } else {
                result.right.clone()
            }
        })
    }

    /// Asks core again if what the ask is made of changed, or stops what runs when it is no longer asked.
    fn refresh_deep(&mut self, sides: &[Side], prefs: &Prefs, cx: &mut Context<Self>) {
        match Self::deep_request(sides, prefs) {
            Some(request) => {
                let ptr = |side: &Side| {
                    side.listed
                        .as_ref()
                        .map_or((0, 0), |entries| (entries.as_ptr() as usize, entries.len()))
                };
                let asked = Asked {
                    key: request.key(),
                    left: sides.first().map_or((0, 0), ptr),
                    right: sides.get(1).map_or((0, 0), ptr),
                };
                if self.compare.deep.asked.as_ref() != Some(&asked) {
                    self.start_deep(request, asked, cx);
                }
            }
            None => {
                if !self.compare.deep.key.is_empty() || self.compare.deep.asked.is_some() {
                    self.stop_deep();
                }
            }
        }
    }

    /// Compares the folders as the bar says; a newer ask stops this one. The last answer stays while it is worked out
    /// again for the same folders and options.
    fn start_deep(&mut self, request: DeepRequest, asked: Asked, cx: &mut Context<Self>) {
        let key = request.key();
        if self.compare.deep.running {
            (self.compare.core.cancel)();
        }
        let deep = &mut self.compare.deep;
        deep.seq += 1;
        let id = deep.seq;
        if deep.key != key && deep.result.take().is_some() {
            deep.version += 1;
        }
        deep.key = key;
        deep.running = true;
        deep.error.clear();
        deep.asked = Some(asked);
        let running = (self.compare.core.compare)(request);
        self.compare.deep.task = Some(cx.spawn(async move |this, cx| {
            let answer = running.await;
            this.update(cx, |this, cx| this.deep_arrived(id, answer, cx)).ok();
        }));
    }

    /// The answer came. One to an older ask is dropped; an error is kept to be said, unless it is a cancel.
    fn deep_arrived(&mut self, id: u64, answer: Result<DeepAnswer, CallError>, cx: &mut Context<Self>) {
        let deep = &mut self.compare.deep;
        if deep.seq != id {
            return;
        }
        deep.running = false;
        match answer {
            Ok(answer) => deep.result = Some(Arc::new(answer)),
            Err(error) => {
                deep.result = None;
                deep.error = match error {
                    CallError::Cancelled => String::new(),
                    CallError::Failed(message) => message,
                };
            }
        }
        deep.version += 1;
        // The comparisons are made again from the new answer, and the bars show it.
        self.refresh_comparison(cx);
        cx.notify();
    }

    /// Stops asking, and stops what core is working on: the answer, the error and the key go.
    fn stop_deep(&mut self) {
        let was_running = self.compare.deep.running;
        let deep = &mut self.compare.deep;
        deep.seq += 1;
        let had_answer = deep.result.is_some();
        deep.task = None;
        deep.asked = None;
        deep.running = false;
        deep.key.clear();
        deep.result = None;
        deep.error.clear();
        deep.valid = [false, false];
        if had_answer {
            deep.version += 1;
        }
        if was_running {
            (self.compare.core.cancel)();
        }
    }
}
