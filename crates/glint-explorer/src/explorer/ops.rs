//! File operations: copy and move through Windows' file engine or the copy queue, delete, drops, copy to the other
//! pane, and the "busy" toast that slow work shows.
//!
//! The method checks first (what is in an archive, a closed folder or the Recycle Bin can't be changed: it
//! raises the matching notice), then spawns a task that asks the [`Source`](super::Source). Windows' file engine runs
//! on a blocking thread of core's, with its own progress and conflict dialogs; the UI thread only awaits. When it is
//! done the model offers Undo, reads the folder again and selects what arrived. Every method returns a `Task` that
//! resolves when all that is done; detach it to let it run (dropping it stops waiting, not Windows).

use super::archive::{fetching, unstage};
use super::archive_types::Promise;
use super::clipboard::link_into;
use super::errors::{FileOpError, ResolveError};
use super::into_archive::{add_into, archive_at};
use super::model::{Explorer, Prefs, Seen};
use super::nav::same_item;
use super::ops_state::BusyWork;
use super::ops_types::{
    ArchiveJob, Ask, BusyEvent, Confirmation, CopyingInto, Deleting, Destination, DropAction, Failing, FileOp,
    ItemResult, JobKind, MoveItem, OpNotice, OtherPane, Performed, PurgeAsk, RecycleAsk, Went, Working, Yes,
};
use super::source::Resolved;
use super::types::{ExplorerEvent, NavOptions, Notice, TabId};
use super::undo_types::{UndoAction, UndoId, UndoWhat};
use glint_core::marks::carry::Uncarried;
use glint_core::recycle::has_no_bin;
use glint_model::entries::child_path;
use glint_model::format::plural_sentence;
use glint_model::location::Location;
use glint_model::paths::{Keeper, base_name, into_text, is_recycle_bin, name_there};
use glint_win::shell::device::is_on_device;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Task, WeakEntity};
use std::cell::LazyCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Slow work shows its toast after this long, so that quick operations finish before it appears.
const BUSY_AFTER: Duration = Duration::from_millis(500);

impl Explorer {
    /// Slow work starts. Its toast shows if it is still running half a second from now. Pair with
    /// [`Explorer::end_busy`].
    pub(super) fn begin_busy(&mut self, what: Working, cx: &mut Context<Self>) -> u64 {
        let id = self.next_busy();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(BUSY_AFTER).await;
            this.update(cx, |this, cx| this.show_busy(id, cx)).ok();
        });
        let work = BusyWork {
            what: Some(what),
            shown: false,
            _timer: Some(timer),
        };
        self.ops.busy.insert(id, work);
        id
    }

    /// Slow work starts that is seen elsewhere: it has no toast. Pair with [`Explorer::end_busy`].
    pub(super) fn begin_quietly(&mut self) -> u64 {
        let id = self.next_busy();
        let work = BusyWork {
            what: None,
            shown: false,
            _timer: None,
        };
        self.ops.busy.insert(id, work);
        id
    }

    fn next_busy(&mut self) -> u64 {
        self.ops.busy_seq += 1;
        self.ops.busy_seq
    }

    fn show_busy(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(work) = self.ops.busy.get_mut(&id)
            && let Some(what) = work.what.clone()
        {
            work.shown = true;
            cx.emit(ExplorerEvent::Busy(BusyEvent::Shown { id, what }));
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

    /// Nothing is running: no operation, no archive work, and no job of the copy queue, whose bar the taskbar button has then
    /// (it is cleared once this is so).
    pub(super) fn is_idle(&self) -> bool {
        self.busy_count() == 0 && self.ops.queue_seen.values().all(|finished| *finished)
    }
}

/// Runs `op` as slow work: its toast, and a copy or move into the queue where Settings say so. Gives what [`run_op`] does.
/// A move to the Recycle Bin that is to be asked about is asked about first ([`may_recycle`]).
///
/// # Errors
///
/// Why the file engine failed, as [`run_op`] gives it.
pub(super) async fn run_op_busy(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    mut op: FileOp,
    what: Working,
) -> Result<Option<Performed>, FileOpError> {
    if !may_recycle(this, cx, &mut op).await {
        return Ok(Some(Performed::default()));
    }
    let id = this.update(cx, |this, cx| this.begin_busy(what, cx)).ok();
    let result = run_op(this, cx, op).await;
    if let Some(id) = id {
        this.update(cx, |this, cx| this.end_busy(id, cx)).ok();
    }
    result
}

/// Whether `op` may go on: asks first when it is a move to the Recycle Bin that is to be asked about
/// ([`Ask::Recycle`]), and Windows then doesn't. Its own question comes only where the Recycle Bin's properties turn it
/// on, and they are off in a new Windows. Where there is no bin, Windows always asks, about deleting for good.
pub(super) async fn may_recycle(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, op: &mut FileOp) -> bool {
    let FileOp::Delete {
        paths,
        how: Deleting::ToRecycleBin,
        confirm: confirm @ Confirmation::Ask,
    } = op
    else {
        return true;
    };
    let Some(first) = paths.first() else {
        return true;
    };
    let (name, count) = (base_name(&into_text(first)).to_owned(), paths.len());
    let going = paths.clone();
    // Telling what a drive is can wait for the drive.
    let no_bin = cx.background_spawn(async move { going.iter().all(|path| has_no_bin(&into_text(path))) });
    if no_bin.await {
        return true;
    }
    let (yes, heard) = Yes::new();
    let question = Ask::Recycle(RecycleAsk { name, count, yes });
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Ask(question))).ok();
    *confirm = Confirmation::Skip;
    heard.recv().await.is_ok()
}

/// Whether the copy queue copies or moves `sources` into `dest`. With one of them in `dest` already it is for Windows, which
/// names a copy "… - Copy" and leaves a move alone: the queue would ask about every name, each taken by the item itself.
/// What is on a phone, or goes to one, only Windows can reach.
pub(super) fn queues(sources: &[PathBuf], dest: &Path) -> bool {
    !is_on_device(dest)
        && !sources
            .iter()
            .any(|source| in_folder(source, dest) || is_on_device(source))
}

/// The copy or move of `op`, if the copy queue does it ([`queues`]).
fn for_queue(op: &FileOp) -> Option<(JobKind, Vec<PathBuf>, PathBuf)> {
    let (kind, sources, dest) = match op {
        FileOp::Copy { sources, dest } => (JobKind::Copy, sources, dest),
        FileOp::Move { sources, dest } => (JobKind::Move, sources, dest),
        _ => return None,
    };
    queues(sources, dest).then(|| (kind, sources.clone(), dest.clone()))
}

/// What the person is told of the items whose marks didn't come along and stay where they were, with why for the
/// first or for them all when they share it. None when every item's marks came along.
pub(super) fn marks_left(uncarried: &[Uncarried]) -> Option<String> {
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
/// dialogs: a folder that needs an administrator's rights gets Windows' prompt for them. Gives what was done, which can
/// still be undone when the person cancelled the rest in one of Windows' dialogs; `None` when the queue has it, so that
/// nothing is there yet.
///
/// A copy that fails partway still offers Undo for what it copied, then gives its error.
///
/// # Errors
///
/// Why Windows' file engine failed.
pub(super) async fn run_op(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    op: FileOp,
) -> Result<Option<Performed>, FileOpError> {
    let Ok((source, prefs)) = this.update(cx, |this, cx| (this.source.clone(), Prefs::read(cx))) else {
        return Ok(Some(Performed::default()));
    };
    if prefs.copy_queue
        && let Some((kind, sources, dest)) = for_queue(&op)
        // What came out of an archive goes once this returns, and the queue would still be at it.
        && !sources.iter().any(|path| source.is_staged(path))
        && super::queue::queue_take(this, cx, kind, sources, dest).await.is_ok()
    {
        return Ok(None);
    }
    let performed = match source.file_op(op.clone(), prefs.mover).await {
        Ok(performed) => performed,
        Err(error) => {
            // What was copied before the failure is still said, and can be undone.
            let performed = done_before(&error);
            this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
            return Err(error);
        }
    };
    this.update(cx, |this, cx| this.after_file_op(&op, &performed, cx)).ok();
    Ok(Some(performed))
}

/// Tells which of `sources` went to `dest` in a folder among them, of those that nothing is told of. One that was in `dest`
/// already takes nothing along, nor does `dest` itself or a folder it is in.
pub(super) fn gone_along(sources: &[PathBuf], dest: &Path) -> impl Fn(&Path) -> bool {
    let going = LazyCell::new(move || {
        let going = sources.iter().filter(|source| droppable(source, dest));
        going.map(PathBuf::as_path).collect::<HashSet<_>>()
    });
    move |source| source.ancestors().skip(1).any(|folder| going.contains(folder))
}

/// Where `sources` are in `dest` once a copy or a move has `done` what it could. Windows gives another name to a copy beside
/// its original, and of a folder that went into one of its name it tells only what went in. An item of `dest` itself that
/// wasn't copied is left out: at its name there is the original. So is one that went in its folder.
pub(super) fn placed(done: &Performed, sources: &[PathBuf], dest: &Path) -> Vec<PathBuf> {
    let went: HashMap<&Path, &Path> = done.went().into_iter().collect();
    let along = gone_along(sources, dest);
    let there = |from: &PathBuf| match went.get(from.as_path()) {
        Some(to) => Some(to.to_path_buf()),
        None if in_folder(from, dest) || along(from) => None,
        None => Some(child_path(dest, name_there(from).unwrap_or_default())),
    };
    sources.iter().filter_map(there).collect()
}

/// What a file operation did before it stopped partway, as far as its error says so: shown and undone as what a
/// cancelled one did.
pub(super) fn done_before(error: &FileOpError) -> Performed {
    let done = match error {
        FileOpError::Shell(glint_core::shell::Error::Incomplete { done, .. }) => done.as_slice(),
        _ => &[],
    };
    Performed {
        completed: false,
        cancelled: false,
        items: done
            .iter()
            .map(|item| ItemResult {
                from: item.from.clone(),
                to: item.to.clone(),
            })
            .collect(),
        uncarried: Vec::new(),
    }
}

/// What takes back what `op` did, as `performed` tells. For an operation of an undo, that does the step again. `None`
/// when nothing was done, or nothing can bring it back.
pub(super) fn takes_back(op: &FileOp, performed: &Performed) -> Option<UndoAction> {
    let went = performed.went();
    let &(first_from, first_to) = went.first()?;
    // A phone has no Recycle Bin for a copy, and what is moved from it or to it is a copy there, with the original gone.
    let is_final = match op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => went.iter().any(|(_, to)| is_on_device(to)),
        FileOp::Move { .. } => went.iter().any(|(from, to)| is_on_device(from) || is_on_device(to)),
        _ => false,
    };
    if is_final {
        return None;
    }
    // Taking back a copy recycles it rather than deleting it for good.
    let recycle = |went: &[Went<'_>]| UndoAction::Recycle(went.iter().map(|(_, to)| to.to_path_buf()).collect());
    let back = |went: &[Went<'_>]| -> Vec<MoveItem> {
        went.iter()
            .filter_map(|(from, to)| MoveItem::back(from, to.to_path_buf()))
            .collect()
    };
    Some(match op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => recycle(&went),
        FileOp::Move { .. } | FileOp::MoveBack { .. } => {
            // The last one first: what came into a folder after that had moved leaves it before the folder goes back.
            let mut again = back(&went);
            again.reverse();
            UndoAction::MoveBack(again)
        }
        FileOp::Rename { .. } => UndoAction::renamed(first_from, first_to),
        FileOp::Delete { .. } => UndoAction::Restore(back(&went)),
        FileOp::Restore { items, .. } => {
            let (restored, replaced) = restored_and_replaced(items, &went);
            if replaced.is_empty() {
                recycle(&restored)
            } else if restored.is_empty() {
                // It ended before anything came back.
                UndoAction::Restore(back(&replaced))
            } else {
                UndoAction::Sequence(vec![UndoAction::Restore(back(&replaced)), recycle(&restored)])
            }
        }
        FileOp::Purge { .. } => return None,
    })
}

/// What a restore of the items `asked` did, in two: those of them that came back, and what had the name of one, which
/// went to the Recycle Bin for it.
fn restored_and_replaced<'a>(asked: &[MoveItem], went: &[Went<'a>]) -> (Vec<Went<'a>>, Vec<Went<'a>>) {
    let asked: HashSet<&Path> = asked.iter().map(|item| item.path.as_path()).collect();
    went.iter().partition(|(from, _)| asked.contains(from))
}

/// What is said of a copy or a move of `sources` to `dest` that was cancelled once some of it was done.
fn stopped(kind: JobKind, sources: &[PathBuf], dest: &Path, undo: Option<UndoId>) -> OpNotice {
    OpNotice::Stopped {
        kind,
        count: sources.len(),
        dest: dest.to_path_buf(),
        undo,
    }
}

impl Explorer {
    /// Runs a copy, move, rename, delete, restore, purge or Sync through Windows' file engine (Settings can send copies
    /// and moves through the copy queue; Undo is offered for what was done). Resolves `Ok(false)` if the person
    /// cancelled in one of Windows' dialogs. No toast of its own: the operations below wrap it in one.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn file_op(op: FileOp, cx: &mut Context<Self>) -> Task<Result<bool, FileOpError>> {
        cx.spawn(async move |this, cx| {
            let done = run_op(&this, cx, op).await?;
            Ok(done.is_none_or(|done| done.completed))
        })
    }

    /// What was done is remembered for Undo and said with an Undo button, and what is in the Recycle Bin may have
    /// changed.
    pub(super) fn after_file_op(&mut self, op: &FileOp, performed: &Performed, cx: &mut Context<Self>) {
        let went = performed.went();
        let count = went.len();
        if let Some(&(first_from, first_to)) = went.first() {
            match (op, takes_back(op, performed)) {
                (FileOp::Copy { sources, dest }, back) => {
                    let undo = back.map(|back| self.remember_undo(UndoWhat::Copy(count), back, cx));
                    // A folder is there as soon as the first item in it is, so one that was cancelled isn't said to be copied.
                    let notice = if performed.cancelled {
                        stopped(JobKind::Copy, sources, dest, undo)
                    } else {
                        let dest = dest.clone();
                        OpNotice::Copied { count, dest, undo }
                    };
                    cx.emit(ExplorerEvent::Operation(notice));
                }
                // Sync's copies land in subfolders, out of sight: it says so.
                (
                    FileOp::CopyInto {
                        by: CopyingInto::Sync, ..
                    },
                    Some(back),
                ) => {
                    let undo = self.remember_undo(UndoWhat::Sync(count), back, cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Synced { count, undo }));
                }
                (
                    FileOp::CopyInto {
                        by: CopyingInto::Paste, ..
                    },
                    back,
                ) => {
                    let undo = back.map(|back| self.remember_undo(UndoWhat::Copy(count), back, cx));
                    cx.emit(ExplorerEvent::Operation(OpNotice::CopiedIntoEach { count, undo }));
                }
                (FileOp::Move { sources, dest }, back) => {
                    if back.is_none() {
                        self.take_along(&went.iter().copied().collect(), cx);
                    }
                    if performed.cancelled {
                        let undo = back.map(|back| self.remember_undo(UndoWhat::Move(count), back, cx));
                        let notice = stopped(JobKind::Move, sources, dest, undo);
                        cx.emit(ExplorerEvent::Operation(notice));
                    } else {
                        self.remember_moved(count, dest, back, cx);
                    }
                }
                (FileOp::Rename { .. }, _) => self.remember_renamed(first_from, first_to, cx),
                (FileOp::Delete { .. }, Some(back)) => {
                    let undo = self.remember_undo(UndoWhat::Delete(count), back, cx);
                    cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count, undo }));
                }
                // What had the name of an item went to the Recycle Bin for it: the same Ctrl+Z brings it back.
                (FileOp::Restore { items, .. }, Some(back)) => match restored_and_replaced(items, &went).0.len() {
                    0 => {
                        let undo = self.remember_undo(UndoWhat::Delete(count), back, cx);
                        cx.emit(ExplorerEvent::Operation(OpNotice::Recycled { count, undo }));
                    }
                    count => {
                        let undo = self.remember_undo(UndoWhat::Restore(count), back, cx);
                        cx.emit(ExplorerEvent::Operation(OpNotice::Restored { count, undo }));
                    }
                },
                // Undo's own step is told where it runs, and deleting for good has nothing to take back.
                _ => {}
            }
        }
        self.follow(op, performed, cx);
        // What's in the Recycle Bin changed.
        if matches!(
            op,
            FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. }
        ) {
            self.reload_recycle_bins(cx);
        }
        Self::tell_marks_left(performed, cx);
    }

    /// Says whose marks didn't come along, and why, when any didn't.
    pub(super) fn tell_marks_left(performed: &Performed, cx: &mut Context<Self>) {
        if let Some(said) = marks_left(&performed.uncarried) {
            cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
        }
    }

    /// Remembers for Undo that `count` items moved into `dest`, and what takes that back, if anything does, and says so with
    /// an Undo button.
    pub(super) fn remember_moved(
        &mut self,
        count: usize,
        dest: &Path,
        action: Option<UndoAction>,
        cx: &mut Context<Self>,
    ) {
        let undo = action.map(|action| self.remember_undo(UndoWhat::Move(count), action, cx));
        cx.emit(ExplorerEvent::Operation(OpNotice::Moved {
            count,
            dest: dest.to_path_buf(),
            undo,
        }));
    }

    /// Remembers for Undo that the item at `from` has another name now, at `to`, and says so with an Undo button.
    pub(super) fn remember_renamed(&mut self, from: &Path, to: &Path, cx: &mut Context<Self>) {
        let what = UndoWhat::Rename(base_name(&into_text(to)).to_owned());
        let undo = self.remember_undo(what, UndoAction::renamed(from, to), cx);
        let to = to.to_path_buf();
        cx.emit(ExplorerEvent::Operation(OpNotice::Renamed { to, undo }));
    }

    /// Opens `folder` again in `tab` without a trip through history or a loading state, selecting `select` after an
    /// operation that `began` then, unless the person went on to another item since.
    pub(super) fn show_in(
        &mut self,
        tab: TabId,
        folder: Location,
        select: Option<Vec<PathBuf>>,
        began: Instant,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        self.navigate_task(
            folder,
            NavOptions {
                select,
                since: Some(began),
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

    /// [`Explorer::show_in`] for `dest` when `tab` shows it ([`Explorer::shows`]); `None` when it doesn't, or is on the way
    /// to another folder. With nothing to `select`, what is selected stays.
    pub(super) fn show_again(
        &mut self,
        tab: TabId,
        dest: &Path,
        select: Vec<PathBuf>,
        began: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let stays = self.tabs.get(&tab).is_some_and(|tab| !tab.loading) && self.shows(tab, dest);
        let select = (!select.is_empty()).then_some(select);
        stays.then(|| self.show_in(tab, Location::from_path(dest), select, began, cx))
    }

    /// The folder open in the other pane, when there is one to copy or move into: an archive is one only if files can be
    /// added to it ([`Explorer::takes_files`]), and a folder Windows keeps closed isn't, nor a server's list of shares or a
    /// phone's of its storages, nor the Recycle Bin.
    #[must_use]
    pub fn other_pane_folder(&self) -> Option<(TabId, PathBuf)> {
        let other = self.other_pane(self.active_pane)?;
        let tab = self.pane_tab(other)?;
        let folder = tab.location.to_path_buf();
        let can_take = tab.ready && tab.shows_a_folder() && !tab.is_closed() && self.takes_files(&folder);
        can_take.then_some((tab.id, folder))
    }

    /// Dual-pane view: copies (or moves) items (the selection by default) to the folder open in the other pane, through
    /// Windows' file engine, or adds them to the archive open there. Items in an archive are extracted first
    /// ([`ArchiveJob::CopyTo`]).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn copy_to_other_pane(
        &mut self,
        kind: JobKind,
        paths: Option<Vec<PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab_id = self.active_tab_id();
        let paths = paths.unwrap_or_else(|| self.selected_paths());
        let Some((target_tab, target)) = self.other_pane_folder() else {
            let other = self.other_pane(self.active_pane).and_then(|other| self.pane_tab(other));
            let why = match other {
                Some(other) if other.archive().is_some() => OtherPane::ReadOnly,
                Some(other) if other.is_closed() => OtherPane::Closed,
                Some(other) if other.find.is_none() && Self::kept_notice(other.keeper(), cx) => {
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
        if kind == JobKind::Move && Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        if self.recycle_bin_of(Some(tab_id)) {
            Self::recycled_notice(cx);
            return Task::ready(());
        }
        if self.archive_of(Some(tab_id)).is_some() {
            if kind == JobKind::Move {
                Self::read_only_notice(cx);
            } else if paths.iter().any(|path| in_folder(path, &target)) {
                cx.emit(ExplorerEvent::Operation(OpNotice::OtherPane(OtherPane::Same)));
            } else if !paths.is_empty() {
                cx.emit(ExplorerEvent::FromArchive(ArchiveJob::CopyTo {
                    // Paths inside an archive are text.
                    paths: paths.iter().map(into_text).collect(),
                    target_tab: Some(target_tab),
                    target,
                }));
            }
            return Task::ready(());
        }
        let dest = target.as_path();
        let (count, itself) = (paths.len(), paths.iter().find(|p| same_item(p, dest)).map(into_text));
        let sources: Vec<PathBuf> = paths
            .into_iter()
            .filter(|p| !in_folder(p, dest) && !same_item(p, dest))
            .collect();
        if sources.is_empty() {
            if let Some(itself) = itself {
                let what = Failing::CopyOrMove { kind, count };
                let message = glint_core::queue::Error::IntoItself(itself).to_string();
                cx.emit(ExplorerEvent::Operation(OpNotice::Failed { what, message }));
            } else if count > 0 {
                cx.emit(ExplorerEvent::Operation(OpNotice::OtherPane(OtherPane::Same)));
            }
            return Task::ready(());
        }
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind,
                sources,
                target_tab,
                target,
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
        cx.spawn(async move |this, cx| {
            let job = CopyInto {
                kind: JobKind::Copy,
                sources: staged,
                target_tab,
                target,
            };
            copy_into(&this, cx, job).await;
        })
    }

    /// Files dropped on a folder (from File Explorer, the desktop, another pane or tab): copied, moved or linked, as
    /// `action` says (and the drag's picture said), links made as [`Explorer::paste_as_links`] makes them. On the
    /// Recycle Bin they are recycled, whatever `action` is, and on a zip or a 7z, or a folder in one, they are added to it.
    /// Which folder is under the pointer, and the drag's picture, are the drag and drop part's.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn drop_files(paths: Vec<PathBuf>, dest: &Path, action: DropAction, cx: &mut Context<Self>) -> Task<()> {
        let dest = dest.to_path_buf();
        if is_bin(&dest) {
            let count = paths.len();
            let confirm = confirmation(Deleting::ToRecycleBin, cx);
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
        if action == DropAction::Fetch {
            return Self::fetch_dropped(dest, cx);
        }
        if !Location::from_path(&dest).in_archive_path() {
            return Self::drop_on_disk(sources, dest, action, cx);
        }
        cx.spawn(async move |this, cx| {
            let dropping = if let Some(into) = archive_at(&this, cx, &dest).await {
                let kind = match action {
                    DropAction::Move => JobKind::Move,
                    _ => JobKind::Copy,
                };
                let is_back = this.read_with(cx, |this, _| this.were_dragged_from(&sources, &dest));
                if is_back.is_ok_and(|is_back| !is_back) {
                    add_into(&this, cx, sources, into, kind).await;
                }
                return;
            } else {
                this.update(cx, |_, cx| Self::drop_on_disk(sources, dest, action, cx))
            };
            if let Ok(dropping) = dropping {
                dropping.await;
            }
        })
    }

    /// [`Explorer::drop_files`] on a folder that is in no archive.
    fn drop_on_disk(sources: Vec<PathBuf>, dest: PathBuf, action: DropAction, cx: &mut Context<Self>) -> Task<()> {
        let kind = match action {
            DropAction::Copy | DropAction::Fetch => JobKind::Copy,
            DropAction::Move => JobKind::Move,
            DropAction::Link => return Self::link_dropped(sources, dest, cx),
        };
        let (count, began) = (sources.len(), Instant::now());
        cx.spawn(async move |this, cx| {
            let (op, working) = copy_or_move(kind, sources.clone(), dest.clone());
            match run_op_busy(&this, cx, op, working).await {
                Ok(done) => {
                    let Some(done) = done.filter(|done| done.completed) else {
                        return;
                    };
                    let select = placed(&done, &sources, &dest);
                    let shown = this
                        .update(cx, |this, cx| {
                            this.showing(&dest)
                                .and_then(|tab| this.show_again(tab, &dest, select, began, cx))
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

    /// Moves or copies `paths`, items of the active tab, into the folder that somebody chose by its name, and stays where
    /// it is. What is in an archive is extracted for it, and only copied.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn send_to(&self, paths: Vec<PathBuf>, to: Destination, kind: JobKind, cx: &mut Context<Self>) -> Task<()> {
        let archived = self.archive_of(None).is_some();
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            let folder = match to {
                Destination::Folder(folder) => Ok(folder),
                Destination::Typed(text) => match source.resolve(&text).await {
                    Ok(Resolved::Folder(folder)) if folder.is_folder_path() && !folder.in_archive_path() => {
                        Ok(folder.to_path_buf())
                    }
                    Ok(_) => Err(crate::t!("“{path}” isn't a folder", path = text.trim()).to_string()),
                    Err(ResolveError::Cancelled) => return,
                    Err(error) => Err(error.to_string()),
                },
            };
            let sending = this.update(cx, |_, cx| match folder {
                Ok(target) if archived => {
                    let job = ArchiveJob::CopyTo {
                        // Paths inside an archive are text.
                        paths: paths.iter().map(into_text).collect(),
                        target_tab: None,
                        target,
                    };
                    Self::run_archive_job(job, cx)
                }
                Ok(target) => {
                    let action = match kind {
                        JobKind::Copy => DropAction::Copy,
                        JobKind::Move => DropAction::Move,
                    };
                    Self::drop_files(paths, &target, action, cx)
                }
                Err(message) => {
                    cx.emit(ExplorerEvent::Notice(Notice::Message(message)));
                    Task::ready(())
                }
            });
            if let Ok(sending) = sending {
                sending.await;
            }
        })
    }

    /// [`Explorer::drop_files`] with Alt or Ctrl+Shift: `sources` linked into `dest`, the links selected where a
    /// tab on screen shows it.
    fn link_dropped(sources: Vec<PathBuf>, dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        let began = Instant::now();
        cx.spawn(async move |this, cx| {
            let links = link_into(&this, cx, sources, &dest, |count| Failing::LinkItems { count }).await;
            if links.is_empty() {
                return;
            }
            let shown = this
                .update(cx, |this, cx| {
                    this.showing(&dest)
                        .and_then(|tab| this.show_again(tab, &dest, links, began, cx))
                })
                .ok()
                .flatten();
            if let Some(navigation) = shown {
                navigation.await;
            }
        })
    }

    /// [`Explorer::drop_files`] with files that have no path yet. They are written into a folder of Glint's own, and copied
    /// into `dest` from there like any others.
    fn fetch_dropped(dest: PathBuf, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            let Ok(staged) = fetching(&this, cx, Promise::Dropped).await else {
                return;
            };
            // The staged copies are named as text.
            let paths = staged.paths.iter().map(PathBuf::from).collect();
            let copying = this.update(cx, |this, cx| {
                let copying = Self::drop_files(paths, &dest, DropAction::Copy, cx);
                (this.source.clone(), copying)
            });
            if let Ok((source, copying)) = copying {
                copying.await;
                unstage(&*source, &staged.folder).await;
            }
        })
    }

    /// The tab on screen that shows the folder `dest` itself, where what a drop made there can be selected.
    pub(super) fn showing(&self, dest: &Path) -> Option<TabId> {
        self.visible_tabs()
            .into_iter()
            .find(|&id| self.tabs.get(&id).is_some_and(|t| !t.is_this_pc()) && self.shows(id, dest))
    }

    /// Moves to the Recycle Bin or deletes for good, as `how` says, then selects `next` like Explorer does. It is
    /// asked about first where Settings say so ([`Ask::Recycle`], or by Windows for good), and an item too big for the
    /// Recycle Bin is asked about ([`Ask::TooBig`]). Read-only places say so instead.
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
        if Self::kept_notice(keeper_of(&paths), cx) {
            return Task::ready(());
        }
        let count = paths.len();
        let op = FileOp::Delete {
            paths,
            how,
            confirm: confirmation(how, cx),
        };
        self.delete_shown(tab, count, op, next, cx)
    }

    /// Deletes `count` items, which `tab` shows, with `op`, then selects `next` like Explorer does.
    pub(super) fn delete_shown(
        &mut self,
        tab: TabId,
        count: usize,
        op: FileOp,
        next: Option<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        // What the tab shows now: a completion that lands after the person moved on isn't shown there.
        let seen = self.seen(tab);
        cx.spawn(async move |this, cx| {
            let done = run_op_busy(&this, cx, op, Working::Deleting(count)).await;
            match done {
                Ok(Some(done)) if done.completed => {
                    let reading = this.update(cx, |this, cx| {
                        this.after_delete(tab, seen.as_ref(), next.as_deref(), cx)
                    });
                    if let Ok(Some(reading)) = reading {
                        reading.await;
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    if let Err(error) = ask_too_big(&this, cx, error, Some(tab), next) {
                        notify_failed(&this, cx, Failing::Delete, error);
                    }
                }
            }
        })
    }

    /// All of it went, and [`Explorer::follow`] has taken it out of the lists: `next` is selected, unless the person
    /// picked another item meanwhile, and the folder is read again. A search's results aren't.
    fn after_delete(
        &mut self,
        tab: TabId,
        seen: Option<&Seen>,
        next: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Option<Task<()>> {
        // The person went to another folder (or is on the way to one) while Windows deleted.
        if !self.still_shows(tab, seen) {
            return None;
        }
        let t = self.tabs.get(&tab)?;
        let searched = t.find.is_some();
        // One that the filter hides may be selected still, and the next command would work on it.
        if let Some(next) = next.filter(|_| t.selected_paths().is_empty()) {
            let next = self.selection_at(tab, next);
            self.replace_selection(tab, next, cx);
        }
        (!searched).then(|| self.reload(Some(tab), cx))
    }
}

/// What [`copy_into`] does.
pub(super) struct CopyInto {
    /// Copy or move.
    pub kind: JobKind,
    pub sources: Vec<PathBuf>,
    /// The tab that shows `target`.
    pub target_tab: TabId,
    pub target: PathBuf,
}

/// Copies or moves the items of `job` into its target, and selects them in its target tab while that still shows it. What
/// was done, `None` when it failed, the queue has it or the target is in an archive. The common half of
/// [`Explorer::copy_to_other_pane`] and [`Explorer::copy_staged`].
pub(super) async fn copy_into(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, job: CopyInto) -> Option<Performed> {
    let CopyInto {
        kind,
        sources,
        target_tab,
        target,
    } = job;
    if let Some(into) = archive_at(this, cx, &target).await {
        add_into(this, cx, sources, into, kind).await;
        return None;
    }
    let (count, began) = (sources.len(), Instant::now());
    let (op, working) = copy_or_move(kind, sources.clone(), target.clone());
    match run_op_busy(this, cx, op, working).await {
        Ok(Some(done)) if done.completed => {
            let select = placed(&done, &sources, &target);
            let navigation = this.update(cx, |this, cx| this.show_again(target_tab, &target, select, began, cx));
            if let Ok(Some(navigation)) = navigation {
                navigation.await;
            }
            Some(done)
        }
        Ok(done) => done,
        Err(error) => {
            notify_failed(this, cx, Failing::CopyOrMove { kind, count }, error);
            None
        }
    }
}

/// Whether deleting items as `how` says is asked about first, as Settings say.
pub(super) fn confirmation(how: Deleting, cx: &App) -> Confirmation {
    let asks = Prefs::one(cx, |s| match how {
        Deleting::ToRecycleBin | Deleting::ToRecycleBinAlone => s.file_ops.confirm_delete,
        Deleting::ForGood => s.for_good.confirm,
    });
    if asks { Confirmation::Ask } else { Confirmation::Skip }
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
/// `dest` nor a folder above it, and `dest` is no list that somebody else keeps ([`Keeper`]).
#[must_use]
pub fn droppable(path: &Path, dest: &Path) -> bool {
    !spelled_in(path, dest)
        && listed_by(dest).is_none()
        && !in_folder(path, dest)
        && !dest.ancestors().any(|above| same_item(above, path))
}

/// Whether `path` is right in `folder`, told by how both are spelled alone. Items dragged over the folder they come from
/// all are, and each of them is asked at every move of the pointer: [`in_folder`], which takes the paths apart, is slower.
fn spelled_in(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (
        path.as_os_str().as_encoded_bytes(),
        folder.as_os_str().as_encoded_bytes(),
    );
    let name = path
        .strip_prefix(folder.strip_suffix(b"\\").unwrap_or(folder))
        .and_then(|rest| rest.strip_prefix(b"\\"));
    name.is_some_and(|name| !name.is_empty() && !name.iter().any(|unit| matches!(unit, b'\\' | b'/')))
}

/// The keeper of one of `paths`, who alone renames, moves and deletes it.
pub(super) fn keeper_of(paths: &[impl AsRef<Path>]) -> Option<Keeper<'_>> {
    paths
        .iter()
        .find_map(|path| path.as_ref().to_str().and_then(Keeper::of_item))
}

/// The keeper whose list `folder` is (`\\nas`), who alone adds to it.
pub(super) fn listed_by(folder: &Path) -> Option<Keeper<'_>> {
    folder.to_str().and_then(Keeper::of_list)
}

/// Whether `dest` is the Recycle Bin, which takes every drop as a move. Glint's places are named by text.
pub fn is_bin(dest: &Path) -> bool {
    dest.to_str().is_some_and(is_recycle_bin)
}

/// Whether `path` is an item right in `folder`.
pub(super) fn in_folder(path: &Path, folder: &Path) -> bool {
    path.parent().is_some_and(|parent| same_item(parent, folder))
}

/// Asks whether the items that were too big for the Recycle Bin go for good ([`Ask::TooBig`]), when that is why an
/// operation failed. Yes deletes them and selects `next` in `tab`, or in the active one.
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
) -> Result<(), FileOpError> {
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
            paths,
            next,
        })));
    })
    .ok();
    Ok(())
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
