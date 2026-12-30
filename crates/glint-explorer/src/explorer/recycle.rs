//! The Recycle Bin: Restore, Delete for good and Empty.
//!
//! What's in the bin is restored or deleted for good, never opened or changed where it is (the file list says
//! so). Restore puts each item back into the folder it was deleted from, made again if it's gone, with Undo. What to do
//! with one whose name is taken there is asked ([`Ask::Taken`]). Deleting for good is asked first ([`Ask::Purge`]);
//! emptying the bin is asked by Windows itself.

use super::model::Explorer;
use super::ops::{ask_taken, notify_failed, run_op_busy};
use super::ops_types::{Ask, Failing, FileOp, MoveItem, OpNotice, PurgeAsk, Taken, Working};
use super::source::Fut;
use super::types::ExplorerEvent;
use glint_core::recycle::Held;
use glint_model::entries::{FileEntry, is_recycled};
use gpui_kit::{Context, Task};
use std::path::Path;

impl Explorer {
    /// Re-reads the Recycle Bin in the tabs on screen that show it, and tells who else shows something of it: nothing
    /// watches it, so after what's done here and when the window is back in front.
    pub fn reload_recycle_bins(&mut self, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::BinChanged);
        for id in self.visible_tabs() {
            if self.recycle_bin_of(Some(id)) {
                self.reload(Some(id), cx).detach();
            }
        }
    }

    /// What the Recycle Bin holds, on all the drives together. `None` where that isn't known.
    pub fn bin_holds(&self) -> Fut<Option<Held>> {
        self.source.recycle_held()
    }

    /// Restore in the Recycle Bin: each item back into the folder it was deleted from (made again if it's gone),
    /// with Undo.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn restore_recycled(entries: &[FileEntry], cx: &mut Context<Self>) -> Task<()> {
        let items: Vec<MoveItem> = entries
            .iter()
            .filter(|e| is_recycled(e))
            .filter_map(|e| {
                // The listing keeps an item's name as it was before deletion only as text, so a name that isn't
                // Unicode comes back with U+FFFD in it.
                e.origin.as_ref().map(|folder| MoveItem {
                    path: e.path.clone(),
                    folder: folder.clone(),
                    name: e.name.clone().into(),
                })
            })
            .collect();
        Self::restore_items(items, Taken::Ask, cx)
    }

    /// Brings `items` back from the Recycle Bin, with Undo. `taken` says what to do with one whose name is taken, and
    /// is the answer to [`Ask::Taken`].
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn restore_items(items: Vec<MoveItem>, taken: Taken, cx: &mut Context<Self>) -> Task<()> {
        if items.is_empty() {
            return Task::ready(());
        }
        let count = items.len();
        cx.spawn(async move |this, cx| {
            let op = FileOp::Restore { items, taken };
            if let Err(error) = run_op_busy(&this, cx, op, Working::Restoring(count)).await
                && let Err(error) = ask_taken(&this, cx, error)
            {
                notify_failed(&this, cx, Failing::Restore, error);
            }
        })
    }

    /// Delete for good in the Recycle Bin: asks first, naming the items as they were ([`Ask::Purge`]); the answer
    /// yes calls [`Explorer::confirm_purge`]. `next` is selected afterwards.
    pub fn purge_recycled(&mut self, entries: &[FileEntry], next: Option<&Path>, cx: &mut Context<Self>) {
        let items: Vec<&FileEntry> = entries.iter().filter(|e| is_recycled(e)).collect();
        if items.is_empty() {
            return;
        }
        cx.emit(ExplorerEvent::Ask(Ask::Purge(PurgeAsk {
            tab: self.active_tab_id(),
            paths: items.iter().map(|e| e.path.clone()).collect(),
            names: items.iter().map(|e| e.name.clone()).collect(),
            next: next.map(Path::to_path_buf),
        })));
    }

    /// The question of [`Ask::Purge`] or [`Ask::TooBig`] was answered yes: deletes the items for good, then selects the
    /// next one like Explorer does.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn confirm_purge(&mut self, ask: PurgeAsk, cx: &mut Context<Self>) -> Task<()> {
        if ask.paths.is_empty() {
            return Task::ready(());
        }
        let count = ask.paths.len();
        self.delete_shown(ask.tab, count, FileOp::Purge { paths: ask.paths }, ask.next, cx)
    }

    /// Empties the Recycle Bin, every drive's, which the window asked about already.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn empty_recycle_bin(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let emptying = self.source.recycle_empty();
        cx.spawn(async move |this, cx| {
            let result = emptying.await;
            this.update(cx, |this, cx| {
                match result {
                    Ok(true) => cx.emit(ExplorerEvent::Operation(OpNotice::EmptiedBin)),
                    // It was cancelled while it ran.
                    Ok(false) => {}
                    Err(error) => cx.emit(ExplorerEvent::Operation(OpNotice::Failed {
                        what: Failing::EmptyBin,
                        message: error.to_string(),
                    })),
                }
                this.reload_recycle_bins(cx);
            })
            .ok();
        })
    }
}
