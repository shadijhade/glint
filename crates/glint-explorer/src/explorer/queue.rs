//! The copy queue's side of the explorer.
//!
//! Adding a job asks glint-core's queue (`queue_add`). Core tells how every job goes with its copy-queue event
//! (all jobs); this part watches it only for the moment a job finishes: Undo is offered for what it made, what
//! didn't go is said, and the folders it touched are read again. The queue's panel (progress,
//! Pause, Resume, Cancel, the conflict question) and the taskbar progress are the copy queue view's.

use super::errors::QueueError;
use super::model::{Explorer, Prefs};
use super::ops::notify_failed;
use super::ops_types::{Failing, JobKind, MoveItem, OpNotice, UndoAction};
use super::types::{ExplorerEvent, TabId};
use glint_core::queue::JobView;
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::paths::base_name;
use gpui_kit::{AsyncApp, Context, WeakEntity};
use std::path::{Path, PathBuf};

/// Adds a copy or move to the queue and says the panel should show.
///
/// # Errors
///
/// Why the queue won't take the job (a folder this account may not change, a folder into itself…).
pub(super) async fn queue_take(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
) -> Result<(), QueueError> {
    let Ok((source, verify)) = this.update(cx, |this, cx| {
        (this.source.clone(), Prefs::one(cx, |s| s.file_ops.verify_copies))
    }) else {
        return Ok(());
    };
    source.queue_add(kind, sources, dest, verify).await?;
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::QueueOpened)).ok();
    Ok(())
}

/// A copy or move asked of the queue by name (Paste with the copy queue, the basket): added as [`queue_take`] adds
/// it, and a queue that won't take it is said.
pub(super) async fn queue_in(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
) {
    if let Err(error) = queue_take(this, cx, kind, sources, dest).await {
        notify_failed(this, cx, Failing::Queue(kind), error);
    }
}

impl Explorer {
    /// Core's copy-queue event: every job as it is now. A job that went from running to finished is handled.
    pub(super) fn on_queue_event(&mut self, jobs: &[JobView], cx: &mut Context<Self>) {
        // The jobs as last told: only a job seen running before counts as newly finished (one first told as
        // finished, such as a list that was cleared and came back, isn't new).
        let before = std::mem::take(&mut self.ops.queue_seen);
        let mut newly_finished = Vec::new();
        for job in jobs {
            let done = job.state.finished();
            self.ops.queue_seen.insert(job.id, done);
            if done && before.get(&job.id) == Some(&false) {
                newly_finished.push(job.clone());
            }
        }
        for job in newly_finished {
            self.job_finished(&job, cx);
        }
    }

    /// A queued copy or move finished: Undo offered as for Windows' own, what didn't go said, and the folders it
    /// touched read again.
    fn job_finished(&mut self, job: &JobView, cx: &mut Context<Self>) {
        let moving = job.kind == JobKind::Move;
        let count = job.made.len();
        if count > 0 {
            let what = plural(count, "item");
            // The queue reports its jobs' paths as text.
            let dest = PathBuf::from(&job.dest);
            if moving {
                let items = job
                    .made
                    .iter()
                    .filter_map(|m| MoveItem::back(Path::new(&m.from), PathBuf::from(&m.to)))
                    .collect();
                let undo = self.remember_undo(format!("move of {what}"), UndoAction::MoveBack(items), cx);
                cx.emit(ExplorerEvent::Operation(OpNotice::Moved { count, dest, undo }));
            } else {
                let made = job.made.iter().map(|m| PathBuf::from(&m.to)).collect();
                let undo = self.remember_undo(format!("copy of {what}"), UndoAction::Recycle(made), cx);
                cx.emit(ExplorerEvent::Operation(OpNotice::Copied {
                    count,
                    dest,
                    undo: Some(undo),
                }));
            }
        }
        if !job.errors.is_empty() {
            let detail = job
                .errors
                .iter()
                .take(3)
                .map(|e| format!("{}: {}", base_name(&e.path), e.error))
                .collect::<Vec<_>>()
                .join("\n");
            cx.emit(ExplorerEvent::Operation(OpNotice::QueueErrors {
                kind: job.kind,
                count: job.errors.len(),
                detail,
            }));
        }
        // The queue names its folders as text.
        let dest = Location::parse(&job.dest);
        let left: Vec<Location> = job.sources.iter().map(|s| Location::parse(s).parent()).collect();
        let touched: Vec<TabId> = self
            .visible_tabs()
            .into_iter()
            .filter(|id| {
                self.tabs.get(id).is_some_and(|t| {
                    t.find.is_none() && (t.location.same(&dest) || left.iter().any(|folder| t.location.same(folder)))
                })
            })
            .collect();
        for id in touched {
            self.reload(Some(id), cx).detach();
        }
    }
}
