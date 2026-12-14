//! What the explorer tests' harnesses share.

use super::FakeDisk;
use crate::explorer::find_types::SearchIndex;
use crate::explorer::model::Explorer;
use crate::explorer::ops_types::OpNotice;
use crate::explorer::types::{ExplorerEvent, FindRun, NavOptions, Notice};
use crate::explorer::undo_types::{UndoId, UndoWhat};
use glint_model::location::Location;
use glint_model::paths::into_text;
use gpui_kit::AppContext as _;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

/// An explorer on a new fake disk, and the log of every event it raises.
pub fn explorer_on_disk(cx: &mut TestAppContext) -> (Entity<Explorer>, FakeDisk, Rc<RefCell<Vec<ExplorerEvent>>>) {
    cx.update(crate::testing::init);
    let disk = FakeDisk::new();
    let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    (explorer, disk, events)
}

/// A test harness around one explorer: the methods every harness has, given its `explorer`.
pub trait ExplorerRig {
    /// The explorer this harness drives.
    fn explorer(&self) -> &Entity<Explorer>;

    /// Runs an action that returns a task, and everything it sets going.
    fn task<T: 'static>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Explorer, &mut gpui_kit::Context<Explorer>) -> gpui_kit::Task<T>,
    ) -> T {
        let task = self.explorer().update(cx, f);
        let result = cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        result
    }

    /// Runs `f` on the explorer, then everything it set going.
    fn run<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut Explorer, &mut gpui_kit::Context<Explorer>) -> R,
    ) -> R {
        let result = self.explorer().update(cx, f);
        cx.run_until_parked();
        result
    }

    /// Reads from the explorer with `f`.
    fn read<R>(&self, cx: &TestAppContext, f: impl FnOnce(&Explorer) -> R) -> R {
        self.explorer().read_with(cx, |e, _| f(e))
    }

    /// The active tab's folder, as text.
    fn path(&self, cx: &TestAppContext) -> String {
        self.read(cx, |e| e.current_location().text().into_owned())
    }

    /// The names the list draws.
    fn names(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            e.active_tab()
                .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
                .unwrap_or_default()
        })
    }

    /// The names of the selected paths, without their folders.
    fn selected(&self, cx: &TestAppContext) -> Vec<String> {
        self.read(cx, |e| {
            e.active_tab()
                .map(|t| {
                    t.selection
                        .iter()
                        .map(|p| into_text(p.file_name().unwrap_or(p.as_os_str())))
                        .collect()
                })
                .unwrap_or_default()
        })
    }

    /// What Ctrl+Z would take back next, and what it was.
    fn next_undo(&self, cx: &TestAppContext) -> Option<(UndoId, UndoWhat)> {
        self.read(cx, |e| e.next_undo().map(|(id, what)| (id, what.clone())))
    }

    /// The search shown in the active tab, if there is one.
    fn run_of(&self, cx: &TestAppContext) -> Option<FindRun> {
        self.read(cx, |e| e.active_tab().and_then(|t| t.find.clone()))
    }
}

/// A harness that opens a folder and lets everything that starts run, saying whether it opened.
pub trait GoSettles: ExplorerRig {
    /// Opens the place `text` names, read by [`Location::parse`], and lets everything that started run. Returns
    /// whether it opened.
    fn go(&self, cx: &mut TestAppContext, text: &str) -> bool {
        let task = self.explorer().update(cx, |e, cx| {
            e.navigate_task(Location::parse(text), NavOptions::default(), cx)
        });
        let done = cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        done
    }
}

/// A harness that opens a folder and asserts it opened.
pub trait GoAsserts: ExplorerRig {
    /// Opens the place `text` names, read by [`Location::parse`], and asserts that it opened.
    fn go(&self, cx: &mut TestAppContext, text: &str) {
        let task = self.explorer().update(cx, |e, cx| {
            e.navigate_task(Location::parse(text), NavOptions::default(), cx)
        });
        assert!(cx.foreground_executor().block_test(task));
    }
}

/// A harness that keeps the events its explorer raised.
pub trait EventRig: ExplorerRig {
    /// The log that collects every event the explorer raises.
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>>;

    /// Every event raised so far, oldest first.
    fn events(&self) -> Vec<ExplorerEvent> {
        self.event_log().borrow().clone()
    }

    /// The file operation notices among the events.
    fn operations(&self) -> Vec<OpNotice> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                ExplorerEvent::Operation(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    /// The notices among the events.
    fn notices(&self) -> Vec<Notice> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                ExplorerEvent::Notice(n) => Some(n),
                _ => None,
            })
            .collect()
    }
}

/// A search index that is on and ready for these drives.
pub fn indexed(drives: &[&str]) -> SearchIndex {
    SearchIndex {
        on: true,
        ready: drives.iter().map(ToString::to_string).collect(),
        ..Default::default()
    }
}

/// The names the list drew each time the active tab's rows changed, from now on.
#[must_use]
pub fn rows_drawn(explorer: &Entity<Explorer>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<Vec<String>>>> {
    let drawn = Rc::new(RefCell::new(Vec::new()));
    let sink = drawn.clone();
    cx.update(|cx| {
        cx.subscribe(explorer, move |explorer, event: &ExplorerEvent, cx| {
            if let (ExplorerEvent::RowsChanged(_), Some(tab)) = (event, explorer.read(cx).active_tab()) {
                sink.borrow_mut()
                    .push(tab.rows.iter().map(|row| row.name.clone()).collect());
            }
        })
        .detach();
    });
    drawn
}

/// The names of the active tab's rows.
#[must_use]
pub fn tab_names(explorer: &Entity<Explorer>, cx: &TestAppContext) -> Vec<String> {
    explorer.read_with(cx, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
            .unwrap_or_default()
    })
}
