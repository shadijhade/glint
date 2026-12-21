//! File operations: copy and move through Windows' file engine or the copy queue, delete, drops, copy to the other
//! pane, and the "busy" toast that slow work shows.
//!
//! The method checks first (archives, closed folders and the Recycle Bin are read-only: it
//! raises the matching notice), then spawns a task that asks the [`Source`](super::Source). Windows' file engine runs
//! on a blocking thread of core's, with its own progress and conflict dialogs; the UI thread only awaits. When it is
//! done the model offers Undo, reads the folder again and selects what arrived. Every method returns a `Task` that
//! resolves when all that is done; detach it to let it run (dropping it stops waiting, not Windows).

use super::clipboard::link_into;
use super::errors::FileOpError;
use super::model::{Explorer, Prefs, Seen};
use super::nav::same_item;
use super::ops_types::{
    ArchiveJob, Ask, BusyEvent, Confirmation, Deleting, DropAction, Failing, FileOp, ItemResult, JobKind, MoveItem,
    OpNotice, OtherPane, Performed, PurgeAsk, Working,
};
use super::types::{ExplorerEvent, NavOptions, Notice, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::marks::carry::Uncarried;
use glint_model::entries::child_path;
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_model::paths::{base_name, into_text, is_recycle_bin, name_there, server_alone, share_root};
use gpui_kit::{App, AsyncApp, Context, Task, WeakEntity};
use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Slow work shows its toast after this long, so that quick operations finish before it appears.
const BUSY_AFTER: Duration = Duration::from_millis(500);

impl Explorer {
    /// Slow work starts. Its toast shows if it is still running half a second from now. Pair with
    /// [`Explorer::end_busy`].
    pub(super) fn begin_busy(&mut self, what: Working, cx: &mut Context<Self>) -> u64 {
        self.ops.busy_seq += 1;
        let id = self.ops.busy_seq;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY_AFTER).await;
            this.update(cx, |this, cx| this.show_busy(id, cx)).ok();
        });
        self.ops.busy.insert(
            id,
            super::ops_state::BusyWork {
                what,
                shown: false,
                _timer: Some(timer),
            },
        );
        id
    }

    fn show_busy(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(work) = self.ops.busy.get_mut(&id) {
            work.shown = true;
            cx.emit(ExplorerEvent::Busy(BusyEvent::Shown {
                id,
                what: work.what.clone(),
            }));
        }
    }

    /// The slow work ended: its toast goes, and the taskbar button once nothing else runs.
    pub(super) fn end_busy(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(work) = self.ops.busy.remove(&id) else {
            return;
        };
        cx.emit(ExplorerEvent::Busy(BusyEvent::Ended {
            id,
            was_shown: work.shown,
            idle: self.is_idle(),
        }));
    }

    /// How many slow operations (copy, move, delete…) are running. An update waits for 0 before the app closes.
    #[must_use]
    pub fn busy_count(&self) -> usize {
        self.ops.busy.len() + self.archives.running()
    }

    /// Nothing is running: no operation, and no archive work (the taskbar button is cleared once this is so).
    pub(super) fn is_idle(&self) -> bool {
        self.busy_count() == 0
    }
}

/// Runs `op` as slow work: its toast, and a copy or move into the queue where Settings say so.
///
/// # Errors
///
/// Why the file engine failed, as [`run_op`] gives it.
pub(super) async fn run_op_busy(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    op: FileOp,
    what: Working,
) -> Result<bool, FileOpError> {
    let id = this.update(cx, |this, cx| this.begin_busy(what, cx)).ok();
    let result = run_op(this, cx, op).await;
    if let Some(id) = id {
        this.update(cx, |this, cx| this.end_busy(id, cx)).ok();
    }
    result
}

/// The copy or move of `op` that the copy queue does: one into another folder. With an item already in `dest` it is
/// Windows' own: a copy there gets Windows' "… - Copy" name (the queue would ask about every name, each taken by
/// the item itself), and a move there has nothing to do.
fn for_queue(op: &FileOp) -> Option<(JobKind, Vec<PathBuf>, PathBuf)> {
    let (kind, sources, dest) = match op {
        FileOp::Copy { sources, dest } => (JobKind::Copy, sources, dest),
        FileOp::Move { sources, dest } => (JobKind::Move, sources, dest),
        _ => return None,
    };
    let in_place = sources.iter().any(|source| in_folder(source, dest));
    (!in_place).then(|| (kind, sources.clone(), dest.clone()))
}

/// What the person is told of the items whose marks didn't come along and stay where they were, with why for the
/// first or for them all when they share it. None when every item's marks came along.
fn marks_left(uncarried: &[Uncarried]) -> Option<String> {
    let first = uncarried.first()?;
    let (name, why) = (base_name(&first.source), first.why.to_string());
    let said = if uncarried.len() == 1 {
        crate::t!("The marks of “{name}” didn't come along: {why}", name = name, why = why)
    } else if uncarried.iter().all(|left| left.why == first.why) {
        plural_sentence(
            uncarried.len(),
            "The marks of {n} item didn't come along: {why}",
            "The marks of {n} items didn't come along: {why}",
            &[("why", &why)],
        )
        .into()
    } else {
        plural_sentence(
            uncarried.len(),
            "The marks of {n} item didn't come along. The first is “{name}”: {why}",
            "The marks of {n} items didn't come along. The first is “{name}”: {why}",
            &[("name", name), ("why", &why)],
        )
        .into()
    };
    Some(said.to_string())
}

/// A copy or move goes to the copy queue where Settings say copies do (it says what it did when it is done), if the
/// queue does it ([`for_queue`]) and takes it; anything else goes through Windows' file engine, then Undo is offered
/// for what it did. So what the queue won't take is done as if Settings didn't send copies to it, with Windows' own
/// dialogs: a folder that needs an administrator's rights gets Windows' prompt for them. Resolves `false` when the
/// person cancelled in one of Windows' dialogs (what was done by then can still be undone).
///
/// A copy that fails partway still offers Undo for what it copied, then gives its error.
///
/// # Errors
///
/// Why Windows' file engine failed.
pub(super) async fn run_op(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, op: FileOp) -> Result<bool, FileOpError> {
    let Ok((source, prefs)) = this.update(cx, |this, cx| (this.source.clone(), Prefs::read(cx))) else {
        return Ok(false);
    };
    if prefs.copy_queue
        && let Some((kind, sources, dest)) = for_queue(&op)
        && super::queue::queue_take(this, cx, kind, sources, dest).await.is_ok()
    {
        return Ok(true);
    }
    let performed = match source.file_op(op.clone(), prefs.mover).await {
        Ok(performed) => performed,
        Err(error) => {
            // What was copied before the failure is still said, and can be undone.
            if let Some(performed) = done_before(&error) {
                this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
            }
            return Err(error);
        }
    };
    let completed = performed.completed;
    this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
    Ok(completed)
}

/// What a file operation did before it stopped partway, as its error carries it: shown and undone as what a
/// cancelled one did.
fn done_before(error: &FileOpError) -> Option<Performed> {
    let FileOpError::Shell(glint_core::shell::Error::Incomplete { done, .. }) = error else {
        return None;
    };
    Some(Performed {
        completed: false,
        items: done
            .iter()
            .map(|item| ItemResult {
                from: item.from.clone(),
                to: item.to.clone(),
            })
            .collect(),
        uncarried: Vec::new(),
    })
}

impl Explorer {
    /// Runs a copy, move, rename, delete, restore, purge or Sync through Windows' file engine (Settings can send copies
    /// and moves through the copy queue; Undo is offered for what was done). Resolves `Ok(false)` if the person
    /// cancelled in one of Windows' dialogs. No toast of its own: the operations below wrap it in one.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn file_op(op: FileOp, cx: &mut Context<Self>) -> Task<Result<bool, FileOpError>> {
        cx.spawn(async move |this, cx| run_op(&this, cx, op).await)
    }

    /// What was done is remembered for Undo and said with an Undo button, and what is in the Recycle Bin may have
    /// changed.
    pub(super) fn after_file_op(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let done: Vec<(&Path, &Path)> = performed
            .items
            .iter()
            .filter_map(|item| item.to.as_deref().map(|to| (item.from.as_path(), to)))
            .collect();
        let count = done.len();
        if let Some(&(first_from, first_to)) = done.first() {
            // Taking back a copy recycles it rather than deleting it for good.
            let recycle = || UndoAction::Recycle(done.iter().map(|(_, to)| to.to_path_buf()).collect());
            let back = || -> Vec<MoveItem> {
                done.iter()
                    .filter_map(|(from, to)| MoveItem::back(from, to.to_path_buf()))
                    .collect()
            };
            match op {
                FileOp::Copy { dest, .. } => {
                    let undo = self.remember_undo(UndoWhat::Copy(count), recycle(), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                        count,
                        dest: dest.clone(),
                        undo: Some(undo),
                    }));
                }
                // Sync's copies land in subfolders, out of sight: it says so.
                FileOp::CopyInto { .. } => {
                    let undo = self.remember_undo(UndoWhat::Sync(count), recycle(), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Synced { count, undo }));
                }
                FileOp::Move { dest, .. } => {
                    let undo = self.remember_undo(UndoWhat::Move(count), UndoAction::MoveBack(back()), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Moved {
                        count,
                        dest: dest.clone(),
                        undo,
                    }));
                }
                FileOp::Rename { .. } => {
                    let undo = self.remember_undo(
                        UndoWhat::Rename(base_name(&into_text(first_to)).to_owned()),
                        UndoAction::Rename {
                            path: first_to.to_path_buf(),
                            name: first_from.file_name().unwrap_or_default().to_os_string(),
                        },
                        cx,
                    );
                    cx.emit(ExplorerEvent::Operation(OpNotice::Renamed {
                        to: first_to.to_path_buf(),
                        undo,
                    }));
                }
                FileOp::Delete { .. } => {
                    let undo = self.remember_undo(UndoWhat::Delete(count), UndoAction::Restore(back()), cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count, undo }));
                }
                FileOp::Restore { items, .. } => self.remember_restored(items, &done, cx),
                // Undo's own steps and delete-for-good have nothing to take back.
                FileOp::MoveBack { .. } | FileOp::Purge { .. } => {}
            }
        }
        // What's in the Recycle Bin changed.
        if matches!(
            op,
            FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. }
        ) {
            self.reload_recycle_bins(cx);
        }
        if let Some(said) = marks_left(&performed.uncarried) {
            cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
        }
    }

    /// [`Explorer::after_file_op`] for a restore of the items `asked`. The others of `done` had the name of one, and
    /// went to the Recycle Bin for it: the same Ctrl+Z brings them back.
    fn remember_restored(&mut self, asked: &[MoveItem], done: &[(&Path, &Path)], cx: &mut Context<Self>) {
        let asked: HashSet<&Path> = asked.iter().map(|item| item.path.as_path()).collect();
        let (mut restored, mut replaced) = (Vec::new(), Vec::new());
        for &(from, to) in done {
            if asked.contains(from) {
                restored.push(to.to_path_buf());
            } else {
                replaced.extend(MoveItem::back(from, to.to_path_buf()));
            }
        }
        let (count, gone) = (restored.len(), replaced.len());
        // It ended before anything came back.
        if count == 0 {
            let undo = self.remember_undo(UndoWhat::Delete(gone), UndoAction::Restore(replaced), cx);
            cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count: gone, undo }));
            return;
        }
        let mut action = UndoAction::Recycle(restored);
        if gone > 0 {
            action = UndoAction::Sequence(vec![UndoAction::Restore(replaced), action]);
        }
        let undo = self.remember_undo(UndoWhat::Restore(count), action, cx);
        cx.emit(ExplorerEvent::Operation(OpNotice::Restored { count, undo }));
    }

    /// Opens `folder` again in `tab` without a trip through history or a loading state, selecting `select` (after an
    /// operation).
    pub(super) fn show_in(
        &mut self,
        tab: TabId,
        folder: Location,
        select: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.navigate_task(
            folder,
            NavOptions {
                select,
                no_history: true,
                quiet: true,
                tab: Some(tab),
                ..Default::default()
            },
            cx,
        )
    }

    /// Whether `tab` shows the folder `dest` itself, not a search in it.
    pub(super) fn shows(&self, tab: TabId, dest: &Path) -> bool {
        self.tabs
            .get(&tab)
            .is_some_and(|t| same_item(dest, Path::new(&t.location.os_text())) && t.find.is_none())
    }

    /// [`Explorer::show_in`] for `dest` when `tab` shows it ([`Explorer::shows`]); `None` when it doesn't.
    pub(super) fn show_again(
        &mut self,
        tab: TabId,
        dest: &Path,
        select: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        self.shows(tab, dest)
            .then(|| self.show_in(tab, Location::from_path(dest), Some(select), cx))
    }

    /// The folder open in the other pane, when there is one to copy or move into: an archive isn't one, nor a
    /// folder Windows keeps closed, nor a server's list of shares, nor the Recycle Bin.
    #[must_use]
    pub fn other_pane_folder(&self) -> Option<(TabId, PathBuf)> {
        if !self.dual_view.shown {
            return None;
        }
        let other = self.panes.get(usize::from(self.active_pane == 0))?;
        let tab = self.tabs.get(&other.active)?;
        let can_take = tab.ready && tab.shows_a_folder() && tab.archive().is_none() && !tab.is_closed();
        can_take.then(|| (tab.id, tab.location.to_path_buf()))
    }

    /// Dual-pane view: copies (or moves) items (the selection by default) to the folder open in the other pane, through
    /// Windows' file engine. Items in an archive are extracted first ([`ArchiveJob::CopyTo`]).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_to_other_pane(
        &mut self,
        kind: JobKind,
        paths: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab_id = self.active_tab_id();
        let paths = paths.unwrap_or_else(|| {
            self.tabs
                .get(&tab_id)
                .map(|t| t.selection.iter().map(Path::to_path_buf).collect())
                .unwrap_or_default()
        });
        let Some((target_tab, target)) = self.other_pane_folder() else {
            let other = self
                .panes
                .get(usize::from(self.active_pane == 0))
                .map(|p| p.active)
                .and_then(|id| self.tabs.get(&id));
            let why = match other {
                Some(other) if other.archive().is_some() => OtherPane::ReadOnly,
                Some(other) if other.is_closed() => OtherPane::Closed,
                Some(other) if other.find.is_none() && Self::shared_notice(other.server(), cx) => {
                    return Task::ready(());
                }
                _ => OtherPane::NoFolder,
            };
            cx.emit(ExplorerEvent::Operation(OpNotice::OtherPane(why)));
            return Task::ready(());
        };
        if kind == JobKind::Move && self.closed_of(Some(tab_id)) {
            self.closed_notice(Some(tab_id), cx);
            return Task::ready(());
        }
        if kind == JobKind::Move && Self::shared_notice(sharing(&paths), cx) {
            return Task::ready(());
        }
        if self.recycle_bin_of(Some(tab_id)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if self.archive_of(Some(tab_id)).is_some() {
            if kind == JobKind::Move {
                Self::read_only_notice(cx);
            } else if !paths.is_empty() {
                cx.emit(ExplorerEvent::FromArchive(ArchiveJob::CopyTo {
                    // Paths inside an archive are text.
                    paths: paths.iter().map(into_text).collect(),
                    target_tab,
                    target,
                }));
            }
            return Task::ready(());
        }
        let dest = target.as_path();
        let sources: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| !in_folder(p, dest) && !same_item(p, dest))
            .collect();
        if sources.is_empty() {
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind,
                sources,
                target_tab,
                target,
                from_tab: tab_id,
                reload_after_move: true,
            };
            copy_into(&this, cx, job).await;
        })
    }

    /// Copies files already extracted from an archive into `target` (the other pane's folder), and shows them there:
    /// the second half of [`ArchiveJob::CopyTo`]. [`Explorer::run_archive_job`] removes the staged copies afterwards.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_staged(
        &mut self,
        staged: Vec<PathBuf>,
        target_tab: TabId,
        target: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if staged.is_empty() {
            return Task::ready(());
        }
        let from = self.active_tab_id();
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind: JobKind::Copy,
                sources: staged,
                target_tab,
                target,
                from_tab: from,
                reload_after_move: false,
            };
            copy_into(&this, cx, job).await;
        })
    }

    /// Files dropped on a folder (from File Explorer, the desktop, another pane or tab): copied, moved or linked, as
    /// `action` says (and the drag's picture said), links made as [`Explorer::paste_as_links`] makes them. On the
    /// Recycle Bin they are recycled, whatever `action` is. Which folder is under the pointer, and the drag's
    /// picture, are the drag and drop part's.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn drop_files(paths: Vec<PathBuf>, dest: &Path, action: DropAction, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.to_path_buf();
        if is_bin(&dest) {
            let count = paths.len();
            let confirm = recycle_confirmation(cx);
            return cx.spawn(async move |this, cx| {
                let op = FileOp::Delete {
                    paths,
                    how: Deleting::ToRecycleBin,
                    confirm,
                };
                if let Err(error) = run_op_busy(&this, cx, op, Working::Deleting(count)).await
                    && let Err(error) = ask_too_big(&this, cx, error, None, None)
                {
                    notify_failed(&this, cx, Failing::DeleteItems { count }, error);
                }
            });
        }
        let sources: Vec<PathBuf> = paths.into_iter().filter(|path| droppable(path, &dest)).collect();
        if sources.is_empty() {
            return Task::ready(());
        }
        let kind = match action {
            DropAction::Copy => JobKind::Copy,
            DropAction::Move => JobKind::Move,
            DropAction::Link => return Self::link_dropped(sources, dest, cx),
        };
        let count = sources.len();
        cx.spawn(async move |this, cx| {
            let select: Vec<PathBuf> = sources
                .iter()
                .map(|path| child_path(&dest, name_there(path).unwrap_or_default()))
                .collect();
            let (op, working) = copy_or_move(kind, sources, dest.clone());
            match run_op_busy(&this, cx, op, working).await {
                Ok(false) => {}
                Ok(true) => {
                    let shown = this
                        .update(cx, |this, cx| {
                            let shown = this
                                .showing(&dest)
                                .and_then(|tab| this.show_again(tab, &dest, select, cx));
                            // A move said so already, with Undo.
                            if shown.is_none() && kind == JobKind::Copy {
                                cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                                    count,
                                    dest: dest.clone(),
                                    undo: None,
                                }));
                            }
                            shown
                        })
                        .ok()
                        .flatten();
                    if let Some(navigation) = shown {
                        navigation.await;
                    }
                }
                Err(error) => notify_failed(&this, cx, Failing::CopyOrMove { kind, count }, error),
            }
        })
    }

    /// [`Explorer::drop_files`] with Alt or Ctrl+Shift: `sources` linked into `dest`, the links selected where a
    /// tab on screen shows it.
    fn link_dropped(sources: Vec<PathBuf>, dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let links = link_into(&this, cx, sources, &dest, |count| Failing::LinkItems { count }).await;
            if links.is_empty() {
                return;
            }
            let shown = this
                .update(cx, |this, cx| {
                    this.showing(&dest)
                        .and_then(|tab| this.show_again(tab, &dest, links, cx))
                })
                .ok()
                .flatten();
            if let Some(navigation) = shown {
                navigation.await;
            }
        })
    }

    /// The tab on screen that shows the folder `dest` itself, where what a drop made there can be selected.
    fn showing(&self, dest: &Path) -> Option<TabId> {
        self.visible_tabs()
            .into_iter()
            .find(|&id| self.tabs.get(&id).is_some_and(|t| !t.is_this_pc()) && self.shows(id, dest))
    }

    /// Moves to the Recycle Bin or deletes for good, as `how` says, then selects `next` like Explorer does. Windows
    /// asks first where Settings say so, and an item too big for the Recycle Bin is asked about ([`Ask::TooBig`]).
    /// Read-only places say so instead.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn delete_paths(
        &mut self,
        paths: Vec<PathBuf>,
        how: Deleting,
        next: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        if paths.is_empty() {
            return Task::ready(());
        }
        let tab = self.active_tab_id();
        if self.archive_of(Some(tab)).is_some() {
            Self::read_only_notice(cx);
            return Task::ready(());
        }
        if self.closed_of(Some(tab)) {
            self.closed_notice(Some(tab), cx);
            return Task::ready(());
        }
        if Self::shared_notice(sharing(&paths), cx) {
            return Task::ready(());
        }
        let op = FileOp::Delete {
            paths: paths.clone(),
            how,
            confirm: recycle_confirmation(cx),
        };
        self.delete_shown(tab, paths, op, next, cx)
    }

    /// Deletes `paths`, which `tab` shows, with `op`, then selects `next` like Explorer does.
    pub(super) fn delete_shown(
        &mut self,
        tab: TabId,
        paths: Vec<PathBuf>,
        op: FileOp,
        next: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        // What the tab shows now: a completion that lands after the person moved on isn't shown there.
        let seen = self.seen(tab);
        cx.spawn(async move |this, cx| {
            let stayed = match run_op_busy(&this, cx, op, Working::Deleting(paths.len())).await {
                Ok(true) => Some(Vec::new()),
                Ok(false) => None,
                Err(error) => match ask_too_big(&this, cx, error, Some(tab), next.clone()) {
                    Ok(too_big) => Some(too_big),
                    Err(error) => return notify_failed(&this, cx, Failing::Delete, error),
                },
            };
            let navigation = this
                .update(cx, |this, cx| {
                    this.after_delete(tab, seen.clone(), &paths, stayed.as_deref(), next.as_deref(), cx)
                })
                .ok()
                .flatten();
            if let Some(navigation) = navigation {
                navigation.await;
            }
        })
    }

    /// The folder is read again with the next item selected; a search's results lose what went instead. `stayed` are
    /// the items that were too big for the Recycle Bin, and `None` when the person cancelled in Windows' dialog: they
    /// stay selected.
    fn after_delete(
        &mut self,
        tab: TabId,
        seen: Option<Seen>,
        paths: &[PathBuf],
        stayed: Option<&[PathBuf]>,
        next: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let t = self.tabs.get(&tab)?;
        let Some(find) = &t.find else {
            // Without a next item the tab keeps what it has selected, as far as it is still there.
            let all_went = stayed.is_some_and(<[PathBuf]>::is_empty);
            let select = next.filter(|_| all_went).map(|next| vec![next.to_path_buf()]);
            // The person went to another folder (or is on the way to one) while Windows deleted: re-opening the
            // one left would pull the tab back.
            if !self.still_shows(tab, seen) {
                return None;
            }
            let location = t.location.clone();
            return Some(self.show_in(tab, location, select, cx));
        };
        let stayed = stayed?;
        // What is in a folder that stayed is still there too.
        let went = |path: &&PathBuf| !stayed.iter().any(|stays| path.starts_with(stays));
        let gone: HashSet<&OsStr> = paths.iter().filter(went).map(|path| path.as_os_str()).collect();
        let entries: Vec<_> = find
            .entries
            .iter()
            .filter(|e| !gone.contains(e.path.as_os_str()))
            .cloned()
            .collect();
        if entries.len() == find.entries.len() {
            // Nothing in the results went, so they keep what is selected.
            return None;
        }
        let select: Vec<&Path> = match stayed {
            [] => next.into_iter().collect(),
            _ => stayed.iter().map(PathBuf::as_path).collect(),
        };
        self.set_find_entries(tab, entries, &select, cx);
        None
    }

    /// Replaces a search's results and selects `select` in them.
    pub(super) fn set_find_entries(
        &mut self,
        tab: TabId,
        entries: Vec<glint_model::entries::FileEntry>,
        select: &[&Path],
        cx: &mut Context<Self>,
    ) {
        self.update_tab(tab, |t| {
            if let Some(find) = &mut t.find {
                find.entries = entries.into();
            }
            let first = select.first().map(|path| path.to_path_buf());
            t.selection = super::tab::Selection {
                paths: std::sync::Arc::new(select.iter().copied().collect()),
                anchor: first.clone(),
                focus: first,
            };
        });
        self.rebuild_rows(tab, cx);
        cx.emit(ExplorerEvent::SelectionChanged(tab));
        self.tab_changed(tab, cx);
    }
}

/// What [`copy_into`] does.
struct CopyInto {
    /// Copy or move.
    kind: JobKind,
    sources: Vec<PathBuf>,
    /// The tab that shows `target`.
    target_tab: TabId,
    target: PathBuf,
    /// The tab the items come from: read again after a move, when `reload_after_move`.
    from_tab: TabId,
    reload_after_move: bool,
}

/// Copies or moves the items of `job` into its target, shown in its target tab, and reads the folder the items left
/// again after a move. The common half of [`Explorer::copy_to_other_pane`] and [`Explorer::copy_staged`].
async fn copy_into(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, job: CopyInto) {
    let CopyInto {
        kind,
        sources,
        target_tab,
        target,
        from_tab: tab,
        reload_after_move,
    } = job;
    let count = sources.len();
    let select: Vec<PathBuf> = sources
        .iter()
        .filter_map(|path| name_there(path))
        .map(|name| child_path(&target, name))
        .collect();
    let (op, working) = copy_or_move(kind, sources, target.clone());
    match run_op_busy(this, cx, op, working).await {
        Ok(false) => {}
        Ok(true) => {
            let navigation = this
                .update(cx, |this, cx| {
                    this.show_in(target_tab, Location::from_path(target), Some(select), cx)
                })
                .ok();
            if let Some(navigation) = navigation {
                navigation.await;
            }
            if kind == JobKind::Move && reload_after_move {
                this.update(cx, |this, cx| {
                    if this.tabs.get(&tab).is_some_and(|t| t.find.is_none()) {
                        this.reload(Some(tab), cx).detach();
                    }
                })
                .ok();
            }
        }
        Err(error) => notify_failed(this, cx, Failing::CopyOrMove { kind, count }, error),
    }
}

/// Whether Windows asks before it moves items to the Recycle Bin, as Settings say.
fn recycle_confirmation(cx: &App) -> Confirmation {
    if Prefs::one(cx, |s| s.file_ops.confirm_delete) {
        Confirmation::Ask
    } else {
        Confirmation::Skip
    }
}

/// The operation that copies or moves `sources` into `dest`, and the busy notice that says so.
fn copy_or_move(kind: JobKind, sources: Vec<PathBuf>, dest: PathBuf) -> (FileOp, Working) {
    let count = sources.len();
    match kind {
        JobKind::Copy => (FileOp::Copy { sources, dest }, Working::Copying(count)),
        JobKind::Move => (FileOp::Move { sources, dest }, Working::Moving(count)),
    }
}

/// Whether a drop on the folder `dest` would do something with `path`: it isn't in `dest` already, it is neither
/// `dest` nor a folder above it, and `dest` is no server's list of shares.
#[must_use]
pub fn droppable(path: &Path, dest: &Path) -> bool {
    listed_server(dest).is_none() && !in_folder(path, dest) && !dest.ancestors().any(|above| same_item(above, path))
}

/// The server that shares one of `paths`, and so alone renames, moves and deletes it.
pub(super) fn sharing(paths: &[impl AsRef<Path>]) -> Option<&str> {
    let shares = paths
        .iter()
        .filter_map(|path| path.as_ref().to_str().and_then(share_root));
    shares.map(|(server, _)| server).next()
}

/// The server whose shared folders `folder` lists (`\\nas`), to which it alone adds.
pub(super) fn listed_server(folder: &Path) -> Option<&str> {
    folder.to_str().and_then(server_alone)
}

/// Whether `dest` is the Recycle Bin, which takes every drop as a move. Glint's places are named by text.
pub fn is_bin(dest: &Path) -> bool {
    dest.to_str().is_some_and(is_recycle_bin)
}

/// Whether `path` is an item right in `folder`.
fn in_folder(path: &Path, folder: &Path) -> bool {
    path.parent().is_some_and(|parent| same_item(parent, folder))
}

/// Asks whether the items that were too big for the Recycle Bin go for good ([`Ask::TooBig`]), when that is why an
/// operation failed, and gives them. Yes deletes them and selects `next` in `tab`, or in the active one.
///
/// # Errors
///
/// `error` itself, when it failed for another reason.
pub(super) fn ask_too_big(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    error: FileOpError,
    tab: Option<TabId>,
    next: Option<PathBuf>,
) -> Result<Vec<PathBuf>, FileOpError> {
    let FileOpError::Shell(why) = &error else {
        return Err(error);
    };
    let Some(paths) = why.too_big().map(<[PathBuf]>::to_vec) else {
        return Err(error);
    };
    this.update(cx, |this, cx| {
        cx.emit(ExplorerEvent::Ask(Ask::TooBig(PurgeAsk {
            tab: tab.unwrap_or_else(|| this.active_tab_id()),
            names: paths
                .iter()
                .map(|path| base_name(&into_text(path)).to_owned())
                .collect(),
            paths: paths.clone(),
            next,
        })));
    })
    .ok();
    Ok(paths)
}

/// Asks what to do with the items whose names are taken where they go back to ([`Ask::Taken`]), when that is why an
/// operation failed.
///
/// # Errors
///
/// `error` itself, when it failed for another reason.
pub(super) fn ask_taken(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, error: FileOpError) -> Result<(), FileOpError> {
    let FileOpError::Shell(why) = &error else {
        return Err(error);
    };
    let Some(taken) = why.taken() else {
        return Err(error);
    };
    let items = taken
        .iter()
        .map(|item| MoveItem {
            path: item.path.clone(),
            folder: item.folder.clone(),
            name: item.name.clone(),
        })
        .collect();
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(Ask::Taken(items))))
        .ok();
    Ok(())
}

/// Says an operation failed, and why in `error`'s words.
pub(super) fn notify_failed(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, what: Failing, error: impl Display) {
    let message = error.to_string();
    this.update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Operation(OpNotice::Failed { what, message }));
    })
    .ok();
}
