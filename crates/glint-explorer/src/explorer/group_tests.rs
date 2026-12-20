//! Headless tests of Group by ([`Explorer::set_group`]): a grouping is the folder's while each folder keeps its own view,
//! and every folder's otherwise.

use super::fake::*;
use super::history::KEPT_RESULTS;
use super::*;
use crate::testing;
use glint_model::groups::GroupBy;
use glint_model::location::Location;
use glint_model::paths::{RECYCLE_BIN, THIS_PC};
use glint_model::store::{AppState, FolderViewPatch};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

const A: &str = "C:\\a";
const B: &str = "C:\\b";
const C: &str = "C:\\c";

struct Rig {
    explorer: Entity<Explorer>,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl EventRig for Rig {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl GoAsserts for Rig {}

/// `C:\` with the folders `a`, `b` and `c`, a file in each, and one in the Recycle Bin.
fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "c")],
    );
    disk.folder(A, vec![file(A, "one.txt", 1, 1)]);
    disk.folder(B, vec![file(B, "two.txt", 1, 1)]);
    disk.folder(C, vec![file(C, "three.txt", 1, 1)]);
    disk.folder(RECYCLE_BIN, vec![file(A, "gone.txt", 1, 1)]);
    Rig { explorer, events }
}

impl Rig {
    fn group(&self, cx: &mut TestAppContext, by: GroupBy) {
        self.run(cx, |e, cx| e.set_group(by, cx));
    }

    /// What the active tab's list is grouped by, which its headers must show.
    fn grouped(&self, cx: &TestAppContext) -> GroupBy {
        self.read(cx, |e| {
            let tab = e.active_tab().expect("a tab");
            let headers = tab.rows.groups().is_some();
            assert_eq!(headers, tab.group != GroupBy::None, "the rows follow {:?}", tab.group);
            tab.group
        })
    }

    /// Opens `path` in the active tab, and says what it is grouped by.
    fn opened(&self, cx: &mut TestAppContext, path: &str) -> GroupBy {
        self.go(cx, path);
        self.grouped(cx)
    }

    /// Goes `steps` places back, and says what the list there is grouped by.
    fn back(&self, cx: &mut TestAppContext, steps: usize) -> GroupBy {
        assert!(self.task(cx, |e, cx| e.go_through_history(true, steps, cx)));
        self.grouped(cx)
    }

    /// The grouping kept for `path`.
    fn kept(&self, cx: &TestAppContext, path: &str) -> Option<GroupBy> {
        self.read(cx, |e| {
            e.memory()
                .folder_view(&Location::parse(path))
                .and_then(|own| own.group_by)
        })
    }

    /// Searches the active tab's folder by name, and says what the results are grouped by.
    fn find(&self, cx: &mut TestAppContext, query: &str) -> GroupBy {
        self.task(cx, |e, cx| {
            e.set_filter(query, None, cx);
            e.run_find(query, &Wider::default(), cx)
        });
        let run = self.run_of(cx).expect("the results are shown");
        assert_eq!((run.query.as_str(), run.entries.len()), (query, 1));
        self.grouped(cx)
    }
}

/// The grouping of the folders that have none of their own.
fn shared(cx: &mut TestAppContext) -> GroupBy {
    cx.update(|cx| crate::state::settings(cx).group_by)
}

/// Every folder was grouped so before each could have its own.
fn share(cx: &mut TestAppContext, by: GroupBy) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.group_by = by));
    cx.run_until_parked();
}

fn per_folder(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.folder.per_folder_views = on));
    cx.run_until_parked();
}

/// Issue 55: one folder by date, the others as they are.
#[gpui_kit::test]
fn a_folder_keeps_the_grouping_chosen_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    assert_eq!(r.opened(cx, A), GroupBy::None);
    r.events.borrow_mut().clear();
    r.group(cx, GroupBy::Date);
    assert_eq!(r.grouped(cx), GroupBy::Date);
    let told = r
        .events()
        .iter()
        .filter(|e| **e == ExplorerEvent::MemoryChanged)
        .count();
    assert_eq!(told, 1, "what is kept is saved");
    assert_eq!(shared(cx), GroupBy::None);
    assert_eq!(r.opened(cx, B), GroupBy::None);
    assert_eq!(r.kept(cx, B), None, "opening it chooses nothing");
    r.group(cx, GroupBy::Size);
    assert_eq!(r.opened(cx, A), GroupBy::Date);
    assert_eq!(r.back(cx, 1), GroupBy::Size);
    assert_eq!(r.opened(cx, RECYCLE_BIN), GroupBy::None);
    r.group(cx, GroupBy::Kind);
    assert_eq!(r.opened(cx, C), GroupBy::None);
    assert_eq!(r.opened(cx, RECYCLE_BIN), GroupBy::Kind);
    // In any tab, and in both panes at once.
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    assert_eq!(r.grouped(cx), GroupBy::Date);
    r.run(cx, Explorer::toggle_dual);
    r.group(cx, GroupBy::None);
    let panes = r.read(cx, |e| [0, 1].map(|pane| e.pane_tab(pane).expect("a tab").group));
    assert_eq!(panes, [GroupBy::None, GroupBy::None]);
    assert_eq!(r.kept(cx, A), Some(GroupBy::None));
}

#[gpui_kit::test]
fn a_saved_grouping_is_the_folders_the_next_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let mut saved = AppState::default();
    let own = FolderViewPatch {
        group_by: Some(GroupBy::Type),
        ..Default::default()
    };
    saved.set_folder_view(&Location::parse(A), Some(own), 1);
    r.run(cx, |e, cx| e.set_memory(Memory::from_app_state(saved), cx));
    assert_eq!(r.opened(cx, A), GroupBy::Type);
    assert_eq!(r.opened(cx, B), GroupBy::None);
    r.go(cx, A);
    r.run(cx, |e, cx| e.reset_folder_view(&Location::parse(A), cx));
    assert_eq!(r.grouped(cx), GroupBy::None, "like other folders again");
    assert_eq!(r.kept(cx, A), None);
}

/// Every folder had one grouping until now: nobody's folders change until something is chosen in one.
#[gpui_kit::test]
fn a_grouping_of_every_folder_from_before_goes_on_until_nothing_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    share(cx, GroupBy::Kind);
    assert_eq!(r.opened(cx, A), GroupBy::Kind);
    r.group(cx, GroupBy::Date);
    assert_eq!(r.opened(cx, B), GroupBy::Kind, "a grouping chosen here is no end of it");
    r.group(cx, GroupBy::None);
    assert_eq!(r.grouped(cx), GroupBy::None);
    assert_eq!(shared(cx), GroupBy::None);
    assert_eq!(r.opened(cx, C), GroupBy::None);
    assert_eq!(r.opened(cx, A), GroupBy::Date, "chosen for it");
    // Nothing is a choice too: a grouping for the others leaves the folder without.
    share(cx, GroupBy::Size);
    assert_eq!(r.opened(cx, B), GroupBy::None);
    assert_eq!(r.opened(cx, C), GroupBy::Size);
}

#[gpui_kit::test]
fn without_the_setting_every_folder_is_grouped_alike(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.group(cx, GroupBy::Date);
    per_folder(cx, false);
    assert_eq!(r.grouped(cx), GroupBy::None, "as the others, at once");
    r.group(cx, GroupBy::Kind);
    assert_eq!(r.grouped(cx), GroupBy::Kind);
    assert_eq!((shared(cx), r.kept(cx, A)), (GroupBy::Kind, Some(GroupBy::Date)));
    assert_eq!(r.opened(cx, B), GroupBy::Kind);
    // Results too.
    assert_eq!(r.find(cx, "two"), GroupBy::Kind);
    r.group(cx, GroupBy::Type);
    assert_eq!(r.opened(cx, C), GroupBy::Type);
    assert_eq!(r.kept(cx, C), None);
    // On again: each folder has what it kept.
    per_folder(cx, true);
    assert_eq!(r.grouped(cx), GroupBy::Type);
    assert_eq!(r.opened(cx, A), GroupBy::Date);
}

#[gpui_kit::test]
fn results_are_grouped_as_their_folder_until_a_grouping_is_chosen_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.group(cx, GroupBy::Date);
    assert_eq!(r.find(cx, "one"), GroupBy::Date);
    r.group(cx, GroupBy::Type);
    assert_eq!(r.grouped(cx), GroupBy::Type);
    assert_eq!((r.kept(cx, A), shared(cx)), (Some(GroupBy::Date), GroupBy::None));
    assert_eq!(r.find(cx, "one.txt"), GroupBy::Type, "the same results, narrowed");
    // Left for the folder, and for another one, and brought back.
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.grouped(cx), GroupBy::Date);
    assert!(r.task(cx, Explorer::go_forward));
    assert_eq!(r.grouped(cx), GroupBy::Type);
    assert_eq!(r.opened(cx, B), GroupBy::None);
    assert_eq!(r.find(cx, "two"), GroupBy::None, "another search");
    assert_eq!(r.back(cx, 2), GroupBy::Type);
    assert!(r.run_of(cx).is_some());
    assert_eq!(r.back(cx, 1), GroupBy::Date);
    assert!(r.run_of(cx).is_none());
    assert_eq!(r.find(cx, "one"), GroupBy::Date, "a new search in the folder");
    // Nothing, chosen for results, is theirs alone as well.
    share(cx, GroupBy::Kind);
    r.group(cx, GroupBy::None);
    assert_eq!((r.grouped(cx), shared(cx)), (GroupBy::None, GroupBy::Kind));
}

/// A search further back than those that keep their results is searched for again.
#[gpui_kit::test]
fn results_found_again_are_grouped_as_they_were_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.find(cx, "one");
    r.group(cx, GroupBy::Type);
    let after = KEPT_RESULTS + 1;
    for (path, query) in [(B, "two"), (C, "three")].into_iter().cycle().take(after) {
        r.go(cx, path);
        assert_eq!(r.find(cx, query), GroupBy::None);
    }
    let first = r.read(cx, |e| {
        let back = &e.active_tab().expect("a tab").back;
        back.iter().find_map(|visit| visit.search.clone()).expect("the search")
    });
    assert_eq!(first.query, "one");
    assert!(first.run.is_none(), "its results weren't kept");
    assert_eq!(r.back(cx, after * 2), GroupBy::Type);
    let run = r.run_of(cx).expect("the results are back");
    assert_eq!((run.query.as_str(), run.entries.len()), ("one", 1));
}

/// This PC has no list to group, so what is chosen there is for the folders that have no grouping of their own.
#[gpui_kit::test]
fn a_choice_on_this_pc_is_for_the_folders_without_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, A);
    r.group(cx, GroupBy::Date);
    r.go(cx, THIS_PC);
    r.group(cx, GroupBy::Kind);
    assert_eq!(shared(cx), GroupBy::Kind);
    assert_eq!(r.opened(cx, B), GroupBy::Kind);
    assert_eq!(r.opened(cx, A), GroupBy::Date);
}
