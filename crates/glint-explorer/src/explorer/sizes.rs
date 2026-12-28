//! Folder sizes: how big each subfolder of the open folder is.
//!
//! - "Folder sizes" (menu, command bar) measures the open folder's subfolders: from the instant search index
//!   when it has the folder (a millisecond or two), else with pdu's engine in a worker copy of Glint (glint-core's
//!   sizes.rs). The run shows as running (the
//!   command bar says Stop, folders have "…") until it ends; Stop ends it with nothing said.
//! - With the index ready for a folder's drive, every folder shows its subfolders' sizes as it opens and after
//!   each refresh, quietly: from the index alone, and nothing happens when it can't answer.
//! - A folder in an archive has every size in its listing, so its run is made from the listing itself.
//! - A closed tab stops what it was measuring, and a folder is measured only as long as a tab shows it.
//!
//! [`Explorer::size_run`] (by the folder's path) gives the [`SizeRun`]; the file list's Size
//! column and the grid's tiles ask [`Explorer::folder_size`] for a folder's size (and show "…" while the run is
//! `running` and the folder has none), the status bar reads [`SizeRun::sized`], and the rows are sorted and
//! grouped by it when the sort or the grouping is by size (rows are rebuilt when a run ends). Anyone who shows
//! sizes redraws on [`ExplorerEvent::SizesChanged`] (or on any change of the explorer).

use super::actions_types::{ActionFailure, ActionNotice, Measured, SizeRun};
use super::errors::SizesError;
use super::model::Explorer;
use super::rows::RowSizes;
use super::tab::Tab;
use super::types::{ExplorerEvent, TabId, ViewMode};
use glint_model::entries::SortKey;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use gpui_kit::Context;
use std::collections::HashMap;
use std::sync::Arc;

/// How many folders' sizes are kept.
const KEPT_MOST: usize = 256;

/// What a run began with, for its end.
struct Began {
    tab: TabId,
    location: Location,
    /// What the folder had before a manual run replaced it with "running", to put back if the run fails.
    previous: Option<SizeRun>,
    run: u64,
    auto: bool,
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
        self.size_folder(tab, false, cx);
    }

    /// Stops measuring the open folder, whichever tab started it.
    pub fn stop_sizes(&mut self) {
        let lane = self
            .size_run(self.current_location())
            .filter(|run| run.running)
            .map(|run| run.lane);
        if let Some(lane) = lane {
            self.source.cancel_folder_sizes(&lane.to_string());
        }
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
        let by_size = tab.sort.key == SortKey::Size || (tab.view == ViewMode::List && tab.group == GroupBy::Size);
        if tab.find.is_some() || !by_size {
            return None;
        }
        let run = self.size_run(&tab.location)?;
        Some(RowSizes {
            version: run.version,
            sizes: run.sizes.clone(),
        })
    }

    /// The listing of `tab` was just shown: in an archive its sizes come with it, and where the index has the
    /// folder's drive they are read quietly from the index.
    pub(super) fn sizes_for_listing(&mut self, tab: TabId, cx: &mut Context<Self>) {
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
                    elapsed: 0.0,
                    running: false,
                    engine: format,
                    lane: tab,
                    version: run,
                    run,
                }),
                cx,
            );
        } else if self.indexed_location(&shown.location) {
            self.size_folder(tab, true, cx);
        }
    }

    /// The folders on screen and whether the index has each one's drive: taken before instant search's state
    /// changes, to tell a folder whose drive just became ready.
    pub(super) fn indexed_on_screen(&self) -> Vec<(TabId, Location, bool)> {
        self.visible_tabs()
            .into_iter()
            .filter_map(|id| self.tabs.get(&id))
            .map(|tab| (tab.id, tab.location.clone(), self.indexed_location(&tab.location)))
            .collect()
    }

    /// Instant search's state changed: a folder on screen whose drive just became ready shows its sizes without
    /// waiting for a navigation.
    pub(super) fn sizes_after_index(&mut self, before: Vec<(TabId, Location, bool)>, cx: &mut Context<Self>) {
        for (tab, location, was) in before {
            let still_there = self.tabs.get(&tab).is_some_and(|t| t.location.same(&location));
            if !was && still_there && self.indexed_location(&location) {
                self.size_folder(tab, true, cx);
            }
        }
    }

    /// Measures `tab`'s folder. `auto` asks the index alone, shows nothing while it waits and says nothing if it can't
    /// answer; a manual run shows as running and says why it failed.
    fn size_folder(&mut self, tab: TabId, auto: bool, cx: &mut Context<Self>) {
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
        if !auto {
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
        let asking = self.source.folder_sizes(&location.text(), &tab.to_string(), auto);
        let began = Began {
            tab,
            location,
            previous,
            run,
            auto,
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
            auto,
        } = began;
        match result {
            Ok(measured) => {
                // Only the newest run's answer is shown: an older one must not put its engine or sizes over a
                // run started since (a manual run replaced by an archive's listing, say).
                if self.size_run(&location).is_some_and(|current| current.run > run) {
                    return;
                }
                self.actions.run_seq += 1;
                let version = self.actions.run_seq;
                self.save_sizes(
                    &location,
                    Some(SizeRun {
                        sizes: Arc::new(measured.sizes.into_iter().collect()),
                        total: measured.total,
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
            Err(_) if auto => {}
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
                if !matches!(error, SizesError::Cancelled) {
                    cx.emit(ExplorerEvent::Action(ActionNotice::Failed {
                        what: ActionFailure::FolderSizes,
                        message: error.to_string(),
                    }));
                }
            }
        }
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
