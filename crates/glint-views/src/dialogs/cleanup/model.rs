//! The model entity that scans, keeps the answers and recycles, with its events.

use super::rules::{Helper, Kind, Line, Options, Ready, Scan, Source, request_for};
use super::{Item, LANE};
use crate::core_bridge::{self, CallError};
use crate::explorer::{self, Confirmation, Deleting, Explorer, FileOp};
use crate::kit::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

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
    /// `Couldn't recycle the files` (or folders), with the reason.
    RecycleFailed { folders: bool, reason: SharedString },
    /// Couldn't check which recycled items are gone, with the reason: the list may still show them.
    MissingFailed { reason: SharedString },
}

/// The kind last picked, while the app runs.
#[derive(Clone, Copy)]
pub(super) struct LastKind(pub Kind);

impl Global for LastKind {}

/// Clean up's state: the folder, the kind shown, what each kind found and what is chosen of it.
pub struct Cleanup {
    root: String,
    kind: Kind,
    options: Options,
    outcomes: HashMap<Kind, Outcome>,
    chosen: HashMap<Kind, Rc<HashSet<String>>>,
    /// Recycling is under way.
    busy: bool,
    /// The number of the scan asked for last: one stopped for it (another kind, Refresh) mustn't say it stopped.
    run: u64,
    source: Source,
    _release: Subscription,
}

impl EventEmitter<CleanupEvent> for Cleanup {}

impl Cleanup {
    /// Cleaning up `root`, starting on `kind`: it looks right away if it can.
    pub fn new(root: String, kind: Kind, source: Source, cx: &mut Context<Self>) -> Self {
        let cancel = source.cancel.clone();
        let release = cx.on_release(move |_, _| cancel(LANE.to_string()));
        let mut this = Cleanup {
            root,
            kind,
            options: Options::default(),
            outcomes: HashMap::new(),
            chosen: HashMap::new(),
            busy: false,
            run: 0,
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
        self.busy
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

    /// Looks for `kind` (`scan`). One still looking is stopped by this one: it looks again when it is picked
    /// again. Nothing is chosen until it's looked at. While a recycle runs nothing looks again.
    pub fn scan(&mut self, kind: Kind, options: Options, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.run += 1;
        let run = self.run;
        self.outcomes.retain(|_, outcome| !matches!(outcome, Outcome::Loading));
        self.outcomes.insert(kind, Outcome::Loading);
        self.chosen.insert(kind, Rc::default());
        cx.notify();
        let asked = (self.source.scan)(self.root.clone(), request_for(kind, options), LANE.to_string());
        cx.spawn(async move |this, cx| {
            let answer = core_bridge::call(asked).await;
            this.update(cx, |this, cx| {
                if run != this.run {
                    return;
                }
                let outcome = match answer {
                    Ok(scan) => Outcome::Ready(Rc::new(Ready::new(kind, scan))),
                    Err(CallError::Cancelled) => Outcome::Stopped,
                    Err(CallError::Failed(reason)) => Outcome::Failed(reason.into()),
                };
                this.outcomes.insert(kind, outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Looks again at the current kind (Refresh, Look again).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (kind, options) = (self.kind, self.options);
        self.scan(kind, options, cx);
    }

    /// Stops the scan that is running.
    pub fn stop(&self) {
        (self.source.cancel)(LANE.to_string());
    }

    /// Shows another kind, looking for it the first time. Not while a recycle runs.
    pub fn select_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if kind == self.kind || self.busy {
            return;
        }
        self.kind = kind;
        cx.set_global(LastKind(kind));
        cx.notify();
        self.ensure_scan(cx);
    }

    /// Changes the options and looks again at the current kind. Not while a recycle runs.
    pub fn change_options(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mut next = self.options;
        change(&mut next);
        self.options = next;
        cx.notify();
        let kind = self.kind;
        self.scan(kind, next, cx);
    }

    /// Chooses or unchooses these paths of the current kind (`toggle`). Not while a recycle runs.
    pub fn toggle(&mut self, paths: &[String], on: bool, cx: &mut Context<Self>) {
        if self.busy {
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

    /// What clicking line `ix` does: a row toggles, a heading chooses all of its group or none if all are.
    pub fn toggle_line(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(Outcome::Ready(ready)) = self.outcomes.get(&self.kind).cloned() else {
            return;
        };
        let chosen = self.chosen();
        match ready.lines.get(ix).copied() {
            Some(Line::Row { item, .. }) => {
                if let Some(found) = ready.scan.items.get(item) {
                    let on = !chosen.contains(&found.path);
                    self.toggle(std::slice::from_ref(&found.path), on, cx);
                }
            }
            Some(Line::Group(g)) => {
                let paths: Vec<String> = ready
                    .groups
                    .get(g)
                    .map(|group| {
                        group
                            .items
                            .iter()
                            .filter_map(|&item| ready.scan.items.get(item))
                            .map(|item| item.path.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                let all = !paths.is_empty() && paths.iter().all(|path| chosen.contains(path));
                self.toggle(&paths, !all, cx);
            }
            None => {}
        }
    }

    /// Chooses what a helper picks, instead of what was chosen (`helper.pick`). Not while a recycle runs.
    pub fn apply_helper(&mut self, helper: Helper, now: i64, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(Outcome::Ready(ready)) = self.outcomes.get(&self.kind) else {
            return;
        };
        let picked: HashSet<String> = helper
            .pick(&ready.scan.items, now)
            .into_iter()
            .filter_map(|ix| ready.scan.items.get(ix))
            .map(|item| item.path.clone())
            .collect();
        self.chosen.insert(self.kind, Rc::new(picked));
        cx.notify();
    }

    /// Chooses nothing (`None`). Not while a recycle runs.
    pub fn choose_none(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.chosen.insert(self.kind, Rc::default());
        cx.notify();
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
                ..was.scan.clone()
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
    /// folders, `more`, the totals) replaces the old answer when it comes, and a failure keeps it.
    fn rescan_quietly(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let options = self.options;
        self.run += 1;
        let run = self.run;
        let asked = (self.source.scan)(self.root.clone(), request_for(kind, options), LANE.to_string());
        cx.spawn(async move |this, cx| {
            let answer = core_bridge::call(asked).await;
            this.update(cx, |this, cx| {
                if run != this.run {
                    return;
                }
                let Ok(scan) = answer else {
                    return;
                };
                let ready = Rc::new(Ready::new(kind, scan));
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

    /// Moves what is chosen to the Recycle Bin, Windows asking first where it does (`recycle`). The explorer
    /// runs the operation, so Undo and the notice are its own. What went leaves the list; what a cancelled
    /// dialog left stays, and the kind is looked at again quietly so what was below a removed folder goes too.
    pub fn recycle(&mut self, cx: &mut Context<Self>) {
        let going: Vec<String> = self.chosen_items().into_iter().map(|item| item.path).collect();
        let at = self.kind;
        if going.is_empty() || self.busy {
            return;
        }
        let Some(explorer) = explorer::try_explorer(cx) else {
            return;
        };
        self.busy = true;
        cx.notify();
        // The scan names its items as text.
        let op = FileOp::Delete {
            paths: going.iter().map(PathBuf::from).collect(),
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Ask,
        };
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op, cx));
        let missing = self.source.missing.clone();
        cx.spawn(async move |this, cx| {
            let done = task.await;
            if let Err(error) = done {
                this.update(cx, |_, cx| {
                    cx.emit(CleanupEvent::RecycleFailed {
                        folders: at.folders(),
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
                            reason: error.to_string().into(),
                        });
                        this.busy = false;
                        cx.notify();
                    })
                    .ok();
                    return;
                }
            };
            this.update(cx, |this, cx| {
                this.drop_items(at, &gone, cx);
                this.busy = false;
                if !gone.is_empty() {
                    this.rescan_quietly(at, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
