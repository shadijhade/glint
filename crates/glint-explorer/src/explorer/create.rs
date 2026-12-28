//! New folder, New file and the New menu's kinds.
//!
//! A new item is made in the open folder, named in the interface's language as File Explorer names it ("New
//! folder", "New folder (2)"), the folder is read again with it selected, and its name goes into the rename box.
//! Undo recycles it. A search shown in the tab ends first: the new item belongs to the folder.

use super::model::{Explorer, Seen};
use super::ops::notify_failed;
use super::ops_types::{Failing, NewItem, NewKind, OpNotice};
use super::types::{ExplorerEvent, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text};
use glint_win::shell::device::is_on_device;
use gpui_kit::{Context, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The New menu's kinds are read again after this long (an app installed since then shows up).
const KINDS_FRESH: Duration = Duration::from_secs(30);

/// Whether a new item gets its name in the rename box once it shows, or has it already.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Naming {
    /// The rename box opens on it, as on "New folder".
    InPlace,
    /// It is named already, as New's quick folders are.
    Given,
}

/// What a new folder is called: as File Explorer calls one, in the interface's language.
pub(super) fn new_folder_name() -> String {
    // For translators: the name a new folder is given on the disk, as File Explorer names it.
    crate::t!("New folder").to_string()
}

impl Explorer {
    /// File Explorer's New menu kinds on this PC, as last read; each look starts another read in the background
    /// where the last is older than 30 s, and [`ExplorerEvent::NewKindsChanged`] says when it brings something
    /// new.
    pub fn new_kinds(&mut self, cx: &mut Context<Self>) -> Arc<[NewKind]> {
        self.load_new_kinds(cx);
        self.ops.new_kinds.clone()
    }

    /// Reads the New menu's kinds, unless they were read lately or are being read. A failed read leaves the kinds as
    /// they were and is tried again at the next look.
    pub fn load_new_kinds(&mut self, cx: &mut Context<Self>) {
        let fresh = self.ops.kinds_asked.is_some_and(|at| at.elapsed() < KINDS_FRESH);
        if self.ops.kinds_loading || fresh {
            return;
        }
        self.ops.kinds_loading = true;
        let reading = self.source.new_kinds();
        cx.spawn(async move |this, cx| {
            let found = reading.await;
            this.update(cx, |this, cx| {
                this.ops.kinds_loading = false;
                if let Ok(kinds) = found {
                    this.ops.kinds_asked = Some(Instant::now());
                    if kinds[..] != this.ops.new_kinds[..] {
                        this.ops.new_kinds = Arc::from(kinds);
                        cx.emit(ExplorerEvent::NewKindsChanged);
                        cx.notify();
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Where a new item can be made: the open folder, if it is a folder on disk that can be changed. Says why not
    /// when it can't (an archive, a folder Windows keeps closed, a server's list of shares).
    pub(super) fn new_item_folder(&mut self, cx: &mut Context<Self>) -> Option<(TabId, Location)> {
        let tab = self.active_tab_id();
        let folder = self.tabs.get(&tab)?.location.clone();
        if !folder.is_folder_path() {
            return None;
        }
        if self.archive_of(Some(tab)).is_some() {
            Self::read_only_notice(cx);
            return None;
        }
        if self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return None;
        }
        if Self::kept_notice(self.tabs.get(&tab)?.keeper(), cx) {
            return None;
        }
        Some((tab, folder))
    }

    /// A search shown in the tab ends (stopped if it runs) and its filter clears: the new item is in the folder.
    fn end_search(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let running = t.find.as_ref().map(|f| f.running);
        if running.is_none() && t.filter.is_empty() {
            return;
        }
        // Left for the folder, the results are what Forward brings back.
        let left = running.is_some().then(|| t.visit());
        self.update_tab(tab, |t| {
            t.find = None;
            t.filter.clear();
            if let Some(left) = left {
                t.step_back_from_search(left);
            }
        });
        if let Some(was_running) = running {
            self.stop_find_job(tab, was_running);
            cx.emit(ExplorerEvent::FindDropped { tab, was_running });
            self.after_find_ended(tab, cx);
        } else {
            self.rebuild_rows(tab, cx);
            self.tab_changed(tab, cx);
        }
    }

    /// Reads `folder` again in `tab` with what was made there selected, its search and its filter ended. A person who
    /// moved on since `seen` keeps their place, and what they searched for, filtered by or turned to since. Resolves whether
    /// the folder is shown.
    pub(super) fn show_made(
        &mut self,
        tab: TabId,
        seen: Option<Seen>,
        folder: Location,
        made: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(seen) = seen.filter(|seen| self.still_shows(tab, Some(seen))) else {
            return Task::ready(false);
        };
        let filters = self.tabs.get(&tab).is_some_and(|t| t.filter != seen.filter);
        if !filters && self.tabs.get(&tab).is_some_and(|t| !t.went_on(seen.at)) {
            self.end_search(tab, cx);
        }
        // Results that somebody went on in stay, and the folder is read again when they are left.
        if self.tabs.get(&tab).is_some_and(|t| t.find.is_some()) {
            return Task::ready(false);
        }
        self.show_in(tab, folder, made.filter(|_| !filters), seen.at, cx)
    }

    /// Creates "New folder" (or "New Text Document.txt") in the open folder and starts renaming it, named in the
    /// interface's language as File Explorer names it in Windows' own.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_item(&mut self, item: NewItem, cx: &mut Context<Self>) -> Task<()> {
        let name = match item {
            NewItem::Folder => new_folder_name(),
            // For translators: the name a new text file is given on the disk, before its ".txt", as File Explorer
            // names it.
            NewItem::File => format!("{}.txt", crate::t!("New Text Document")),
        };
        self.make_item(&name, item, Naming::InPlace, cx)
    }

    /// Creates a folder named `name` in the open folder (numbered when the name is taken) and selects it: one of New's
    /// quick folders, which is named already, so no rename box opens.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_folder_named(&mut self, name: &str, cx: &mut Context<Self>) -> Task<()> {
        self.make_item(name, NewItem::Folder, Naming::Given, cx)
    }

    /// Remembers for Undo that `made` was just made, as `what` says. A phone has no Recycle Bin that would take it back.
    pub(super) fn remember_made(&mut self, what: UndoWhat, made: &Path, cx: &mut Context<Self>) {
        if !is_on_device(made) {
            self.remember_undo(what, UndoAction::Recycle(vec![made.to_path_buf()]), cx);
        }
    }

    /// Creates `name`, a folder or an empty file, in the open folder, numbered like File Explorer when the name is
    /// taken; reads the folder again with it selected and starts renaming it where `naming` says so. Undo recycles it.
    fn make_item(&mut self, name: &str, item: NewItem, naming: Naming, cx: &mut Context<Self>) -> Task<()> {
        let Some((tab, folder)) = self.new_item_folder(cx) else {
            return Task::ready(());
        };
        let seen = self.seen(tab);
        let creating = self.source.create_entry(Path::new(&folder.os_text()), name, item);
        cx.spawn(async move |this, cx| {
            let created = match creating.await {
                Ok(created) => created,
                Err(error) => return notify_failed(&this, cx, Failing::Create(item), error),
            };
            let navigation = this
                .update(cx, |this, cx| {
                    let name = base_name(&into_text(&created)).to_owned();
                    let what = match item {
                        NewItem::Folder => UndoWhat::NewFolder(name),
                        NewItem::File => UndoWhat::NewFile(name),
                    };
                    this.remember_made(what, &created, cx);
                    this.show_made(tab, seen, folder, Some(vec![created.clone()]), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                // Not shown when the person has moved on meanwhile: then nothing is renamed.
                let shown = navigation.await;
                if shown && naming == Naming::InPlace {
                    this.update(cx, |this, cx| this.rename_made(tab, &created, cx)).ok();
                }
            }
        })
    }

    /// Makes a file of a kind Windows' New menu has (a Word document, a zip…) in the open folder, named as File
    /// Explorer names it, and starts renaming it; one its app makes is selected once it's there.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn new_of_kind(&mut self, kind: NewKind, cx: &mut Context<Self>) -> Task<()> {
        let Some((tab, folder)) = self.new_item_folder(cx) else {
            return Task::ready(());
        };
        // The app that makes one, or the template that is copied, needs a folder on a disk.
        if Self::device_notice(&[folder.to_path_buf()], cx) {
            return Task::ready(());
        }
        let seen = self.seen(tab);
        let making = self.source.new_file(Path::new(&folder.os_text()), &kind.ext);
        cx.spawn(async move |this, cx| {
            let created = match making.await {
                Ok(created) => created,
                Err(error) => {
                    return notify_failed(
                        &this,
                        cx,
                        Failing::MakeNew {
                            kind: kind.name.clone(),
                        },
                        error,
                    );
                }
            };
            let navigation = this
                .update(cx, |this, cx| {
                    match &created {
                        Some(created) => {
                            let what = UndoWhat::NewFile(base_name(&into_text(created)).to_owned());
                            this.remember_made(what, created, cx);
                        }
                        None => cx.emit(ExplorerEvent::Operation(OpNotice::AppIsMakingIt {
                            kind: kind.name.clone(),
                        })),
                    }
                    this.show_made(tab, seen, folder, created.clone().map(|c| vec![c]), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                // Not shown when the person has moved on meanwhile: then nothing is renamed.
                let shown = navigation.await;
                if let Some(created) = created.filter(|_| shown && !kind.by_app) {
                    this.update(cx, |this, cx| this.rename_made(tab, &created, cx)).ok();
                }
            }
        })
    }
}
