//! Headless tests of `gone.rs`: what is deleted or moved away leaves the lists before any folder is read again. The
//! fake disk holds the reads back where a busy disk would.

use super::actions_tests::{Harness, harness};
use super::fake::*;
use super::*;
use crate::testing;
use glint_core::shell::Mover;
use glint_model::location::Location;
use gpui_kit::{Task, TestAppContext};
use std::path::{Path, PathBuf};

const A: &str = "C:\\a";
const ONE: &str = "C:\\a\\one.txt";
const PIC: &str = "C:\\a\\pic.jpg";
const REPORT: &str = "C:\\a\\تقرير.pdf";
const ZIP: &str = "C:\\a\\أرشيف.zip";

/// The names that tab `id` lists.
fn names_of(h: &Harness, cx: &TestAppContext, id: TabId) -> Vec<String> {
    h.read(cx, |e| e.tabs[&id].rows.iter().map(|row| row.name.clone()).collect())
}

/// The tab in pane `pane`.
fn tab_in(h: &Harness, cx: &TestAppContext, pane: usize) -> TabId {
    h.read(cx, |e| e.pane_tab(pane).expect("a tab").id)
}

/// Begins to delete `paths` of the active tab, which are selected, and lets everything run that doesn't wait for a
/// folder to be read. `next` is the item after them.
fn delete(h: &Harness, cx: &mut TestAppContext, paths: &[&str], how: Deleting, next: Option<&str>) -> Task<()> {
    let paths: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    h.run(cx, |e, cx| {
        let id = e.active_tab_id();
        e.apply_selection(id, Selection::of(paths.iter().map(PathBuf::as_path)), cx);
        e.delete_paths(paths, how, next.map(PathBuf::from), cx)
    })
}

#[gpui_kit::test]
fn what_is_deleted_leaves_the_list_before_the_folder_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let gate = h.disk.hold(A);
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, Some(PIC));
    let left = ["big", "sub", "تقارير", "pic.jpg", "أرشيف.zip", "تقرير.pdf"];
    assert_eq!(
        (&h.names(cx)[..], &h.selected(cx)[..]),
        (&left.map(String::from)[..], &["pic.jpg".into()][..])
    );
    // The next key works from there. What it selects stays when the folder is read.
    h.run(cx, |e, cx| e.select_only(Some(Path::new(REPORT)), cx));
    drop(gate);
    cx.foreground_executor().block_test(deleting);
    assert_eq!(
        (&h.names(cx)[..], &h.selected(cx)[..]),
        (&left.map(String::from)[..], &["تقرير.pdf".into()][..])
    );

    let gate = h.disk.hold(A);
    let deleting = delete(&h, cx, &[PIC, REPORT], Deleting::ForGood, None);
    assert_eq!(h.names(cx), ["big", "sub", "تقارير", "أرشيف.zip"]);
    assert_eq!(h.selected(cx), Vec::<String>::new());
    drop(gate);
    cx.foreground_executor().block_test(deleting);
    assert_eq!(h.names(cx), ["big", "sub", "تقارير", "أرشيف.zip"]);
}

/// Windows can take a while to delete. A person who picks another item meanwhile keeps it.
#[gpui_kit::test]
fn what_was_selected_while_windows_deleted_stays_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let ops = h.disk.hold_ops();
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, Some(PIC));
    h.run(cx, |e, cx| e.select_only(Some(Path::new(REPORT)), cx));
    drop(ops);
    cx.foreground_executor().block_test(deleting);
    assert!(!h.names(cx).contains(&"one.txt".into()));
    assert_eq!(h.selected(cx), ["تقرير.pdf"]);
}

/// What stays of a long list is copied on a background thread.
#[gpui_kit::test]
fn a_long_list_loses_what_is_deleted_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let many: Vec<_> = (0..6_000)
        .map(|i| file("C:\\many", &format!("{i:04}.txt"), 1, 1))
        .collect();
    h.disk.folder("C:\\many", many);
    assert!(h.go(cx, "C:\\many"));
    let gate = h.disk.hold("C:\\many");
    let deleting = delete(
        &h,
        cx,
        &["C:\\many\\3000.txt"],
        Deleting::ToRecycleBin,
        Some("C:\\many\\3001.txt"),
    );
    let names = h.names(cx);
    assert_eq!((names.len(), names[3000].as_str()), (5_999, "3001.txt"));
    assert_eq!(h.selected(cx), ["3001.txt"]);
    drop(gate);
    cx.foreground_executor().block_test(deleting);
}

#[gpui_kit::test]
fn every_list_that_has_what_is_deleted_loses_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let hidden = tab_in(&h, cx, 0);
    // A search's results, among them a folder and what is in it.
    h.run(cx, |e, cx| e.new_tab(None, cx));
    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    let found = tab_in(&h, cx, 0);
    assert_eq!(names_of(&h, cx, found), ["big", "sub", "x.bin", "y.bin"]);
    // A frozen folder keeps every item in its place.
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    let frozen = tab_in(&h, cx, 0);
    h.run(cx, |e, cx| e.set_frozen(None, true, cx));
    // The same folder in both panes.
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, A));
    let beside = tab_in(&h, cx, 1);
    h.run(cx, |e, cx| e.focus_pane(0, cx));

    let gate = h.disk.hold(A);
    let deleting = delete(&h, cx, &["C:\\a\\sub", ONE], Deleting::ToRecycleBin, None);
    let left = ["big", "تقارير", "pic.jpg", "أرشيف.zip", "تقرير.pdf"];
    for id in [tab_in(&h, cx, 0), beside, hidden] {
        assert_eq!(names_of(&h, cx, id), left);
    }
    assert_eq!(names_of(&h, cx, found), ["big", "y.bin"]);
    assert_eq!(names_of(&h, cx, frozen).len(), 7);
    drop(gate);
    cx.foreground_executor().block_test(deleting);
}

/// With the folder in both panes, the watcher can have the other one read while the deletion goes on. That read may
/// have the item still, and lands after it went.
#[gpui_kit::test]
fn a_read_from_before_a_delete_does_not_bring_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, A));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    let beside = tab_in(&h, cx, 1);
    let mut entries = h.read(cx, |e| e.tabs[&beside].entries().to_vec());

    let gate = h.disk.hold(A);
    h.run(cx, |e, cx| e.reload(Some(beside), cx).detach());
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, Some(PIC));
    // One read goes on, the oldest, and finds the folder as it was.
    h.disk.folder(A, entries.clone());
    gate.try_send(()).unwrap();
    cx.run_until_parked();
    assert!(!names_of(&h, cx, beside).contains(&"one.txt".into()));
    entries.retain(|entry| entry.path != Path::new(ONE));
    h.disk.folder(A, entries);
    drop(gate);
    cx.foreground_executor().block_test(deleting);
    cx.run_until_parked();
    assert!(!names_of(&h, cx, beside).contains(&"one.txt".into()));
    assert_eq!(h.selected(cx), ["pic.jpg"]);
}

#[gpui_kit::test]
fn undo_shows_an_item_again_though_the_folder_was_not_read_since_it_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let all = h.names(cx);
    let gate = h.disk.hold(A);
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, None);
    assert_eq!(h.names(cx).len(), all.len() - 1);
    let undoing = h.run(cx, |e, cx| e.undo(None, cx));
    drop(gate);
    cx.foreground_executor().block_test(deleting);
    cx.foreground_executor().block_test(undoing);
    cx.run_until_parked();
    assert_eq!(h.names(cx), all);
}

/// Windows stops at an item that another program has deleted. Its report has the items it recycled before that, but
/// doesn't say of one that was to go for good whether it went: the folder is read for that, and a search's results are
/// looked for on disk.
#[gpui_kit::test]
fn a_delete_that_ends_partway_takes_out_what_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let partway = |cx: &mut TestAppContext, first: &str, missing: &str, how: Deleting| {
        let elsewhere = FileOp::Delete {
            paths: vec![missing.into()],
            how: Deleting::ForGood,
            confirm: Confirmation::Skip,
        };
        let deleted = h.disk.source().file_op(elsewhere, Mover::Windows);
        cx.foreground_executor().block_test(deleted).unwrap();
        let deleting = delete(&h, cx, &[first, missing, ZIP], how, Some(PIC));
        cx.foreground_executor().block_test(deleting);
        cx.run_until_parked();
        assert_eq!(h.selected(cx), ["أرشيف.zip"], "what stayed is still selected");
    };
    assert!(h.go(cx, A));
    partway(cx, ONE, REPORT, Deleting::ToRecycleBin);
    assert_eq!(h.names(cx), ["big", "sub", "تقارير", "pic.jpg", "أرشيف.zip"]);
    h.task(cx, |e, cx| e.run_find("i", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["big", "inner", "pic.jpg", "x.bin", "y.bin", "أرشيف.zip"]);
    partway(cx, PIC, "C:\\a\\sub\\inner\\x.bin", Deleting::ToRecycleBin);
    assert_eq!(h.names(cx), ["big", "inner", "y.bin", "أرشيف.zip"]);
    partway(cx, "C:\\a\\big\\y.bin", "C:\\a\\sub\\inner", Deleting::ForGood);
    assert_eq!(h.names(cx), ["big", "أرشيف.zip"]);
    h.run(cx, Explorer::clear_find);
    partway(cx, "C:\\a\\big", "C:\\a\\sub", Deleting::ForGood);
    assert_eq!(h.names(cx), ["تقارير", "أرشيف.zip"]);
    let failed = |notice: &OpNotice| {
        matches!(
            notice,
            OpNotice::Failed {
                what: Failing::Delete,
                ..
            }
        )
    };
    assert_eq!(h.operations().iter().filter(|notice| failed(notice)).count(), 4);
}

#[gpui_kit::test]
fn what_is_moved_away_leaves_the_lists_and_what_is_skipped_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    // C:\b has a file of that name already, which Windows asks about: it is skipped.
    h.disk.folder("C:\\b", vec![file("C:\\b", "one.txt", 5, 5)]);
    let gate = h.disk.hold(A);
    let moving = h.run(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Move, Some(vec![ONE.into(), PIC.into()]), cx)
    });
    assert_eq!(
        h.names(cx),
        ["big", "sub", "تقارير", "one.txt", "أرشيف.zip", "تقرير.pdf"]
    );
    drop(gate);
    cx.foreground_executor().block_test(moving);
    cx.run_until_parked();

    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["big", "sub", "x.bin", "y.bin"]);
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Move, Some(vec!["C:\\a\\big\\y.bin".into()]), cx)
    });
    assert_eq!(h.names(cx), ["big", "sub", "x.bin"]);
}
