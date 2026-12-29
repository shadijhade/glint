//! The basket: files gathered from several folders to be moved, copied, zipped or renamed together.
//!
//! Items are added from the keyboard (Ctrl+Shift+B), the palette or by dropping them on the dock, and stay while
//! the person goes from folder to folder. The basket is a plain list of paths in the [`Explorer`]: it costs
//! nothing while it is empty (no timer, no watcher, no redraw). It goes along with what Glint renames or moves, and it is
//! checked against the disk only when it is used, so an item that is gone by then is dropped
//! ([`Explorer::prune_basket`]).

use super::into_archive::{add_into, archive_at};
use super::model::Explorer;
use super::nav::same_item;
use super::ops::{CopyInto, copy_into, notify_failed, queues};
use super::ops_types::{Failing, JobKind, OpNotice};
use super::queue::queue_take;
use super::types::ExplorerEvent;
use glint_model::paths::{in_archive_path, into_text, is_recycle_bin, parent_path, path_key, same_path};
use gpui_kit::{Context, Task};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

impl Explorer {
    /// What the basket holds, in the order it was filled.
    #[must_use]
    pub fn basket(&self) -> &[String] {
        &self.ops.basket
    }

    /// These paths as rows (size, date, kind), read in the background: what the basket's drawer and the sidebar show of
    /// items that no folder shown lists. One that can't be read still gets its row.
    pub fn rows_of(&self, paths: Vec<PathBuf>) -> super::source::Fut<Vec<glint_model::entries::FileEntry>> {
        self.source.entries_of(paths)
    }

    /// Adds `paths` to the basket (Ctrl+Shift+B). What is in it already, and what can't be moved or copied from
    /// where it is (inside an archive, in the Recycle Bin), is left out. Says how many
    /// were added.
    pub fn add_to_basket(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let mut added = 0;
        for path in paths {
            // The folder it is in says whether it is inside an archive. Its own name doesn't: a zip, a Word file or a
            // program is a file like any other.
            if path.is_empty() || in_archive_path(&parent_path(&path)) || is_recycle_bin(&path) {
                continue;
            }
            if self.ops.basket.iter().any(|held| same_path(held, &path)) {
                continue;
            }
            self.ops.basket.push(path);
            added += 1;
        }
        cx.emit(ExplorerEvent::Operation(OpNotice::Basketed {
            added,
            total: self.ops.basket.len(),
        }));
        if added > 0 {
            cx.notify();
        }
    }

    /// Takes out of the basket the items a move of it took where it went: `moved` are where the basket has them. What it held
    /// of a folder in it went along with that one.
    pub(super) fn basket_moved<'a>(&mut self, moved: impl IntoIterator<Item = &'a str>, cx: &mut Context<Self>) {
        let moved: HashSet<String> = moved.into_iter().map(path_key).collect();
        let held = self.ops.basket.iter().map(|held| path_key(held));
        let gone: HashSet<String> = held.filter(|held| moved.contains(held)).collect();
        if gone.is_empty() {
            return;
        }
        let is_gone = |path: &Path| gone.contains(&path_key(&into_text(path)));
        (self.ops.basket).retain(|held| !Path::new(held).ancestors().any(is_gone));
        cx.notify();
    }

    /// Takes one item out of the basket.
    pub fn remove_from_basket(&mut self, path: &str, cx: &mut Context<Self>) {
        let before = self.ops.basket.len();
        self.ops.basket.retain(|held| !same_path(held, path));
        if self.ops.basket.len() != before {
            cx.notify();
        }
    }

    /// Empties the basket. The files stay where they are.
    pub fn empty_basket(&mut self, cx: &mut Context<Self>) {
        if !self.ops.basket.is_empty() {
            self.ops.basket.clear();
            cx.notify();
        }
    }

    /// Drops what is no longer where it was (deleted since it was added, or moved or renamed by another program), looking
    /// in the background. What is on a drive or share that is away stays. The task is done when the basket is as it should
    /// be.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn prune_basket(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if self.ops.basket.is_empty() {
            return Task::ready(());
        }
        let looking = self.source.missing(self.ops.basket.iter().map(PathBuf::from).collect());
        cx.spawn(async move |this, cx| {
            let gone = looking.await;
            if gone.is_empty() {
                return;
            }
            this.update(cx, |this, cx| {
                // The basket names its items by text.
                this.ops
                    .basket
                    .retain(|held| !gone.iter().any(|g| g.to_str().is_some_and(|g| same_path(g, held))));
                cx.notify();
            })
            .ok();
        })
    }

    /// "Move here" and "Copy here": what the basket holds goes into the folder shown, through the copy queue, but for what
    /// that doesn't do (`queues`): a copy beside its original, and what comes from a phone or goes to one. In an archive it is
    /// added to that. A move takes each item out of the basket once it arrived (`basket_moved`), so what fails or is
    /// cancelled stays. A copy keeps them for the next folder, and so does a move the queue won't take, which is said.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn basket_to_here(&mut self, kind: JobKind, cx: &mut Context<Self>) -> Task<()> {
        let dest = self.current_dest();
        if self.paste_target(&dest, cx).is_none() {
            return Task::ready(());
        }
        let (target_tab, pruning) = (self.active_tab_id(), self.prune_basket(cx));
        cx.spawn(async move |this, cx| {
            pruning.await;
            let Ok(items) = this.update(cx, |this, _| this.ops.basket.clone()) else {
                return;
            };
            // Moving an item into the folder it is in does nothing.
            let items: Vec<String> = items
                .into_iter()
                .filter(|item| kind == JobKind::Copy || !same_item(Path::new(&parent_path(item)), &dest))
                .collect();
            if items.is_empty() {
                return;
            }
            // The basket holds its items as text.
            let sources: Vec<PathBuf> = items.into_iter().map(PathBuf::from).collect();
            if let Some(into) = archive_at(&this, cx, &dest).await {
                let went = add_into(&this, cx, sources, into, kind).await.unwrap_or_default();
                let went = went.iter().filter_map(|path| path.to_str());
                // The basket has them where they were.
                this.update(cx, |this, cx| this.basket_moved(went, cx)).ok();
                return;
            }
            if !queues(&sources, &dest) {
                let job = CopyInto {
                    kind,
                    sources,
                    target_tab,
                    target: dest,
                };
                let done = copy_into(&this, cx, job).await;
                if let (JobKind::Move, Some(done)) = (kind, done) {
                    // The basket has gone along with them.
                    this.update(cx, |this, cx| {
                        let there = done.went().into_iter().filter_map(|(_, to)| to.to_str());
                        this.basket_moved(there, cx);
                    })
                    .ok();
                }
                return;
            }
            if let Err(error) = queue_take(&this, cx, kind, sources, dest).await {
                notify_failed(&this, cx, Failing::Queue(kind), error);
            }
        })
    }

    /// "Batch rename": the batch rename dialog opens with what the basket holds.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn basket_batch_rename(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let pruning = self.prune_basket(cx);
        cx.spawn(async move |this, cx| {
            pruning.await;
            this.update(cx, |this, cx| {
                let items = this.ops.basket.clone();
                if !items.is_empty() {
                    cx.emit(ExplorerEvent::BatchRename(items));
                }
            })
            .ok();
        })
    }
}
