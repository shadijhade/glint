//! Headless tests of `gone.rs`: what is deleted or moved away leaves the lists before any folder is read again. The
//! fake disk holds the reads back where a busy disk would.

use super::actions_tests::{Harness, harness};
use super::fake::*;
use super::gone::entries_of;
use super::*;
use crate::testing;
use glint_core::shell::Mover;
use glint_model::location::Location;
use glint_model::paths::{RECYCLE_BIN, into_text};
use gpui_kit::{Context, Task, TestAppContext};
use std::path::{Path, PathBuf};

const A: &str = "C:\\a";
const ONE: &str = "C:\\a\\one.txt";
const PIC: &str = "C:\\a\\pic.jpg";
const REPORT: &str = "C:\\a\\تقرير.pdf";
const SUB: &str = "C:\\a\\sub";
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

/// Makes a new folder at `C:\a\sub`, which holds a file called `name`.
fn make_sub_again(h: &Harness, name: &str) {
    h.disk.folder(A, vec![folder(A, "sub")]);
    h.disk.folder(SUB, vec![file(SUB, name, 1, 1)]);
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

#[gpui_kit::test]
fn what_is_restored_leaves_the_recycle_bin_before_that_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let deleting = delete(&h, cx, &[SUB, ONE, PIC], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    make_sub_again(&h, "new.txt");
    assert!(h.go(cx, RECYCLE_BIN));
    let binned = h.read(cx, |e| e.active_tab().expect("a tab").entries().to_vec());
    let _gate = h.disk.hold(RECYCLE_BIN);
    h.run(cx, |_, cx| Explorer::restore_recycled(&binned[..2], cx).detach());
    assert_eq!(h.names(cx), ["pic.jpg"]);
    assert_eq!(h.disk.names(SUB), ["inner", "deep.txt", "new.txt"]);
}

/// Both folders have the file, and the person skips it: the Recycle Bin still has the folder with it.
#[gpui_kit::test]
fn a_folder_restored_but_for_a_file_stays_in_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let deleting = delete(&h, cx, &[SUB], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    make_sub_again(&h, "deep.txt");
    assert!(h.go(cx, RECYCLE_BIN));
    let binned = h.read(cx, |e| e.active_tab().expect("a tab").entries().to_vec());
    h.task(cx, |_, cx| Explorer::restore_recycled(&binned, cx));
    assert_eq!(h.names(cx), ["sub"]);
    assert_eq!(h.disk.names(SUB), ["inner", "deep.txt"]);
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.names(cx), ["inner", "sub"]);
    assert_eq!(h.disk.names(SUB), ["deep.txt"]);
}

/// The folder of the results is one with the new one then, also when nothing was in it.
#[gpui_kit::test]
fn a_folder_restored_into_one_made_since_is_back_among_the_results(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    let found = h.names(cx);
    for is_empty in [false, true] {
        if is_empty {
            h.disk.folder(SUB, vec![]);
        }
        let deleting = delete(&h, cx, &[SUB], Deleting::ToRecycleBin, None);
        cx.foreground_executor().block_test(deleting);
        assert_eq!(h.names(cx), ["big", "y.bin"]);
        make_sub_again(&h, "new.txt");
        h.task(cx, |e, cx| e.undo(None, cx));
        assert_eq!(h.names(cx), found, "empty: {is_empty}");
    }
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
    let read = h.listed(A);
    drop(gate);
    cx.foreground_executor().block_test(moving);
    cx.run_until_parked();
    assert_eq!(h.listed(A), read + 1);

    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    assert_eq!(h.names(cx), ["big", "sub", "x.bin", "y.bin"]);
    h.task(cx, |e, cx| {
        e.copy_to_other_pane(JobKind::Move, Some(vec!["C:\\a\\big\\y.bin".into()]), cx)
    });
    assert_eq!(h.names(cx), ["big", "sub", "x.bin"]);
}

/// An item that the filter hides can still be selected, and the next command would work on it.
#[gpui_kit::test]
fn the_next_item_is_selected_instead_of_one_that_the_filter_hides(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.run(cx, |e, cx| {
        let id = e.active_tab_id();
        e.apply_selection(id, Selection::of([ONE, PIC].map(Path::new)), cx);
        e.set_filter("i", None, cx);
    });
    let shown = h.read(cx, Explorer::selected_paths);
    assert_eq!(shown, [Path::new(PIC)]);
    h.task(cx, |e, cx| {
        e.delete_paths(shown, Deleting::ToRecycleBin, Some(ZIP.into()), cx)
    });
    assert_eq!(h.selected(cx), ["أرشيف.zip"]);
}

/// With the drive out of reach the folder can't be read either, which would be told as well.
#[gpui_kit::test]
fn a_delete_that_fails_is_told_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.disk.fail_next("The device is not ready");
    h.disk.fail_listing(A, ListKind::Other, "The device is not ready");
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    cx.run_until_parked();
    assert_eq!((h.operations().len(), h.notices()), (1, Vec::new()));
}

/// Bug: the read after a delete took the place of the one that names a new folder.
#[gpui_kit::test]
fn a_new_folder_is_named_though_a_delete_ends_as_it_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    let ops = h.disk.hold_ops();
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, Some(PIC));
    let gate = h.disk.hold(A);
    let making = h.run(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    drop(ops);
    cx.run_until_parked();
    drop(gate);
    cx.foreground_executor().block_test(making);
    cx.foreground_executor().block_test(deleting);
    cx.run_until_parked();
    let named = h.read(cx, |e| e.active_tab().expect("a tab").renaming.clone());
    assert_eq!(named.as_deref(), Some(Path::new("C:\\a\\New folder")));
    assert!(!h.names(cx).contains(&"one.txt".into()));
}

/// Windows moves a folder into one of its name item by item, and says of the folder where it went, also when a file
/// in it was skipped and stays with it.
#[gpui_kit::test]
fn what_a_skipped_file_kept_where_it_was_stays_among_the_results(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    let op = FileOp::Move {
        sources: vec![SUB.into()],
        dest: "C:\\b".into(),
    };
    let moved = Performed {
        completed: false,
        cancelled: false,
        items: vec![ItemResult {
            from: SUB.into(),
            to: Some("C:\\b\\sub".into()),
        }],
        uncarried: Vec::new(),
    };
    h.run(cx, |e, cx| e.after_file_op(&op, &moved, cx));
    assert_eq!(h.names(cx), ["big", "sub", "x.bin", "y.bin"], "x.bin was skipped");
    h.disk.folder("C:\\a\\sub\\inner", vec![]);
    h.run(cx, |e, cx| e.after_file_op(&op, &moved, cx));
    assert_eq!(h.names(cx), ["big", "sub", "y.bin"], "deep.txt was skipped");
}

/// Lists of items from many folders aren't read again for a name, and in a folder what was renamed stays selected.
#[gpui_kit::test]
fn a_batch_rename_and_its_undo_reach_every_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let _runner = cx.update(FakeUndoRunner::install);
    let photos = ["pic.jpg", "other.jpg"].map(|name| file(A, name, 30, 30)).to_vec();
    h.disk.folder("shell:Gallery", photos);
    let pair = |from: &str, to: &str| BatchPair {
        from: from.into(),
        to: to.into(),
    };
    let (deep, new_deep) = ("C:\\a\\sub\\deep.txt", "C:\\a\\sub\\2.txt");
    let (new_pic, new_one) = ("C:\\a\\1.jpg", "C:\\a\\3.txt");
    let select = |cx: &mut TestAppContext, paths: &[&str]| {
        h.run(cx, |e, cx| {
            e.select_only(None, cx);
            for path in paths {
                e.toggle_selected(Path::new(path), cx);
            }
        });
    };
    // A search's results, the Gallery, and the folder itself.
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("t", &Wider::default(), cx));
    select(cx, &[ONE, deep]);
    let found = tab_in(&h, cx, 0);
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse("shell:Gallery")), cx));
    select(cx, &[PIC]);
    let gallery = tab_in(&h, cx, 0);
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    select(cx, &[PIC, SUB]);
    let folder = tab_in(&h, cx, 0);
    let all = [found, gallery, folder];
    let selected = |cx: &TestAppContext, id: TabId| -> Vec<String> {
        h.read(cx, |e| {
            let paths = e.tab(id).expect("the tab").selection.iter();
            paths.map(into_text).collect()
        })
    };
    let before = all.map(|id| (names_of(&h, cx, id), selected(cx, id)));

    let back = vec![pair(new_one, ONE), pair(new_deep, deep), pair(new_pic, PIC)];
    h.run(cx, |e, cx| {
        e.remember_undo(UndoWhat::BatchRename(3), UndoAction::RenameBatch(back), cx)
    });
    let names = names_of(&h, cx, found);
    assert!(
        ["3.txt", "2.txt"].iter().all(|new| names.contains(&(*new).into())),
        "{names:?}"
    );
    assert!(
        ["one.txt", "deep.txt"]
            .iter()
            .all(|old| !names.contains(&(*old).into())),
        "{names:?}"
    );
    assert_eq!(selected(cx, found), [new_one, new_deep]);
    // Of one date, the Gallery has the last name first.
    assert_eq!(names_of(&h, cx, gallery), ["other.jpg", "1.jpg"]);
    assert_eq!(selected(cx, gallery), [new_pic]);
    assert_eq!(selected(cx, folder), [new_pic, SUB]);

    h.task(cx, |e, cx| e.undo(None, cx));
    let after = all.map(|id| (names_of(&h, cx, id), selected(cx, id)));
    assert_eq!(after[..2], before[..2]);
    // The folder in view has what came back into it selected.
    assert_eq!(after[2], (before[2].0.clone(), vec![ONE.into(), PIC.into()]));
}

/// The folder is read again after an undo, and its own list doesn't have what lies in its subfolders.
#[gpui_kit::test]
fn an_undo_over_results_leaves_selected_what_is_among_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let _runner = cx.update(FakeUndoRunner::install);
    let (deep, new_deep) = ("C:\\a\\sub\\deep.txt", "C:\\a\\sub\\2.txt");
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("t", &Wider::default(), cx));
    h.run(cx, |e, cx| {
        let back = BatchPair {
            from: new_deep.into(),
            to: deep.into(),
        };
        e.remember_undo(UndoWhat::BatchRename(1), UndoAction::RenameBatch(vec![back]), cx);
        e.select_only(Some(Path::new(ONE)), cx);
        e.toggle_selected(Path::new(new_deep), cx);
    });
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.selected(cx), ["one.txt", "deep.txt"]);
    let focus = h.read(cx, |e| e.active_tab()?.selection.focus().map(into_text));
    assert_eq!(focus.as_deref(), Some(deep));
}

/// A search's results aren't read again, and the Gallery isn't when something changes in a folder.
#[gpui_kit::test]
fn undo_brings_an_item_back_into_every_list_it_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let gallery = |photos: &[&str]| {
        let photos = photos.iter().map(|name| file(A, name, 30, 30)).collect();
        h.disk.folder("shell:Gallery", photos);
    };
    gallery(&["pic.jpg"]);
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("i", &Wider::default(), cx));
    let found = tab_in(&h, cx, 0);
    let results = h.names(cx);
    h.run(cx, |e, cx| e.new_tab(Some(Location::parse(A)), cx));
    h.run(cx, Explorer::toggle_dual);
    for place in [A, "shell:Gallery"] {
        h.run(cx, |e, cx| e.focus_pane(1, cx));
        assert!(h.go(cx, place));
        let beside = tab_in(&h, cx, 1);
        let all = names_of(&h, cx, beside);
        h.run(cx, |e, cx| e.focus_pane(0, cx));

        gallery(&[]);
        let deleting = delete(&h, cx, &[PIC], Deleting::ToRecycleBin, None);
        cx.foreground_executor().block_test(deleting);
        cx.run_until_parked();
        for id in [found, beside] {
            assert!(!names_of(&h, cx, id).contains(&"pic.jpg".into()));
        }
        gallery(&["pic.jpg"]);
        h.task(cx, |e, cx| e.undo(None, cx));
        assert_eq!(names_of(&h, cx, found), results);
        assert_eq!(names_of(&h, cx, beside), all);
    }
}

/// The folder is still in the tab, under the results: Escape shows it, before it is read again.
#[gpui_kit::test]
fn the_folder_under_a_search_loses_what_is_deleted_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("b", &Wider::default(), cx));
    let deleting = delete(&h, cx, &[SUB], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    let _gate = h.disk.hold(A);
    h.run(cx, Explorer::clear_find);
    assert!(!h.names(cx).contains(&"sub".into()));
}

/// Two passes over a long list don't throw away what the other did, and neither undoes a newer read.
#[gpui_kit::test]
fn a_long_list_follows_two_deletes_at_once_and_a_read_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let many: Vec<_> = (0..6_000)
        .map(|i| file("C:\\many", &format!("{i:04}.txt"), 1, 1))
        .collect();
    h.disk.folder("C:\\many", many);
    assert!(h.go(cx, "C:\\many"));
    let deleted = |e: &mut Explorer, name: &str, cx: &mut Context<Explorer>| {
        let gone = [Path::new("C:\\many").join(name)];
        e.drop_gone(&gone, cx);
    };
    // The same entries come in as another list, once a pass over the old one has begun.
    let comes_in = |found: bool, cx: &mut Context<Explorer>| {
        cx.spawn(async move |this, cx| {
            this.update(cx, |e, cx| {
                let id = e.active_tab_id();
                e.update_tab(id, |tab| {
                    let entries = entries_of(tab, found).expect("a list");
                    *entries = entries.to_vec().into();
                });
                e.rebuild_rows(id, cx);
            })
            .expect("the explorer is there");
        })
        .detach();
    };

    let _gate = h.disk.hold("C:\\many");
    h.run(cx, |e, cx| {
        deleted(e, "1000.txt", cx);
        deleted(e, "2000.txt", cx);
    });
    assert_eq!(h.names(cx).len(), 5_998);
    h.run(cx, |e, cx| {
        deleted(e, "3000.txt", cx);
        comes_in(false, cx);
    });
    assert_eq!(h.names(cx).len(), 5_998, "the folder was read again since");

    h.task(cx, |e, cx| e.run_find("txt", &Wider::default(), cx));
    assert_eq!(h.names(cx).len(), 6_000);
    h.run(cx, |e, cx| {
        deleted(e, "3000.txt", cx);
        comes_in(true, cx);
    });
    assert_eq!(h.names(cx).len(), 5_999, "more results came in");
}

/// Windows doesn't care about the letters' case, and a pane keeps the folder as it was typed.
#[gpui_kit::test]
fn a_pane_whose_folder_was_typed_in_other_letters_loses_what_is_deleted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "c:\\A"));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    let deleting = delete(&h, cx, &[ONE], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    cx.run_until_parked();
    let beside = tab_in(&h, cx, 1);
    assert!(!names_of(&h, cx, beside).contains(&"one.txt".into()));
}

/// Bug: the pane in a folder that the other one deleted stayed there, on a list of what was gone.
#[gpui_kit::test]
fn a_pane_in_a_folder_that_is_deleted_goes_to_the_nearest_one_that_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    // As it was typed.
    assert!(h.go(cx, "C:\\A\\sub\\inner"));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, A));
    let deleting = delete(&h, cx, &["C:\\a\\sub"], Deleting::ToRecycleBin, None);
    cx.foreground_executor().block_test(deleting);
    cx.run_until_parked();
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(h.path(cx), "C:\\A");
    let path = "C:\\A\\sub\\inner".into();
    assert_eq!(h.notices(), [Notice::NoLongerAvailable { path }]);
}
