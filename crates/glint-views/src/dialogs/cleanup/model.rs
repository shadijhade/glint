//! The model entity that scans, keeps the answers and recycles, with its events.

use super::rules::{Ignored, Kind, Options, Ready, Request, Scan, Source};
use super::{Item, LANE};
use crate::core_bridge::{self, CallError};
use crate::explorer::{self, Confirmation, Deleting, Explorer, FileOp};
use crate::kit::prelude::*;
use crate::state;
use glint_core::cleanup::{Progress, ScanOptions};
use glint_core::recycle;
use glint_model::location::Location;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Instant;

/// Where one kind's look stands (`Outcome`).
#[derive(Clone, Debug)]
pub enum Outcome {
    /// Looking.
    Loading,
    /// Found (maybe nothing).
    Ready(Rc<Ready>),
    /// Couldn't look, with why.
    Failed(SharedString),
    /// Stopped before it finished.
    Stopped,
}

/// What the model tells the view to say.
#[derive(Clone, Debug)]
pub enum CleanupEvent {
    /// `Couldn't recycle the files` (or folders), or `Couldn't delete` them `for_good`, with the reason.
    RecycleFailed {
        folders: bool,
        for_good: bool,
        reason: SharedString,
    },
    /// Couldn't check which recycled or deleted items are gone, with the reason: the list may still show them.
    MissingFailed { for_good: bool, reason: SharedString },
    /// What went to the Recycle Bin, or `for_good` where there is none or as it was asked, for the notice:
    /// `kind.count(count)` and what it took up, and how many of what was asked stayed (Windows' own question cancelled
    /// partway: they are still listed and still chosen).
    Recycled {
        kind: Kind,
        count: usize,
        size: u64,
        stayed: usize,
        for_good: bool,
    },
}

/// Clean up's state: the folder, the kind shown, what each kind found and what is chosen of it.
pub struct Cleanup {
    root: String,
    kind: Kind,
    options: Options,
    outcomes: HashMap<Kind, Outcome>,
    chosen: HashMap<Kind, Rc<HashSet<String>>>,
    /// The kinds the person asked to see everything of: their looks list everything, and a look again too,
    /// while the dialog is open.
    wide: HashSet<Kind>,
    /// What is never looked for: the person's ignored paths, shared with the source's scans.
    ignored: Ignored,
    /// Whether the person wants what will be shown looked ahead (Settings): read, not used yet.
    prefetch: bool,
    /// How what was chosen goes, while it does.
    going: Option<Deleting>,
    /// The run the person asked to stop: while it is still the run shown, and looking, its notice says it is
    /// stopping.
    stopping: Option<u64>,
    /// A recycle's quiet rescan listed fewer items: the footer offers to look for folders that are now empty.
    empties_hint: bool,
    /// The number of the scan asked for last: one stopped for it (another kind, Refresh) mustn't say it stopped.
    run: u64,
    /// How far the scan under way has got, as it last said (the engine already limits itself to a few a
    /// second, so each message is shown).
    progress: Option<Progress>,
    /// When the scan under way started: for how long it has run.
    started: Option<Instant>,
    source: Source,
    _release: Subscription,
}

impl EventEmitter<CleanupEvent> for Cleanup {}

impl Cleanup {
    /// Cleaning up `root`, starting on `kind`: it looks right away if it can. What Settings keeps out of the looks is
    /// `ignored`, and its other Clean up settings shape the options.
    pub fn new(root: String, kind: Kind, source: Source, ignored: Ignored, cx: &mut Context<Self>) -> Self {
        let cleanup = state::try_settings(cx)
            .map(|settings| settings.cleanup.clone())
            .unwrap_or_default();
        let cancel = source.cancel.clone();
        let release = cx.on_release(move |_, _| cancel(LANE.to_string()));
        let mut this = Cleanup {
            root,
            kind,
            options: Options::with_big_at_least(cleanup.big_at_least),
            outcomes: HashMap::new(),
            chosen: HashMap::new(),
            wide: HashSet::new(),
            ignored,
            prefetch: cleanup.prefetch,
            going: None,
            stopping: None,
            empties_hint: false,
            run: 0,
            progress: None,
            started: None,
            source,
            _release: release,
        };
        this.ensure_scan(cx);
        this
    }

    /// The folder being cleaned.
    pub fn root(&self) -> &str {
        &self.root
    }

    /// The kind shown.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The options in force.
    pub fn options(&self) -> Options {
        self.options
    }

    /// Recycling is under way.
    pub fn busy(&self) -> bool {
        self.going.is_some()
    }

    /// How what was chosen goes, while it does.
    #[must_use]
    pub fn going(&self) -> Option<Deleting> {
        self.going
    }

    /// Whether the look shown was asked to stop and hasn't answered yet: its notice says it is stopping.
    pub fn stopping(&self) -> bool {
        self.stopping == Some(self.run) && matches!(self.outcomes.get(&self.kind), Some(Outcome::Loading))
    }

    /// Whether a recycle's quiet rescan listed fewer items: folders may be empty now, and the footer offers to
    /// check for them.
    pub fn empties_hint(&self) -> bool {
        self.empties_hint
    }

    /// How far the scan under way has got, as it last said (None before its first message).
    pub fn progress(&self) -> Option<Progress> {
        self.progress
    }

    /// How long the scan under way has run, in milliseconds (None when nothing runs).
    pub fn elapsed_ms(&self) -> Option<f64> {
        self.started.map(|started| started.elapsed().as_secs_f64() * 1000.0)
    }

    /// Whether the person asked for what will be shown to be looked ahead: read from Settings, not acted on yet.
    pub fn prefetch(&self) -> bool {
        self.prefetch
    }

    /// The paths kept out of the looks, in the order they were ignored.
    pub fn ignored_paths(&self) -> Vec<String> {
        self.ignored.paths()
    }

    /// Where `kind`'s look stands, once it was started.
    pub fn outcome(&self, kind: Kind) -> Option<&Outcome> {
        self.outcomes.get(&kind)
    }

    /// How many `kind` found, once it has (the count in the list).
    pub fn found_count(&self, kind: Kind) -> Option<usize> {
        match self.outcomes.get(&kind) {
            Some(Outcome::Ready(ready)) => Some(ready.scan.items.len()),
            _ => None,
        }
    }

    /// What is chosen of the current kind.
    pub fn chosen(&self) -> Rc<HashSet<String>> {
        self.chosen.get(&self.kind).cloned().unwrap_or_default()
    }

    /// The current kind's found items that are chosen, in the list's order.
    pub fn chosen_items(&self) -> Vec<Item> {
        let (Some(Outcome::Ready(ready)), Some(chosen)) = (self.outcomes.get(&self.kind), self.chosen.get(&self.kind))
        else {
            return Vec::new();
        };
        ready
            .scan
            .items
            .iter()
            .filter(|item| chosen.contains(&item.path))
            .cloned()
            .collect()
    }

    /// Looks for the current kind the first time it is shown.
    fn ensure_scan(&mut self, cx: &mut Context<Self>) {
        let kind = self.kind;
        if !self.outcomes.contains_key(&kind) {
            let options = self.options;
            self.scan(kind, options, cx);
        }
    }

    /// The most items a look of `kind` lists: everything once the person asked to see it all, else the cap.
    fn limit_for(&self, kind: Kind) -> usize {
        if self.wide.contains(&kind) {
            usize::MAX
        } else {
            ScanOptions::default().limit
        }
    }

    /// Looks for `kind` (`scan`). One still looking is stopped by this one: it looks again when it is picked
    /// again. Nothing is chosen until it's looked at. While a recycle runs nothing looks again.
    pub fn scan(&mut self, kind: Kind, options: Options, cx: &mut Context<Self>) {
        self.start_scan(kind, options, false, cx);
    }

    /// Lists everything the current kind found, past the cap: it looks again asking for everything and keeps what
    /// is chosen (of the paths that still exist), and the kind stays that way while the dialog is open. Not while
    /// a look or a recycle runs, and not once everything is listed.
    pub fn show_everything(&mut self, cx: &mut Context<Self>) {
        if self.busy() || matches!(self.outcomes.get(&self.kind), Some(Outcome::Loading)) {
            return;
        }
        let Some(Outcome::Ready(ready)) = self.outcomes.get(&self.kind) else {
            return;
        };
        if ready.scan.more == 0 {
            return;
        }
        self.wide.insert(self.kind);
        let (kind, options) = (self.kind, self.options);
        self.start_scan(kind, options, true, cx);
    }

    /// Looks for `kind`, keeping what is chosen when `keep_chosen` (the choice is cut to what the answer holds).
    fn start_scan(&mut self, kind: Kind, options: Options, keep_chosen: bool, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.run += 1;
        let run = self.run;
        self.progress = None;
        self.started = Some(Instant::now());
        self.outcomes.retain(|_, outcome| !matches!(outcome, Outcome::Loading));
        self.outcomes.insert(kind, Outcome::Loading);
        if !keep_chosen {
            self.chosen.insert(kind, Rc::default());
        }
        cx.notify();
        let limit = self.limit_for(kind);
        let (progress, updates) = async_channel::unbounded();
        let asked = (self.source.scan)(
            self.root.clone(),
            Request::of(kind, options, limit),
            LANE.to_string(),
            progress,
        );
        let answered = updates.clone();
        cx.spawn(async move |this, cx| {
            let answer = core_bridge::call(asked).await;
            // It has answered: what it said on the way is no longer wanted.
            answered.close();
            this.update(cx, |this, cx| {
                if run != this.run {
                    return;
                }
                this.progress = None;
                this.started = None;
                let outcome = match answer {
                    Ok(scan) => Outcome::Ready(Rc::new(Ready::new(kind, this.without_ignored(scan)))),
                    Err(CallError::Cancelled) => Outcome::Stopped,
                    Err(CallError::Failed(reason)) => Outcome::Failed(reason.into()),
                };
                // A look that kept the choice keeps it only where the answer still has the path (Windows paths are
                // without case).
                if keep_chosen && let Outcome::Ready(ready) = &outcome {
                    let existing: HashSet<String> =
                        ready.scan.items.iter().map(|item| item.path.to_lowercase()).collect();
                    if let Some(chosen) = this.chosen.get_mut(&kind) {
                        Rc::make_mut(chosen).retain(|path| existing.contains(&path.to_lowercase()));
                    }
                }
                this.outcomes.insert(kind, outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();
        // What it reports reaches the view as it comes, one message at a time: the engine sends a few
        // a second at most. A message of a run since replaced (another kind picked, Refresh) is dropped.
        cx.spawn(async move |this, cx| {
            while let Ok(update) = updates.recv().await {
                let more = this
                    .update(cx, |this, cx| {
                        if run != this.run || !matches!(this.outcomes.get(&kind), Some(Outcome::Loading)) {
                            return false;
                        }
                        this.progress = Some(update);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        })
        .detach();
    }

    /// Looks again at the current kind (Refresh, Look again).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let (kind, options) = (self.kind, self.options);
        self.scan(kind, options, cx);
    }

    /// Looks in `root` from now on: what was found and chosen is let go, and the current kind is looked for there.
    /// Only a folder on a disk is taken (not a place or an archive), and nothing changes while a recycle runs.
    /// Whether it changed.
    pub fn change_root(&mut self, root: String, cx: &mut Context<Self>) -> bool {
        if self.busy() || !matches!(Location::parse(&root), Location::Disk(_)) {
            return false;
        }
        self.root = root;
        self.outcomes.clear();
        self.chosen.clear();
        self.wide.clear();
        self.empties_hint = false;
        self.progress = None;
        self.started = None;
        self.ensure_scan(cx);
        cx.notify();
        true
    }

    /// Stops the scan that is running: its notice says it is stopping until its answer comes.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.stopping() {
            return;
        }
        self.stopping = Some(self.run);
        (self.source.cancel)(LANE.to_string());
        cx.notify();
    }

    /// Shows another kind, looking for it the first time, and remembers it in Settings. Not while a recycle runs.
    pub fn select_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if kind == self.kind || self.busy() {
            return;
        }
        self.kind = kind;
        self.empties_hint = false;
        remember_kind(kind, cx);
        cx.notify();
        self.ensure_scan(cx);
    }

    /// Shows Empty folders, looking for them again: a recycle may have left folders empty. It never recycles
    /// anything itself; what it finds is listed to choose from. Not while a recycle runs.
    pub fn check_empties(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.empties_hint = false;
        if self.kind != Kind::Empty {
            self.kind = Kind::Empty;
            remember_kind(Kind::Empty, cx);
        }
        cx.notify();
        let options = self.options;
        self.scan(Kind::Empty, options, cx);
    }

    /// Changes the options and looks again at the current kind, remembering the Big files size in Settings. Not
    /// while a recycle runs.
    pub fn change_options(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let before = self.options;
        let mut next = self.options;
        change(&mut next);
        self.options = next;
        if next.at_least != before.at_least {
            remember_big_at_least(next.at_least, cx);
        }
        cx.notify();
        let kind = self.kind;
        self.scan(kind, next, cx);
    }

    /// Keeps `path` (and what is below it) out of every look from now on, saves it, and looks again (`keep`).
    pub fn ignore(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.busy() || !self.ignored.add(path) {
            return;
        }
        self.save_ignored(cx);
        self.rescan_quietly(self.kind, None, cx);
        cx.notify();
    }

    /// Stops keeping `path` out, saves that, and looks again (`keep`).
    pub fn unignore(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.busy() || !self.ignored.remove(path) {
            return;
        }
        self.save_ignored(cx);
        self.rescan_quietly(self.kind, None, cx);
        cx.notify();
    }

    /// Writes the ignored paths to Settings, where there are settings (an isolated test may have none).
    fn save_ignored(&self, cx: &mut Context<Self>) {
        if cx.try_global::<state::UiState>().is_none() {
            return;
        }
        let paths = self.ignored.paths();
        state::update(cx, |settings| settings.cleanup.keep = paths);
    }

    /// The answer without what is ignored: the engine leaves it out too, but a source of a test may not, and a scan
    /// that began before an ignore was added may still carry it.
    fn without_ignored(&self, mut scan: Scan) -> Scan {
        if self.ignored.filter(&mut scan.items) {
            scan.total = scan.items.iter().map(|item| item.size).sum();
        }
        scan
    }

    /// Chooses or unchooses these paths of the current kind (`toggle`). Not while a recycle runs.
    pub fn toggle(&mut self, paths: &[String], on: bool, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let chosen = Rc::make_mut(self.chosen.entry(self.kind).or_default());
        for path in paths {
            if on {
                chosen.insert(path.clone());
            } else {
                chosen.remove(path);
            }
        }
        cx.notify();
    }

    /// Chooses exactly `paths` of the current kind, instead of what was chosen (a helper, Ctrl+A over what is
    /// listed). Not while a recycle runs.
    pub fn choose(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.chosen.insert(self.kind, Rc::new(paths.into_iter().collect()));
        cx.notify();
    }

    /// Keeps chosen only what is in `paths`: what a search hides is not chosen, so the big button never takes
    /// what isn't shown.
    pub fn retain_chosen(&mut self, paths: &HashSet<String>, cx: &mut Context<Self>) {
        let kind = self.kind;
        let Some(chosen) = self.chosen.get_mut(&kind) else {
            return;
        };
        if chosen.iter().all(|path| paths.contains(path)) {
            return;
        }
        Rc::make_mut(chosen).retain(|path| paths.contains(path));
        cx.notify();
    }

    /// Chooses nothing (`None`). Not while a recycle runs.
    pub fn choose_none(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        self.chosen.insert(self.kind, Rc::default());
        cx.notify();
    }

    /// How many of `kind`'s listed items are in `gone`, and what they took up.
    fn gone_count(&self, kind: Kind, gone: &HashSet<String>) -> (usize, u64) {
        let Some(Outcome::Ready(ready)) = self.outcomes.get(&kind) else {
            return (0, 0);
        };
        ready
            .scan
            .items
            .iter()
            .filter(|item| gone.contains(&item.path))
            .fold((0, 0), |(count, size), item| (count + 1, size + item.size))
    }

    /// What's gone leaves the list; the rest stays as it was found, and the folder on screen is read again
    /// (`drop`).
    fn drop_items(&mut self, at: Kind, gone: &HashSet<String>, cx: &mut Context<Self>) {
        if gone.is_empty() {
            return;
        }
        if let Some(Outcome::Ready(was)) = self.outcomes.get(&at) {
            let left: Vec<Item> = was
                .scan
                .items
                .iter()
                .filter(|item| !gone.contains(&item.path))
                .cloned()
                .collect();
            let scan = Scan {
                total: left.iter().map(|item| item.size).sum(),
                items: left,
                ..(*was.scan).clone()
            };
            self.outcomes.insert(at, Outcome::Ready(Rc::new(Ready::new(at, scan))));
        }
        if let Some(chosen) = self.chosen.get_mut(&at) {
            Rc::make_mut(chosen).retain(|path| !gone.contains(path));
        }
        if let Some(explorer) = explorer::try_explorer(cx) {
            explorer.update(cx, |explorer, cx| explorer.reload(None, cx).detach());
        }
        cx.notify();
    }

    /// Looks again at `kind` without blanking the list: what a recycle changed (the descendants of removed
    /// folders, `more`, the totals) replaces the old answer when it comes, and a failure keeps it. `listed_before`
    /// is what the kind listed before a recycle, when this is one's rescan: an answer listing fewer offers to look
    /// for folders that are now empty.
    fn rescan_quietly(&mut self, kind: Kind, listed_before: Option<usize>, cx: &mut Context<Self>) {
        let options = self.options;
        self.run += 1;
        let run = self.run;
        // Nothing shows this one's progress: the list stays as it is while it looks again.
        let (progress, updates) = async_channel::unbounded();
        drop(updates);
        let asked = (self.source.scan)(
            self.root.clone(),
            Request::of(kind, options, self.limit_for(kind)),
            LANE.to_string(),
            progress,
        );
        cx.spawn(async move |this, cx| {
            let answer = core_bridge::call(asked).await;
            this.update(cx, |this, cx| {
                if run != this.run {
                    return;
                }
                let Ok(scan) = answer else {
                    return;
                };
                let ready = Rc::new(Ready::new(kind, this.without_ignored(scan)));
                if let Some(before) = listed_before
                    && kind != Kind::Empty
                    && ready.scan.items.len() < before
                {
                    this.empties_hint = true;
                }
                if let Some(chosen) = this.chosen.get_mut(&kind) {
                    let paths: HashSet<&str> = ready.scan.items.iter().map(|item| item.path.as_str()).collect();
                    Rc::make_mut(chosen).retain(|path| paths.contains(path.as_str()));
                }
                this.outcomes.insert(kind, Outcome::Ready(ready));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Moves what is chosen to the Recycle Bin, Windows asking first where it does, or deletes it for good, as `how`
    /// says; the view asks its own question first (`CleanupDialog::remove`), and always about the second.
    /// The explorer runs the operation, so Undo and its notice are the explorer's, and `Recycled` says what went for
    /// the dialog's notice. What went leaves the list; what a cancelled dialog left stays, and the kind is looked at
    /// again quietly so what was below a removed folder goes too.
    pub fn remove(&mut self, how: Deleting, cx: &mut Context<Self>) {
        let going: Vec<String> = self.chosen_items().into_iter().map(|item| item.path).collect();
        let at = self.kind;
        if going.is_empty() || self.busy() {
            return;
        }
        let Some(explorer) = explorer::try_explorer(cx) else {
            return;
        };
        // What the list had before this recycle: the quiet rescan after it listing fewer offers to look for what
        // is empty now.
        let listed_before = self.found_count(at);
        let asked = going.len();
        let for_good = how == Deleting::ForGood || recycle::has_no_bin(&self.root);
        self.empties_hint = false;
        self.going = Some(how);
        cx.notify();
        // The scan names its items as text.
        let op = FileOp::Delete {
            paths: going.iter().map(PathBuf::from).collect(),
            how,
            // Windows' question would be the second one, about the same.
            confirm: match how {
                Deleting::ForGood => Confirmation::Skip,
                Deleting::ToRecycleBin | Deleting::ToRecycleBinAlone => Confirmation::Ask,
            },
        };
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op, cx));
        let missing = self.source.missing.clone();
        cx.spawn(async move |this, cx| {
            let done = task.await;
            if let Err(error) = done {
                this.update(cx, |_, cx| {
                    cx.emit(CleanupEvent::RecycleFailed {
                        folders: at.folders(),
                        for_good,
                        reason: error.to_string().into(),
                    });
                })
                .ok();
            }
            // Cancelled in Windows' dialog partway, some went and some didn't.
            let gone = match core_bridge::call(missing(going)).await {
                Ok(gone) => gone.into_iter().collect(),
                Err(error) => {
                    // The list may still show what is gone: say why it wasn't checked, and free the button.
                    this.update(cx, |this, cx| {
                        cx.emit(CleanupEvent::MissingFailed {
                            for_good,
                            reason: error.to_string().into(),
                        });
                        this.going = None;
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                let (count, size) = this.gone_count(at, &gone);
                // What was asked for and isn't gone is still there, and still chosen.
                let stayed = asked.saturating_sub(gone.len());
                this.drop_items(at, &gone, cx);
                this.going = None;
                if count > 0 {
                    cx.emit(CleanupEvent::Recycled {
                        kind: at,
                        count,
                        size,
                        stayed,
                        for_good,
                    });
                }
                if !gone.is_empty() {
                    this.rescan_quietly(at, listed_before, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// Saves the kind picked to Settings, where there are settings, so the dialog opens on it next time.
pub(super) fn remember_kind(kind: Kind, cx: &mut App) {
    if cx.try_global::<state::UiState>().is_none()
        || state::settings(cx).cleanup.last_kind.as_deref() == Some(kind.name())
    {
        return;
    }
    state::update(cx, |settings| {
        settings.cleanup.last_kind = Some(kind.name().to_string());
    });
}

/// Saves the Big files size picked to Settings, where there are settings.
pub(super) fn remember_big_at_least(size: u64, cx: &mut App) {
    if cx.try_global::<state::UiState>().is_none() || state::settings(cx).cleanup.big_at_least == Some(size) {
        return;
    }
    state::update(cx, |settings| settings.cleanup.big_at_least = Some(size));
}
