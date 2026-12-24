//! The copy queue's side of the explorer.
//!
//! Adding a job asks glint-core's queue (`queue_add`). Core tells how every job goes with its copy-queue event
//! (all jobs); this part watches it only for the moment a job finishes: Undo is offered for what it made, what
//! didn't go is said, and the folders it touched are read again. The queue's panel (progress,
//! Pause, Resume, Cancel, the conflict question) and the taskbar progress are the copy queue view's.

use super::errors::QueueError;
use super::model::{Explorer, Prefs};
use super::ops::in_folder;
use super::ops_types::{JobKind, MoveItem, OpNotice};
use super::types::ExplorerEvent;
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::queue::{Failure, FailureKind, JobState, JobView, Made};
use glint_model::location::Location;
use gpui_kit::{AsyncApp, Context, WeakEntity};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Adds a copy or move to the queue and says the panel should show. A caller takes away what the job is for (the
/// basket's items, a cut on the clipboard) only once the queue has taken it. With the window gone there is nothing to
/// do it for: nothing is queued, and that is no error.
///
/// # Errors
///
/// Why the queue won't take the job (a folder this account may not change, a folder into itself…). Nothing is said:
/// the caller says it, or lets Windows do the job instead.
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

impl Explorer {
    /// Core's copy-queue event: every job as it is now. What a move took elsewhere is followed at once, and a job that went
    /// from running to finished is handled.
    pub(super) fn on_queue_event(&mut self, jobs: &[JobView], cx: &mut Context<Self>) {
        // The jobs as last told: only a job seen running before counts as newly finished (one first told as
        // finished, such as a list that was cleared and came back, isn't new).
        let before = std::mem::take(&mut self.ops.queue_seen);
        let mut newly_finished = Vec::new();
        for job in jobs {
            // Not what was made: a folder that a file couldn't leave is still there, and whoever is in it stays.
            if !job.went.is_empty() {
                if job.kind == JobKind::Move {
                    // Before the basket goes along: it is done with what went.
                    self.basket_moved(job.went.iter().map(|m| m.from.as_str()), cx);
                }
                self.take_along(&job.went.iter().map(|m| (&m.from, &m.to)).collect(), cx);
            }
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

    /// A queued copy or move finished: Undo offered as for Windows' own, what didn't go said, what a move took out of
    /// the lists, and the folder it went into read again.
    fn job_finished(&mut self, job: &JobView, cx: &mut Context<Self>) {
        let moving = job.kind == JobKind::Move;
        let count = job.made.len();
        if count > 0 {
            // The queue reports its jobs' paths as text.
            let dest = PathBuf::from(&job.dest);
            let total = job.sources.len();
            // Of a move that was stopped, what is made are the items that went, whatever it has counted.
            let (kind, done) = if moving && job.state == JobState::Cancelled {
                (JobKind::Move, count)
            } else {
                job.outcome()
            };
            // A move that nothing went of has copied, if anything.
            let undo = if kind == JobKind::Move && done > 0 {
                let back = |m: &Made| MoveItem::back(Path::new(&m.from), PathBuf::from(&m.to));
                // The last one first: what came into a folder after that had moved leaves it before the folder goes back.
                let items = job.made.iter().rev().filter_map(back).collect();
                self.push_undo(UndoWhat::Move(done), UndoAction::MoveBack(items), cx)
            } else {
                let made = job.made.iter().map(|m| PathBuf::from(&m.to)).collect();
                self.remember_undo(UndoWhat::Copy(count), UndoAction::Recycle(made), cx)
            };
            // The whole folder is what was made of one that was stopped half way, or of whose files none could be copied: it
            // isn't said to be copied.
            let notice = match (job.state, kind) {
                (JobState::Cancelled, JobKind::Copy) => Some(OpNotice::CopyStopped {
                    count: total,
                    dest,
                    undo,
                }),
                (_, JobKind::Move) if done == total => Some(OpNotice::Moved {
                    count: done,
                    dest,
                    undo,
                }),
                (_, JobKind::Copy) if done == total => Some(OpNotice::Copied {
                    count: done,
                    dest,
                    undo,
                }),
                // What failed is said below.
                _ if done == 0 => None,
                _ => Some(OpNotice::Partly {
                    did: (kind, done),
                    of: total,
                    dest,
                    undo,
                }),
            };
            if let Some(notice) = notice {
                cx.emit(ExplorerEvent::Operation(notice));
            }
        }
        if !job.errors.is_empty() {
            // The items that didn't go come first: the notice is titled by them when there are any.
            let mut failures: Vec<&Failure> = job.errors.iter().collect();
            failures.sort_by_key(|failure| failure.kind != FailureKind::NotDone);
            let detail = failures
                .iter()
                .take(3)
                .map(|e| match job.failed_item(e) {
                    // For translators: an item a copy or move left out, then why, in Windows' words or Glint's: "a.jpg:
                    // Access is denied".
                    Some(name) => crate::t!("{name}: {reason}", name = name, reason = &e.error),
                    None => e.error.clone().into(),
                })
                .collect::<Vec<_>>()
                .join("\n");
            cx.emit(ExplorerEvent::Operation(OpNotice::QueueErrors {
                kind: job.kind,
                not_done: job.failures(FailureKind::NotDone),
                marks_left: job.failures(FailureKind::MarksLeft),
                detail,
            }));
        }
        // It doesn't say what it skipped, so what a move was given is looked for where it was.
        if moving {
            self.drop_missing(job.sources.iter().map(Path::new).collect(), cx);
        }
        // The queue names its folders as text.
        let (dest, folder) = (Location::parse(&job.dest), Path::new(&job.dest));
        for id in self.visible_tabs() {
            let shown = self.tabs.get(&id);
            let Some(shown) = shown.filter(|tab| tab.find.is_none() && tab.location.same(&dest)) else {
                continue;
            };
            // What arrived is selected as after any copy, but not in place of what the person selected meanwhile. Of a folder
            // that is told of by its parts, it is the folder.
            let taken = !shown.selection.is_empty() || shown.renaming.is_some();
            let here = |made: &Made| {
                let mut places = Path::new(&made.to).ancestors();
                places.find(|place| in_folder(place, folder)).map(Path::to_path_buf)
            };
            let mut made: Vec<PathBuf> = job.made.iter().filter_map(here).collect();
            made.dedup();
            let selected = (!taken && !made.is_empty()).then(|| self.show_again(id, folder, made, Instant::now(), cx));
            match selected.flatten() {
                Some(reading) => reading.detach(),
                None => self.reload(Some(id), cx).detach(),
            }
        }
        cx.emit(ExplorerEvent::ListAgain);
    }
}

#[cfg(test)]
mod tests {
    use super::super::NavOptions;
    use super::super::fake::{explorer_on_disk, file, folder};
    use super::*;
    use crate::testing;
    use glint_model::i18n::{Language, speaking};
    use gpui_kit::TestAppContext;

    /// Bug: a folder of 10,000 files, stopped after 200, was said to be copied.
    #[gpui_kit::test]
    fn a_copy_that_was_stopped_is_not_said_to_be_done(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let job = JobView {
            id: 1,
            kind: JobKind::Copy,
            sources: ["C:\\a\\sub".to_owned()].into(),
            dest: "C:\\b".into(),
            state: JobState::Cancelled,
            made: vec![Made {
                from: "C:\\a\\sub".into(),
                to: "C:\\b\\sub".into(),
            }],
            ..JobView::default()
        };
        explorer.update(cx, |e, cx| e.job_finished(&job, cx));
        let events = events.borrow();
        let said = events.iter().find_map(|event| match event {
            ExplorerEvent::Operation(notice) => Some(notice),
            _ => None,
        });
        assert!(
            matches!(said, Some(OpNotice::CopyStopped { count: 1, dest, .. }) if dest == "C:\\b"),
            "{said:?}"
        );
    }

    /// Bug: of a move that was stopped at a question, after two of its three items had gone, "Stopped copying 3 items" was
    /// said, as if all of them were still where they had been.
    #[gpui_kit::test]
    fn a_move_that_was_stopped_says_what_had_gone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        // One that was stopped while it planned has counted nothing.
        for left_out in [1, 0] {
            let (explorer, _disk, events) = explorer_on_disk(cx);
            let made = |name: &str| Made {
                from: format!("C:\\a\\{name}"),
                to: format!("C:\\b\\{name}"),
            };
            let job = JobView {
                id: 1,
                kind: JobKind::Move,
                sources: ["one.txt", "sub", "taken.txt"]
                    .map(|name| format!("C:\\a\\{name}"))
                    .into(),
                dest: "C:\\b".into(),
                state: JobState::Cancelled,
                left_out,
                made: vec![made("one.txt"), made("sub")],
                ..JobView::default()
            };
            explorer.update(cx, |e, cx| e.job_finished(&job, cx));
            let events = events.borrow();
            let said = events.iter().find_map(|event| match event {
                ExplorerEvent::Operation(notice) => Some(notice),
                _ => None,
            });
            let did = (JobKind::Move, 2);
            assert!(
                matches!(said, Some(OpNotice::Partly { did: went, of: 3, .. }) if *went == did),
                "{said:?}"
            );
            let undo = explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
            assert_eq!(undo, Some(UndoWhat::Move(2)));
        }
    }

    /// Bug: of a folder whose one file was in use, and which was made all the same, "Copied 1 item" was said.
    #[gpui_kit::test]
    fn what_was_left_out_is_not_said_to_be_copied(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let made = |name: &str| Made {
            from: format!("C:\\a\\{name}"),
            to: format!("C:\\b\\{name}"),
        };
        let mut job = JobView {
            id: 1,
            kind: JobKind::Copy,
            sources: ["C:\\a\\sub".to_owned(), "C:\\a\\one.txt".to_owned()].into(),
            dest: "C:\\b".into(),
            state: JobState::Done,
            left_out: 1,
            made: vec![made("sub"), made("one.txt")],
            ..JobView::default()
        };
        let mut said = |job: &JobView| {
            events.borrow_mut().clear();
            explorer.update(cx, |e, cx| e.job_finished(job, cx));
            let said = events.borrow().iter().find_map(|event| match event {
                ExplorerEvent::Operation(notice) => Some(notice.clone()),
                _ => None,
            });
            (
                said,
                explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone())),
            )
        };
        let (notice, undo) = said(&job);
        assert!(
            matches!(
                notice,
                Some(OpNotice::Partly {
                    did: (JobKind::Copy, 1),
                    of: 2,
                    ..
                })
            ),
            "{notice:?}"
        );
        assert_eq!(undo, Some(UndoWhat::Copy(2)));

        // Nothing of either of them: only what was made for them is there to take back.
        (job.state, job.left_out) = (JobState::Failed, 2);
        assert_eq!(said(&job), (None, Some(UndoWhat::Copy(2))));

        // A move that took nothing away has made copies, and Undo takes those back.
        (job.state, job.left_out, job.stayed) = (JobState::Done, 0, 2);
        job.kind = JobKind::Move;
        let (notice, undo) = said(&job);
        assert!(matches!(notice, Some(OpNotice::Copied { count: 2, .. })), "{notice:?}");
        assert_eq!(undo, Some(UndoWhat::Copy(2)));
    }

    /// A folder that something stayed in is told of by what left it, and is one item all the same: in the notice, in Undo's
    /// step and in the list.
    #[gpui_kit::test]
    fn a_folder_that_a_move_took_in_part_is_one_item(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, disk, events) = explorer_on_disk(cx);
        disk.folder("C:\\b", vec![folder("C:\\b", "sub"), file("C:\\b", "one.txt", 1, 1)]);
        explorer.update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\b"), NavOptions::default(), cx);
        });
        cx.run_until_parked();
        let made = |name: &str| Made {
            from: format!("C:\\a\\{name}"),
            to: format!("C:\\b\\{name}"),
        };
        let finish = |cx: &mut TestAppContext, left_out: usize, names: &[&str]| {
            let job = JobView {
                id: 1,
                kind: JobKind::Move,
                sources: ["C:\\a\\sub".to_owned(), "C:\\a\\one.txt".to_owned()].into(),
                dest: "C:\\b".into(),
                state: JobState::Done,
                made: names.iter().map(|name| made(name)).collect(),
                left_out,
                ..JobView::default()
            };
            explorer.update(cx, |e, cx| {
                e.job_finished(&job, cx);
                let step = e.ops.undo.last().expect("there is something to take back");
                (step.what.clone(), step.action.clone())
            })
        };
        let parts = ["sub\\inner", "sub\\deep.txt", "one.txt"];
        let mut back = parts.map(|name| {
            let made = made(name);
            MoveItem::back(Path::new(&made.from), made.to.into()).expect("it has a folder")
        });
        back.reverse();
        assert_eq!(
            finish(cx, 0, &parts),
            (UndoWhat::Move(2), UndoAction::MoveBack(back.to_vec()))
        );
        cx.run_until_parked();
        let selected = explorer.read_with(cx, |e, _| e.selected_paths());
        assert_eq!(selected, ["C:\\b\\sub", "C:\\b\\one.txt"].map(PathBuf::from));
        // A folder was made, and nothing of either could be copied: that folder alone is Undo's.
        assert_eq!(
            finish(cx, 2, &["sub"]),
            (UndoWhat::Copy(1), UndoAction::Recycle(vec!["C:\\b\\sub".into()]))
        );
        let said = events.borrow();
        let moved = said.iter().find_map(|event| match event {
            ExplorerEvent::Operation(OpNotice::Moved { count, .. }) => Some(*count),
            _ => None,
        });
        assert_eq!(moved, Some(2));
    }

    /// What each item failed with is one sentence of the interface's language, so the language puts its own
    /// punctuation between the name and why. The two were joined with an English ": ".
    #[gpui_kit::test]
    fn what_an_item_failed_with_is_one_sentence_of_the_language(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (explorer, _disk, events) = explorer_on_disk(cx);
        let job = JobView {
            id: 1,
            kind: JobKind::Copy,
            sources: ["C:\\a\\one.txt".to_owned()].into(),
            dest: "C:\\b".into(),
            state: JobState::Done,
            errors: vec![Failure {
                path: "C:\\a\\one.txt".into(),
                kind: FailureKind::NotDone,
                error: "Access is denied".into(),
            }],
            ..JobView::default()
        };
        explorer.update(cx, |e, cx| speaking(Language::Pseudo, || e.job_finished(&job, cx)));
        let detail = events.borrow().iter().find_map(|event| match event {
            ExplorerEvent::Operation(OpNotice::QueueErrors { detail, .. }) => Some(detail.clone()),
            _ => None,
        });
        assert_eq!(detail.as_deref(), Some("[one.txt: Access is denied ·]"));
        // What is said of the folder that they go into is no item's.
        let no_room = Failure {
            path: "C:\\b".into(),
            kind: FailureKind::NotDone,
            error: "Not enough space there".into(),
        };
        assert_eq!(job.failed_item(&no_room), None);
        assert_eq!(job.failed_item(&job.errors[0]), Some("one.txt"));
    }
}
