//! Reading a folder again, and the places that need watching.

use super::walk::{Walk, navigate_in};
use super::{Landed, REREAD_PAUSE_MAX, REREAD_SLOW, Refresh, failure_notice};
use crate::explorer::model::Explorer;
use crate::explorer::source::{DriveList, Fut};
use crate::explorer::tab::Rereading;
use crate::explorer::types::{Drive, DriveKind, ExplorerEvent, Late, ListKind, NavOptions, Notice, TabId};
use glint_model::location::{Location, Place};
use glint_model::paths::{into_text, same_path};
use gpui_kit::AppContext as _;
use gpui_kit::{Context, Task};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long after a phone showed nothing of what is on it that it is asked again.
const ASK_A_DEVICE_AGAIN: Duration = Duration::from_secs(3);

thread_local! {
    /// The tab and place that a server or a phone is watched for (Try again lands on the same page again: one watch is
    /// enough). Per thread because the explorer lives on the UI thread only, and `watch_server` is an associated function
    /// with no explorer to hold it.
    static WATCHED: std::cell::RefCell<HashSet<(TabId, String)>> = std::cell::RefCell::default();
}

/// How many watches run now, for a test that checks another place of a tab is watched too.
#[cfg(test)]
pub(super) fn watched() -> usize {
    WATCHED.with(|w| w.borrow().len())
}

/// A watch of a place that a tab shows, which ends as it is dropped.
struct Watch((TabId, String));

impl Watch {
    /// How long a place is watched before the tab is left as it is.
    const PATIENCE: Duration = Duration::from_mins(10);

    /// None when the place is watched for the tab already.
    fn begin(id: TabId, location: &Location) -> Option<Self> {
        let watched = (id, location.fold_key());
        let is_new = WATCHED.with(|w| w.borrow_mut().insert(watched.clone()));
        is_new.then(|| Self(watched))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        WATCHED.with(|w| w.borrow_mut().remove(&self.0));
    }
}

impl Explorer {
    /// Re-reads a tab's folder in place (`reload`); the tab is the active one's by default. A folder that is gone
    /// leaves the tab for the nearest folder above it, saying so; any other failure keeps the tab where it is and says
    /// what it calls for.
    #[must_use = "dropping the task cancels the reload; `.detach()` it to let it run"]
    pub fn reload(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) -> Task<()> {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(t) = self.tabs.get_mut(&id) else {
            return Task::ready(());
        };
        if t.location.is_this_pc() {
            return self.refresh_drives(cx);
        }
        // Nothing was read for a plugin's page. It keeps itself up to date, and begins anew when the person asks for that
        // ([`Explorer::refresh`]).
        if t.location.is_page() {
            return Task::ready(());
        }
        // The tab is on its way to a folder. Reading the one it is leaving again would be the newer navigation
        // of the two, and the folder asked for would never open: a change on disk in the moment after Enter
        // took the tab back. The read waits for the navigation instead: `finish_navigation` does it if the tab
        // still shows this folder then. It waits for the read after an operation too, which selects what that did:
        // the operation is a change on disk itself, often told of before the folder is read.
        if t.loading || t.nav.selecting {
            t.nav.reload_waiting = true;
            return Task::ready(());
        }
        let location = t.location.clone();
        // The re-read's own navigation number: a newer navigation that takes the tab over meanwhile wins.
        let seq = t.nav.seq + 1;
        let landing = self.navigate_landing(
            location.clone(),
            NavOptions {
                no_history: true,
                quiet: true,
                silent: true,
                tab: Some(id),
                ..Default::default()
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            let (kind, message) = match landing.await {
                Landed::Opened | Landed::Superseded => return,
                Landed::Failed(kind, message) => (kind, message),
            };
            let still_there = this
                .update(cx, |this, _| this.tabs.get(&id).is_some_and(|t| t.nav.seq == seq))
                .unwrap_or(false);
            if !still_there {
                return;
            }
            // Only a folder that isn't there leaves the tab. A read that was stopped, an archive that now wants its
            // password or 7-Zip, or a drive that doesn't answer keeps the tab here.
            if kind != ListKind::Gone {
                this.update(cx, |_, cx| {
                    if let Some(notice) = failure_notice(kind, &message, &location, id, None) {
                        cx.emit(ExplorerEvent::Notice(notice));
                    }
                })
                .ok();
                return;
            }
            this.update(cx, |this, cx| {
                if let Some(tab) = this.tabs.get_mut(&id) {
                    tab.nav.gone = true;
                }
                cx.emit(ExplorerEvent::Notice(Notice::NoLongerAvailable {
                    // The notice names the folder as text.
                    path: location.text().into_owned(),
                }));
                this.say_where_it_went(id, &location, cx);
            })
            .ok();
            // The folder above can be gone too: with the drive, or with the archive that both were in.
            let mut at = location.parent();
            while !at.is_this_pc() {
                let up = NavOptions {
                    no_history: true,
                    silent: true,
                    ..NavOptions::in_tab(id)
                };
                if navigate_in(&this, cx, at.clone(), up).await != Walk::Failed {
                    return;
                }
                if !this.update(cx, |this, _| this.tabs.contains_key(&id)).unwrap_or(false) {
                    return;
                }
                at = at.parent();
            }
            // Nothing of its drive is there: Back leads to it once that is plugged in again.
            navigate_in(&this, cx, Location::Place(Place::ThisPc), NavOptions::in_tab(id)).await;
        })
    }

    /// `folder` changed on disk: re-reads every tab on screen that shows it, or an archive in it.
    pub fn reload_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        let shown: Vec<TabId> = self
            .visible_tabs()
            .into_iter()
            .filter(|id| {
                self.tabs
                    .get(id)
                    .is_some_and(|t| t.find.is_none() && is_watched(folder, t.watched_folder()))
            })
            .collect();
        for id in shown {
            self.reread(id, folder, cx);
        }
    }

    /// One read at a time per tab, then one more for what changed meanwhile: a big folder that takes longer
    /// to read than changes take to come (a build, an unzip) isn't read several times over at once.
    fn reread(&mut self, id: TabId, folder: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if !matches!(tab.rereading, Rereading::Idle) {
            tab.rereading = Rereading::Changed(folder.to_string());
            return;
        }
        tab.rereading = Rereading::Reading;
        let reading = self.reload(Some(id), cx);
        let started = cx.background_executor().now();
        cx.spawn(async move |this, cx| {
            reading.await;
            // Changes came while it was read (a build, a download, an unzip): a folder that took a while to read waits
            // ten times as long before it's read again (at most 2 s), so a big one isn't read back to back for as long
            // as the changes go on. Changes meanwhile join the read that follows.
            let took = cx.background_executor().now().saturating_duration_since(started);
            let again = this
                .read_with(cx, |this, _| {
                    this.tabs
                        .get(&id)
                        .is_some_and(|t| matches!(t.rereading, Rereading::Changed(_)))
                })
                .unwrap_or(false);
            if again && took >= REREAD_SLOW {
                cx.background_executor().timer((took * 10).min(REREAD_PAUSE_MAX)).await;
            }
            this.update(cx, |this, cx| {
                let again = this
                    .tabs
                    .get_mut(&id)
                    .and_then(|t| match std::mem::take(&mut t.rereading) {
                        Rereading::Changed(folder) => Some(folder),
                        Rereading::Idle | Rereading::Reading => None,
                    });
                let wanted = again.filter(|again| {
                    this.tabs
                        .get(&id)
                        .is_some_and(|t| t.find.is_none() && is_watched(again, t.watched_folder()))
                });
                if let Some(again) = wanted {
                    this.reread(id, &again, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Sends the tabs showing `folder` or a folder in it to This PC: a Windows share's connection was removed.
    pub fn leave_place(&mut self, folder: &str, cx: &mut Context<Self>) {
        self.leave(folder, self.tabs.keys().copied().collect(), cx);
    }

    /// Sends those of `tabs` that show `folder` or a folder in it to This PC. No tab has a way back down to there.
    fn leave(&mut self, folder: &str, tabs: Vec<TabId>, cx: &mut Context<Self>) {
        for tab in self.tabs.values_mut() {
            tab.below.take_if(|below| below.is_in(folder));
        }
        cx.notify();
        for tab in tabs {
            let Some(inside) = self.tabs.get_mut(&tab).filter(|t| t.location.is_in(folder)) else {
                continue;
            };
            inside.nav.gone = true;
            if inside.loading {
                // On its way to another folder. Only if that doesn't open is this one read again.
                self.reload(Some(tab), cx).detach();
            } else {
                self.navigate(Location::Place(Place::ThisPc), NavOptions::in_tab(tab), cx);
            }
        }
    }

    /// A share whose server doesn't answer: knocked on every few seconds while the tab shows it so, and read again as
    /// soon as it answers (asleep, it may take a minute or two to wake). Gives up after ten minutes.
    pub fn watch_server(id: TabId, location: Location, cx: &mut Context<Self>) {
        let Some(watch) = Watch::begin(id, &location) else {
            return;
        };
        // glint-core finds a share's server in the share's path as text.
        let server = glint_core::remote::smb::server_of(&location.text()).to_string();
        cx.spawn(async move |this, cx| {
            let _watch = watch;
            let clock = cx.background_executor().clone();
            let started = clock.now();
            while clock.now().saturating_duration_since(started) < Watch::PATIENCE {
                clock.timer(Duration::from_secs(4)).await;
                let still = this
                    .update(cx, |e, _| {
                        e.tabs.get(&id).is_some_and(|t| {
                            t.location.same(&location)
                                && t.no_access().is_some_and(|n| {
                                    matches!(n.share, Some(glint_core::remote::smb::Trouble::Asleep { .. }))
                                })
                        })
                    })
                    .unwrap_or(false);
                if !still {
                    return;
                }
                let knocking = server.clone();
                let answered = cx
                    .background_spawn(async move { glint_core::remote::smb::answers(&knocking) })
                    .await;
                if answered {
                    // An explorer gone with its window has no tab to read again.
                    if let Ok(reading) = this.update(cx, |e, cx| e.reload(Some(id), cx)) {
                        reading.detach();
                    }
                    return;
                }
            }
        })
        .detach();
    }

    /// A phone that shows nothing of what is on it: it is locked, or only charges. It is asked again every few seconds
    /// while a tab on screen shows it, and read again when it has something, which it tells nobody. It may tell of its
    /// storages one after another, so it is asked until it says the same twice. Gives up after ten minutes.
    pub(super) fn watch_device(id: TabId, location: Location, cx: &mut Context<Self>) {
        let Some(watch) = Watch::begin(id, &location) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let _watch = watch;
            let clock = cx.background_executor().clone();
            let started = clock.now();
            while clock.now().saturating_duration_since(started) < Watch::PATIENCE {
                clock.timer(ASK_A_DEVICE_AGAIN).await;
                let asking = this.read_with(cx, |this, _| {
                    let tab = this.tabs.get(&id).filter(|tab| tab.location.same(&location))?;
                    let is_shown = this.visible_tabs().contains(&id);
                    Some(is_shown.then(|| (this.source.list(&location), tab.entries().len())))
                });
                let Ok(Some(asking)) = asking else {
                    return;
                };
                let Some((asking, shown)) = asking else {
                    continue;
                };
                // Unplugged, which sends the tab away.
                let Ok(listed) = asking.await else {
                    return;
                };
                let found = listed.entries.len();
                if found != shown {
                    // An explorer gone with its window has no tab to read again.
                    this.update(cx, |this, cx| {
                        this.reload(Some(id), cx).detach();
                        // How much space it has is told only now.
                        this.refresh_drives(cx).detach();
                    })
                    .ok();
                } else if found > 0 {
                    return;
                }
            }
        })
        .detach();
    }

    /// F5: runs the search again when one is shown, otherwise re-reads the folder, or begins a plugin's page anew.
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Refresh {
        let id = self.active_tab_id();
        if let Some(find) = self.tabs.get(&id).and_then(|t| t.find.as_ref()) {
            return Refresh::Search {
                query: find.query.clone(),
                scope: find.scope.clone(),
            };
        }
        if self.tabs.get(&id).is_some_and(|tab| tab.plugin_place().is_some()) {
            cx.emit(ExplorerEvent::PageRefreshed(id));
        }
        cx.emit(ExplorerEvent::ListAgain);
        if self.recycle_bin_of(Some(id)) {
            cx.emit(ExplorerEvent::BinChanged);
        }
        self.folder_icons.look_again();
        self.size_network_folder(id, true, cx);
        Refresh::Folder(self.reload(Some(id), cx))
    }

    /// Reads the drives again, and the phones that are plugged in. A failure keeps those already known. One that is slow
    /// to answer gets its name and size later.
    #[must_use = "dropping the task cancels the read; `.detach()` it to let it run"]
    pub fn refresh_drives(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let asked = Some(cx.background_executor().now());
        let reading = self.source.drives();
        cx.spawn(async move |this, cx| {
            if let Ok(DriveList { drives, late }) = reading.await {
                this.update(cx, |this, cx| {
                    // A drive that is slow to answer holds its list up, and a newer one can be here first.
                    if asked >= this.drives_asked {
                        this.drives_asked = asked;
                        this.show_drives(drives, cx);
                        this.late_drives = Some(cx.spawn(async move |this, cx| {
                            while let Ok(late) = late.recv().await {
                                this.update(cx, |this, cx| this.show_late(late, cx)).ok();
                            }
                        }));
                    }
                })
                .ok();
            }
        })
    }

    /// Shows what wasn't quick enough for the list of the drives.
    fn show_late(&mut self, late: Late, cx: &mut Context<Self>) {
        let mut drives = self.drives.to_vec();
        match late {
            Late::Drive(drive) => {
                if let Some(shown) = drives.iter_mut().find(|shown| shown.path == drive.path) {
                    *shown = drive;
                }
            }
            Late::Devices(devices) => {
                drives.retain(|drive| drive.kind != DriveKind::Device);
                // Where the list has them: after the letters.
                let after = drives.iter().position(|drive| drive.kind == DriveKind::Wsl);
                let at = after.unwrap_or(drives.len());
                drives.splice(at..at, devices);
            }
        }
        if drives[..] != self.drives[..] {
            self.show_drives(drives, cx);
        }
    }

    /// Shows the drives as Windows has them now. A tab on screen with a drive that went goes to This PC, where Back
    /// leads to it again once the drive is back. The other tabs find out when they are shown.
    fn show_drives(&mut self, drives: Vec<Drive>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.drives, drives.into());
        let drives = self.drives.clone();
        self.folder_icons.look_again();
        cx.emit(ExplorerEvent::DrivesChanged);
        // The drives name their tabs ("Local Disk (C:)").
        cx.notify();
        self.size_network_folders(cx);
        // Without a drive that has a letter in the list, Windows couldn't tell.
        let has_letter = |drive: &Drive| !matches!(drive.kind, DriveKind::Device | DriveKind::Wsl);
        if drives.iter().any(has_letter) {
            // The Linux distributions aren't plugged in.
            for drive in before.iter().filter(|drive| drive.kind != DriveKind::Wsl) {
                if drives.iter().all(|now| now.path != drive.path) {
                    self.leave(&drive.path, self.visible_tabs(), cx);
                }
            }
        }
    }

    /// The folder's own date, read now in the background: milliseconds since 1970, as its row in its parent's list
    /// has them, or 0 when it can't be read. Every add, delete and rename in the folder moves it at once; the row
    /// catches up a moment later, and then the two agree.
    pub fn folder_date(&self, path: &str) -> Fut<i64> {
        let reading = self.source.entries_of(vec![PathBuf::from(path)]);
        Box::pin(async move { reading.await.first().map_or(0, |entry| entry.modified) })
    }
}

/// Whether `folder`, which the watcher names as text, is the folder `watched`.
fn is_watched(folder: &str, watched: Option<&Path>) -> bool {
    watched.is_some_and(|watched| same_path(folder, &into_text(watched)))
}
