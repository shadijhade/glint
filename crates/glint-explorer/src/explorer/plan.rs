//! A plan that a plugin made and the person agreed to. glint-core does its steps ([`Source::carry_out`]), and one Undo
//! takes back all that was done, also when it ended in the middle.
//!
//! [`Source::carry_out`]: super::Source::carry_out

use super::model::{Explorer, Prefs, mover};
use super::ops::marks_left;
use super::ops_types::MoveItem;
use super::types::{ExplorerEvent, Notice};
use super::undo_types::{BatchPair, UndoAction, UndoId, UndoWhat};
use glint_core::host::ipc::Channel;
use glint_core::plugins::{Carried, Change, Step};
use glint_core::shell::Done;
use gpui_kit::Context;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The steps of a plan that the person agreed to.
#[derive(Debug)]
pub struct Plan {
    /// The name of the plugin that made it.
    pub name: String,
    /// Each with its number in the plan.
    pub steps: Vec<(usize, Step)>,
    /// Keeps the steps that haven't been begun from being done.
    pub stop: Arc<AtomicBool>,
    /// Hears how many are done, on a thread of the core's.
    pub at: Channel<usize>,
}

/// What came of a [`Plan`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlanDone {
    /// The numbers of the steps that were done.
    pub done: Vec<usize>,
    /// The step of Undo that takes them back, when anything was done.
    pub undo: Option<UndoId>,
    /// What went wrong, if anything did.
    pub trouble: Option<String>,
}

impl Explorer {
    /// Does the steps of `plan`, and remembers how to take them back. That goes on when nobody waits any more for what
    /// this gives. `None` when the window has closed.
    pub fn carry_out(&mut self, plan: Plan, cx: &mut Context<Self>) -> impl Future<Output = Option<PlanDone>> + use<> {
        let Plan { name, steps, stop, at } = plan;
        // Whoever asked shows how far it is.
        let busy = self.begin_quietly();
        let carrying = self.source.carry_out(steps, Prefs::one(cx, mover), stop, at);
        let (tell, told) = async_channel::bounded(1);
        cx.spawn(async move |this, cx| {
            let carried = carrying.await;
            let done = this.update(cx, |this, cx| {
                this.end_busy(busy, cx);
                this.carried_out(name, carried, cx)
            });
            if let Ok(done) = done {
                // Nobody may wait for it.
                let _ = tell.send(done).await;
            }
        })
        .detach();
        async move { told.recv().await.ok() }
    }

    /// What was `carried` out for the plugin called `name` can be taken back, and is seen in the folders on screen.
    fn carried_out(&mut self, name: String, carried: Carried, cx: &mut Context<Self>) -> PlanDone {
        let count = carried.done.len();
        let actions: Vec<UndoAction> = carried.changes.into_iter().map(takes_back).collect();
        let action = UndoAction::Sequence(actions);
        let folders = action.renamed_folders();
        let undo =
            (!action.runs().is_empty()).then(|| self.remember_undo(UndoWhat::Plugin { name, count }, action, cx));
        if let Some(said) = marks_left(&carried.uncarried) {
            cx.emit(ExplorerEvent::Notice(Notice::Message(said)));
        }
        if undo.is_some() {
            self.reload(None, cx).detach();
            for folder in &folders {
                self.reload_folder(folder, cx);
            }
            self.reload_recycle_bins(cx);
        }
        PlanDone {
            done: carried.done,
            undo,
            trouble: carried.trouble,
        }
    }
}

/// What takes `change` back.
fn takes_back(change: Change) -> UndoAction {
    let back = |items: Vec<Done>| -> Vec<MoveItem> {
        let moved = items.into_iter().filter_map(|item| Some((item.from, item.to?)));
        moved.filter_map(|(from, to)| MoveItem::back(&from, to)).collect()
    };
    match change {
        Change::Made(folders) => UndoAction::RemoveFolders(folders),
        Change::Renamed(pairs) => {
            let pairs = pairs.into_iter().map(|pair| BatchPair {
                from: pair.from,
                to: pair.to,
            });
            UndoAction::RenameBatch(pairs.collect())
        }
        Change::Moved(items) => UndoAction::MoveBack(back(items)),
        Change::Copied(items) => {
            let copies: Vec<PathBuf> = items.into_iter().filter_map(|item| item.to).collect();
            UndoAction::Recycle(copies)
        }
        Change::Recycled(items) => UndoAction::Restore(back(items)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::explorer::undo_types::{FakeUndoRunner, UndoRun};
    use crate::explorer::{FileOp, explorer, init_with};
    use crate::testing;
    use glint_core::plugins::Deed;
    use gpui_kit::{Entity, TestAppContext};

    fn setup(cx: &mut TestAppContext) -> (FakeDisk, Entity<Explorer>) {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", Vec::new());
        let files = ["a.txt", "b.txt", "c.txt", "d.txt"].map(|name| file("C:\\in", name, 1, 1));
        disk.folder("C:\\in", files.to_vec());
        disk.folder("C:\\out", Vec::new());
        let source = disk.source();
        cx.update(|cx| init_with(cx, source));
        let explorer = cx.update(|cx| explorer(cx));
        (disk, explorer)
    }

    fn step(name: &str, what: Deed) -> Step {
        Step {
            path: format!("C:\\in\\{name}").into(),
            is_folder: false,
            what,
        }
    }

    fn plan(steps: Vec<Step>) -> Plan {
        Plan {
            name: "Sorts".into(),
            steps: steps.into_iter().enumerate().map(|(at, step)| (at + 1, step)).collect(),
            stop: Arc::default(),
            at: Channel::new(|_| Ok(())),
        }
    }

    #[gpui_kit::test]
    fn one_undo_takes_back_a_whole_plan(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer) = setup(cx);
        let steps = vec![
            step("a.txt", Deed::Recycle),
            step("b.txt", Deed::Rename("e.txt".into())),
            step("c.txt", Deed::Move("C:\\out".into())),
            step("d.txt", Deed::Copy("C:\\out".into())),
        ];
        let done = explorer.update(cx, |explorer, cx| explorer.carry_out(plan(steps), cx));
        assert_eq!(
            explorer.read_with(cx, |explorer, _| explorer.busy_count()),
            1,
            "an update waits for it"
        );
        let done = cx.foreground_executor().block_test(done).expect("the window is open");
        assert_eq!((done.done, done.trouble), (vec![1, 2, 3, 4], None));
        let next = explorer.read_with(cx, |explorer, _| {
            assert_eq!(explorer.busy_count(), 0);
            explorer.next_undo().map(|(id, what)| (id, what.clone()))
        });
        let what = UndoWhat::Plugin {
            name: "Sorts".into(),
            count: 4,
        };
        assert_eq!(next, done.undo.map(|id| (id, what)));
        let runner = cx.update(FakeUndoRunner::install);
        let before = disk.ops().len();
        let undo = explorer.update(cx, |explorer, cx| explorer.undo(done.undo, cx));
        cx.foreground_executor().block_test(undo);
        // The copy goes, the moved one comes back, then the one in the bin. The names go back by the other way.
        let ops = disk.ops().split_off(before);
        let [
            FileOp::Delete { paths, .. },
            FileOp::MoveBack { items: moved },
            FileOp::Restore { items: restored, .. },
        ] = &ops[..]
        else {
            panic!("{ops:?}");
        };
        assert_eq!(paths, &[PathBuf::from("C:\\out\\d.txt")]);
        assert_eq!((&moved[0].name, &restored[0].name), (&"c.txt".into(), &"a.txt".into()));
        let renamed = runner.renamed();
        assert_eq!(
            (&*renamed[0][0].from, &*renamed[0][0].to),
            ("C:\\in\\e.txt", "C:\\in\\b.txt")
        );
    }

    /// Nothing makes the folders of a plan again.
    #[gpui_kit::test]
    fn a_plan_that_was_taken_back_is_done_again_unless_it_made_folders(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer) = setup(cx);
        cx.update(FakeUndoRunner::install);
        let what = || UndoWhat::Plugin {
            name: "Sorts".into(),
            count: 1,
        };
        let steps = vec![step("a.txt", Deed::Recycle)];
        let done = explorer.update(cx, |explorer, cx| explorer.carry_out(plan(steps), cx));
        cx.foreground_executor().block_test(done).expect("the window is open");
        let there = || disk.names("C:\\in").contains(&"a.txt".to_string());
        assert!(!there());
        let undo = explorer.update(cx, |explorer, cx| explorer.undo(None, cx));
        cx.foreground_executor().block_test(undo);
        assert!(there());
        assert_eq!(
            explorer.read_with(cx, |explorer, _| explorer.next_redo().cloned()),
            Some(what())
        );
        let redo = explorer.update(cx, Explorer::redo);
        cx.foreground_executor().block_test(redo);
        assert!(!there());
        let made = UndoAction::Sequence(vec![UndoAction::RemoveFolders(vec!["C:\\new".into()])]);
        explorer.update(cx, |explorer, cx| explorer.remember_undo(what(), made, cx));
        let undo = explorer.update(cx, |explorer, cx| explorer.undo(None, cx));
        cx.foreground_executor().block_test(undo);
        assert_eq!(
            explorer.read_with(cx, |explorer, _| explorer.next_redo().cloned()),
            None
        );
    }

    /// Somebody closed the page of the plugin while its plan was carried out.
    #[gpui_kit::test]
    fn what_nobody_waits_for_can_be_taken_back_too(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer) = setup(cx);
        let gate = disk.hold_ops();
        let steps = vec![step("a.txt", Deed::Recycle)];
        drop(explorer.update(cx, |explorer, cx| explorer.carry_out(plan(steps), cx)));
        cx.run_until_parked();
        assert!(explorer.read_with(cx, |explorer, _| explorer.next_undo().is_none()));
        drop(gate);
        cx.run_until_parked();
        assert!(explorer.read_with(cx, |explorer, _| explorer.next_undo().is_some()));
    }

    #[gpui_kit::test]
    fn a_plan_that_did_nothing_leaves_nothing_to_undo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer) = setup(cx);
        disk.fail_next("Access is denied");
        let steps = vec![step("a.txt", Deed::Recycle), step("b.txt", Deed::Recycle)];
        let done = explorer.update(cx, |explorer, cx| explorer.carry_out(plan(steps), cx));
        let done = cx.foreground_executor().block_test(done).expect("the window is open");
        assert_eq!((done.done.len(), done.undo), (0, None));
        assert!(done.trouble.is_some_and(|why| why.contains("denied")));
        assert!(explorer.read_with(cx, |explorer, _| explorer.next_undo().is_none()));
    }

    #[test]
    fn made_folders_go_after_what_went_into_them() {
        let done = |from: &str, to: &str| Done {
            from: from.into(),
            to: Some(to.into()),
        };
        let changes = vec![
            Change::Made(vec!["C:\\new".into()]),
            Change::Moved(vec![done("C:\\in\\a.txt", "C:\\new\\a.txt")]),
        ];
        let action = UndoAction::Sequence(changes.into_iter().map(takes_back).collect());
        let runs = action.runs();
        assert!(matches!(
            &runs[..],
            [UndoRun::File(FileOp::MoveBack { .. }), UndoRun::RemoveFolders(_)]
        ));
    }
}
