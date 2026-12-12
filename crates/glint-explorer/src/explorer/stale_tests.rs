//! Tests for work that finishes after the person has moved on: its result must not take the tab over.

use super::actions_tests::harness;
use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::Location;
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn a_new_folder_that_finishes_after_a_navigation_leaves_the_tab_where_the_person_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));

    // Start making a folder, then go elsewhere before it is made.
    let made = h.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let moved = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\b"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    drop(moved);
    cx.run_until_parked();
    let after = h.path(cx);
    drop(made);
    assert_eq!(after, "C:\\b", "the person's navigation stands");
}

#[gpui_kit::test]
fn a_new_folder_stays_selected_and_named_when_the_folder_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let tab = h.read(cx, Explorer::active_tab_id);

    // Start making a folder, then read the folder again (the watcher, F5) before it is made.
    let made = h.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    let reread = h.explorer.update(cx, |e, cx| e.reload(Some(tab), cx));
    cx.run_until_parked();
    drop(reread);
    drop(made);
    cx.run_until_parked();

    let made = std::path::PathBuf::from("C:\\a\\New folder");
    assert_eq!(h.path(cx), "C:\\a", "the re-read is no move");
    h.read(cx, |e| {
        let t = e.active_tab().expect("a tab");
        assert_eq!(t.renaming.as_deref(), Some(made.as_path()), "renamed in place");
        assert_eq!(t.selection.focus.as_deref(), Some(made.as_path()), "selected");
    });
}

#[gpui_kit::test]
fn a_rename_that_finishes_after_a_navigation_is_not_shown_in_the_new_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let tab = h.read(cx, Explorer::active_tab_id);

    let op_gate = h.disk.hold_ops();
    h.run(cx, |e, cx| {
        e.begin_rename(Some(std::path::Path::new("C:\\a\\one.txt")), cx);
    });
    let renaming = h
        .explorer
        .update(cx, |e, cx| e.commit_rename_in(tab, "renamed.txt", cx));
    let list_gate = h.disk.hold("C:\\b");
    let navigating = h.explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse("C:\\b"), NavOptions::default(), cx)
    });
    cx.run_until_parked();
    // The rename finishes while C:\b is still being read.
    drop(op_gate);
    cx.run_until_parked();
    drop(list_gate);
    cx.run_until_parked();
    let after = h.path(cx);
    drop(renaming);
    drop(navigating);
    assert_eq!(after, "C:\\b", "the navigation under way is not taken over");
}
