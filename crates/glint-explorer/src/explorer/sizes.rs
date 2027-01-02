//! Folder sizes: how big each subfolder of the open folder is.
//!
//! - "Folder sizes" (menu, command bar) measures the open folder's subfolders: from the instant search index
//!   when it has the folder (a millisecond or two), else with pdu's engine in a worker copy of Glint (glint-core's
//!   sizes.rs). The run shows as running (the
//!   command bar says Stop, folders have "…") until it ends; Stop ends it with nothing said.
//! - With the index ready for a folder's drive, every folder shows its subfolders' sizes as it opens and after
//!   each refresh, quietly: from the index alone, and nothing happens when it can't answer.
//! - No index has the folders of another computer. While Settings wants that, such a folder is measured as the person opens
//!   it and with F5, not with each change in it, and so it is once nothing is known of it. It shows as running, Stop ends
//!   it until the folder is opened again, and nothing is said where it fails.
//! - A folder in an archive has every size in its listing, so its run is made from the listing itself.
//! - A closed tab stops what it was measuring, and a folder is measured only as long as a tab shows it.
//! - While Settings wants to know what is taken up on the disk, every answer says that too ([`TakenUp`]). The index has to
//!   read it first, which takes a while on a big drive: it is asked again until it knows.
//!
//! [`Explorer::size_run`] (by the folder's path) gives the [`SizeRun`]; the file list's Size
//! column and the grid's tiles ask [`Explorer::folder_size`] for a folder's size (and show "…" while the run is
//! `running` and the folder has none), the status bar reads [`SizeRun::sized`], and the rows are sorted and
//! grouped by it when the sort or the grouping is by size (rows are rebuilt when a run ends). Anyone who shows
//! sizes redraws on [`ExplorerEvent::SizesChanged`] (or on any change of the explorer).

use super::actions_types::{ActionFailure, ActionNotice, Measured, SizeRun, TakenUp};
use super::errors::SizesError;
use super::model::{Explorer, Prefs};
use super::rows::RowSizes;
use super::tab::Tab;
use super::types::{DriveKind, ExplorerEvent, TabId};
use glint_core::sizes::SizesOnDisk;
use glint_model::entries::SortKey;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use glint_model::paths::is_network_path;
use gpui_kit::Context;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// How many folders' sizes are kept.
const KEPT_MOST: usize = 256;
/// How long after the index said that it still reads what is taken up on the disk it is asked again.
const ASKED_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// What a run began with, for its end.
struct Began {
    tab: TabId,
    location: Location,
    /// What the folder had before a manual run replaced it with "running", to put back if the run fails.
    previous: Option<SizeRun>,
    run: u64,
    asks: Asks,
}

/// Why a folder is measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asks {
    /// The person wants its sizes.
    Person,
    /// It is on another computer, and Settings want those measured.
    Network,
    /// It was listed, and the index has its drive.
    Listing,
    /// The index still read what is taken up on the disk when it was asked last.
    Again,
}

impl Asks {
    /// Whether the index alone is asked: nothing is measured, and nothing shows until it has answered.
    const fn is_quick(self) -> bool {
        matches!(self, Self::Listing | Self::Again)
    }
}

impl Explorer {
    /// The sizes measured for `folder`, being measured or done (`sizes[path]`).
    #[must_use]
    pub fn size_run(&self, folder: &Location) -> Option<&SizeRun> {
        self.actions.sizes.get(&folder.fold_key())
    }

    /// One subfolder's size, if it has been measured: `folder` is the folder shown and `name` the subfolder's name
    /// in its listing (`sizes?.sizes.get(entry.name)`).
    #[must_use]
    pub fn folder_size(&self, folder: &Location, name: &str) -> Option<u64> {
        self.size_run(folder)?.size_of(name)
    }

    /// What one subfolder takes up on the disk, if that is known, as [`Explorer::folder_size`] says its size.
    #[must_use]
    pub fn folder_on_disk(&self, folder: &Location, name: &str) -> Option<u64> {
        self.size_run(folder)?.on_disk_of(name)
    }

    /// The open folder is being measured now: the command bar says "Stop calculating folder sizes" and shows a
    /// spinner (`!!s.sizes[path]?.running`).
    #[must_use]
    pub fn is_sizing(&self) -> bool {
        self.size_run(self.current_location()).is_some_and(|run| run.running)
    }

    /// "Folder sizes": measures the open folder's subfolders. Nothing for This PC, the Recycle Bin, Recent, the Gallery
    /// or a server's list of shares. A failure says `Couldn't calculate folder sizes`.
    pub fn calc_sizes(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab_id();
        let key = self.current_location().fold_key();
        self.actions.left_unmeasured.remove(&key);
        self.size_folder(tab, Asks::Person, cx);
    }

    /// Stops measuring the open folder, whichever tab started it.
    pub fn stop_sizes(&mut self) {
        let lane = self
            .size_run(self.current_location())
            .filter(|run| run.running)
            .map(|run| run.lane);
        if let Some(lane) = lane {
            self.leave_unmeasured(self.current_location().fold_key());
            self.source.cancel_folder_sizes(&lane.to_string());
        }
    }

    /// Has the folder `key` measured only when somebody asks for that or opens it again.
    fn leave_unmeasured(&mut self, key: String) {
        let shown: HashSet<String> = self.tabs.values().map(|tab| tab.location.fold_key()).collect();
        let left = &mut self.actions.left_unmeasured;
        left.retain(|key| shown.contains(key));
        left.insert(key);
    }

    /// Stops measuring for nobody: folders that no tab shows any more, and what the tab `closed` was measuring.
    pub(super) fn stop_unwanted_sizes(&self, closed: Option<TabId>) {
        let running = || self.actions.sizes.iter().filter(|(_, run)| run.running);
        for (folder, run) in running() {
            let shown = || self.tabs.values().any(|tab| tab.location.fold_key() == *folder);
            // A newer run in the lane has ended this one already, and must not be stopped in its place.
            let replaced = || running().any(|(_, other)| other.lane == run.lane && other.run > run.run);
            if (closed == Some(run.lane) || !shown()) && !replaced() {
                self.source.cancel_folder_sizes(&run.lane.to_string());
            }
        }
    }

    /// Stops all measuring: the window is put away, where nobody sees the sizes.
    pub fn stop_all_sizes(&self) {
        for run in self.actions.sizes.values().filter(|run| run.running) {
            self.source.cancel_folder_sizes(&run.lane.to_string());
        }
    }

    /// The sizes the rows of `tab` are ordered or grouped by: only while the sort or the grouping is by size,
    /// and not for search results.
    pub(super) fn row_sizes(&self, tab: &Tab) -> Option<RowSizes> {
        let by_size = matches!(tab.sort.key, SortKey::Size | SortKey::OnDisk) || tab.group == GroupBy::Size;
        if tab.find.is_some() || !by_size {
            return None;
        }
        let run = self.size_run(&tab.location)?;
        Some(RowSizes {
            version: run.version,
            sizes: run.sizes.clone(),
            on_disk: match &run.on_disk {
                TakenUp::Known { sizes, .. } => Some(sizes.clone()),
                TakenUp::Unknown | TakenUp::Reading => None,
            },
        })
    }

    /// The listing of `tab` was just shown, of the `same` folder as before or of another: in an archive its sizes come with
    /// it, and where the index has the folder's drive they are read quietly from the index.
    pub(super) fn sizes_for_listing(&mut self, tab: TabId, same: bool, cx: &mut Context<Self>) {
        let _span = crate::perf::span("sizes for listing");
        let Some(shown) = self.tabs.get(&tab) else {
            return;
        };
        let Some(listing) = &shown.listing else {
            return;
        };
        if let Some(archive) = &listing.archive {
            let mut sizes = HashMap::new();
            let mut total = 0u64;
            for entry in listing.entries.iter() {
                if entry.dir {
                    sizes.insert(entry.name.clone(), entry.size);
                }
                total = total.saturating_add(entry.size);
            }
            let (location, format) = (shown.location.clone(), archive.format.to_string());
            self.actions.run_seq += 1;
            let run = self.actions.run_seq;
            self.save_sizes(
                &location,
                Some(SizeRun {
                    sizes: Arc::new(sizes),
                    total,
                    on_disk: TakenUp::Unknown,
                    elapsed: 0.0,
                    running: false,
                    engine: format,
                    lane: tab,
                    version: run,
                    run,
                }),
                cx,
            );
        } else {
            if self.sized_at_once(&shown.location) {
                self.size_folder(tab, Asks::Listing, cx);
            } else {
                self.size_network_folder(tab, !same, cx);
            }
            self.look_at_everything_again(cx);
        }
    }

    /// Whether the sizes of the folders in `location` are there without measuring: the index has its drive, or Everything
    /// knows them.
    fn sized_at_once(&self, location: &Location) -> bool {
        self.indexed_location(location) || self.everything_sizes(&location.text())
    }

    /// Whether `location` is on another computer: in one of its shares, or on a drive that stands for one.
    fn is_on_network(&self, location: &Location) -> bool {
        // The drives are told by their letters, which the text keeps.
        let text = location.text();
        let letter = text.get(..2);
        let is_its_drive = |path: &str| {
            path.get(..2)
                .zip(letter)
                .is_some_and(|(of, at)| of.eq_ignore_ascii_case(at))
        };
        is_network_path(&text)
            || self
                .drives
                .iter()
                .any(|drive| drive.kind == DriveKind::Network && is_its_drive(&drive.path))
    }

    /// Measures what `tab` shows where that is on another computer and Settings want those measured by themselves. `anew`:
    /// somebody opened it or asked for it again. Else only while nothing is known of it, and never again once it was
    /// stopped or failed: a folder in which something changes all the time would be read all the time. One with files alone
    /// has nothing to measure.
    pub(super) fn size_network_folder(&mut self, tab: TabId, anew: bool, cx: &mut Context<Self>) {
        let has_folders = |tab: &&Tab| tab.find.is_none() && tab.entries().iter().any(|entry| entry.dir);
        let shown = self.tabs.get(&tab).filter(has_folders);
        let Some(location) = shown.map(|tab| tab.location.clone()) else {
            return;
        };
        if !self.network_sizes || !self.is_on_network(&location) || self.sized_at_once(&location) {
            return;
        }
        let key = location.fold_key();
        if anew {
            self.actions.left_unmeasured.remove(&key);
        }
        let is_due = match self.size_run(&location) {
            Some(run) => anew && !run.running,
            None => !self.actions.left_unmeasured.contains(&key),
        };
        if is_due {
            self.size_folder(tab, Asks::Network, cx);
        }
    }

    /// [`Explorer::size_network_folder`] for all that is on screen and of which nothing is known.
    pub(super) fn size_network_folders(&mut self, cx: &mut Context<Self>) {
        if self.network_sizes {
            for tab in self.visible_tabs() {
                self.size_network_folder(tab, false, cx);
            }
        }
    }

    /// Settings may want the folders on other computers measured, or no longer: what is measured of them stops then.
    pub(super) fn follow_network_setting(&mut self, cx: &mut Context<Self>) {
        let wanted = Prefs::one(cx, |settings| settings.list.network_sizes);
        if std::mem::replace(&mut self.network_sizes, wanted) == wanted {
            return;
        }
        if wanted {
            self.size_network_folders(cx);
            return;
        }
        let on_network = self.tabs.values().filter(|tab| self.is_on_network(&tab.location));
        let runs = on_network.filter_map(|tab| self.size_run(&tab.location));
        for run in runs.filter(|run| run.running) {
            self.source.cancel_folder_sizes(&run.lane.to_string());
        }
    }

    /// The folders on screen and whether each one's sizes are there without measuring: taken before that changes, to tell
    /// a folder whose drive just became ready.
    pub(super) fn sized_on_screen(&self) -> Vec<(TabId, Location, bool)> {
        self.visible_tabs()
            .into_iter()
            .filter_map(|id| self.tabs.get(&id))
            .map(|tab| (tab.id, tab.location.clone(), self.sized_at_once(&tab.location)))
            .collect()
    }

    /// Instant search's state changed: a folder on screen whose drive just became ready shows its sizes without
    /// waiting for a navigation. So does one that got none as it opened, though its drive was ready before: the service
    /// is replaced a few seconds after the start of an updated Glint.
    pub(super) fn sizes_after_index(&mut self, before: Vec<(TabId, Location, bool)>, cx: &mut Context<Self>) {
        for (tab, location, was) in before {
            let still_there = self.tabs.get(&tab).is_some_and(|t| t.location.same(&location));
            let is_due = !was || self.size_run(&location).is_none();
            if is_due && still_there && self.sized_at_once(&location) {
                self.size_folder(tab, Asks::Listing, cx);
            }
        }
    }

    /// Measures `tab`'s folder, which shows as running meanwhile, or asks the index alone for its sizes, which doesn't. Only a
    /// person who asked for it is told why it failed.
    fn size_folder(&mut self, tab: TabId, asks: Asks, cx: &mut Context<Self>) {
        let Some(location) = self
            .tabs
            .get(&tab)
            .filter(|t| t.location.is_folder_path() && t.keeper().is_none() && !t.location.is_on_device())
            .map(|t| t.location.clone())
        else {
            return;
        };
        let previous = self.size_run(&location).cloned();
        self.actions.run_seq += 1;
        let run = self.actions.run_seq;
        let index_only = asks.is_quick();
        if !index_only {
            // The index answers in a millisecond or two: no "calculating…" flash for it.
            let started = match &previous {
                Some(before) => SizeRun {
                    running: true,
                    lane: tab,
                    run,
                    ..before.clone()
                },
                None => SizeRun {
                    sizes: Arc::new(HashMap::new()),
                    total: 0,
                    on_disk: TakenUp::Unknown,
                    elapsed: 0.0,
                    running: true,
                    engine: "pdu".to_string(),
                    lane: tab,
                    version: run,
                    run,
                },
            };
            self.save_sizes(&location, Some(started), cx);
        }
        // glint-core measures a folder given as text.
        let asking = self.source.folder_sizes(&location.text(), &tab.to_string(), index_only);
        let began = Began {
            tab,
            location,
            previous,
            run,
            asks,
        };
        cx.spawn(async move |this, cx| {
            let result = asking.await;
            this.update(cx, |this, cx| this.sizes_measured(began, result, cx)).ok();
        })
        .detach();
    }

    /// The answer came.
    fn sizes_measured(&mut self, began: Began, result: Result<Measured, SizesError>, cx: &mut Context<Self>) {
        let Began {
            tab,
            location,
            previous,
            run,
            asks,
        } = began;
        match result {
            Ok(measured) => {
                // Only the newest run's answer is shown: an older one must not put its engine or sizes over a
                // run started since (a manual run replaced by an archive's listing, say).
                let before = self.size_run(&location);
                if before.is_some_and(|current| current.run > run) {
                    return;
                }
                if measured.on_disk == Some(SizesOnDisk::Reading) {
                    Self::ask_again(tab, location.clone(), run, cx);
                    if asks == Asks::Again {
                        // There is nothing new to show.
                        return;
                    }
                }
                let on_disk = taken_up(&measured, before.map(|before| &before.on_disk));
                self.actions.run_seq += 1;
                let version = self.actions.run_seq;
                self.save_sizes(
                    &location,
                    Some(SizeRun {
                        sizes: Arc::new(measured.sizes.into_iter().collect()),
                        total: measured.total,
                        on_disk,
                        elapsed: measured.elapsed,
                        running: false,
                        engine: measured.engine,
                        lane: tab,
                        version,
                        run,
                    }),
                    cx,
                );
            }
            Err(_) if asks.is_quick() => {}
            Err(error) => {
                // Only the newest run puts back what was there before it (an older, stopped run must not undo a
                // newer one's "running").
                if self.size_run(&location).is_some_and(|current| current.run == run) {
                    let restored = previous.map(|before| SizeRun {
                        running: false,
                        ..before
                    });
                    self.save_sizes(&location, restored, cx);
                }
                match asks {
                    _ if matches!(error, SizesError::Cancelled) => {}
                    Asks::Person => cx.emit(ExplorerEvent::Action(ActionNotice::Failed {
                        what: ActionFailure::FolderSizes,
                        message: error.to_string(),
                    })),
                    _ => self.leave_unmeasured(location.fold_key()),
                }
            }
        }
    }

    /// Asks the index again in a moment what the folders in `location` take up on the disk, unless `tab` shows another
    /// folder then or this one was measured since `run`.
    fn ask_again(tab: TabId, location: Location, run: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ASKED_AGAIN_AFTER).await;
            this.update(cx, |this, cx| {
                let is_shown = this.tabs.get(&tab).is_some_and(|tab| tab.location.same(&location));
                let is_newer = this.size_run(&location).is_some_and(|current| current.run > run);
                if is_shown && !is_newer {
                    this.size_folder(tab, Asks::Again, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Files (or takes away) the folder's run, tells everyone, and orders the rows again where they depend on it.
    fn save_sizes(&mut self, location: &Location, run: Option<SizeRun>, cx: &mut Context<Self>) {
        let key = location.fold_key();
        match run {
            Some(run) => {
                self.actions.sizes.insert(key, run);
            }
            None => {
                self.actions.sizes.remove(&key);
            }
        }
        while self.actions.sizes.len() > KEPT_MOST {
            let oldest = self
                .actions
                .sizes
                .iter()
                .filter(|(_, run)| !run.running)
                .min_by_key(|(_, run)| run.run)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => self.actions.sizes.remove(&key),
                None => break,
            };
        }
        cx.emit(ExplorerEvent::SizesChanged {
            path: location.to_path_buf(),
        });
        let showing: Vec<TabId> = self
            .tabs
            .values()
            .filter(|t| t.find.is_none() && t.location.same(location))
            .map(|t| t.id)
            .collect();
        for id in showing {
            self.rebuild_rows(id, cx);
        }
        // Two folders of one name differ when their measured sizes do (compare panes).
        self.refresh_comparison(cx);
        cx.notify();
    }
}

/// What `measured` says of the disk, by the folders' names. Until the index has read it, and where it can't say it, what
/// was known `before` stays.
fn taken_up(measured: &Measured, before: Option<&TakenUp>) -> TakenUp {
    let known = before.filter(|before| matches!(before, TakenUp::Known { .. }));
    match &measured.on_disk {
        Some(SizesOnDisk::Known { total, sizes }) => {
            let names = measured.sizes.iter().map(|(name, _)| name.clone());
            TakenUp::Known {
                total: *total,
                sizes: Arc::new(names.zip(sizes.iter().copied()).collect()),
            }
        }
        Some(SizesOnDisk::Reading) => known.cloned().unwrap_or(TakenUp::Reading),
        None => known.cloned().unwrap_or_default(),
    }
}
