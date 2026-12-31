//! Tests of what the explorer does with an Everything that answers beside the index, and with one that doesn't.

use super::actions_tests::{Harness, harness};
use super::everything::Beside;
use super::fake::{ExplorerRig as _, GoSettles as _, SizeCall};
use super::{Explorer, SearchIndex};
use crate::testing;
use glint_model::location::Location;
use gpui_kit::TestAppContext;
use std::time::Duration;

fn want(cx: &mut TestAppContext, on: bool) {
    cx.update(|cx| crate::state::update(cx, |settings| settings.instant.everything = on));
    cx.run_until_parked();
}

fn wait(cx: &mut TestAppContext, seconds: u64) {
    cx.executor().advance_clock(Duration::from_secs(seconds));
    cx.run_until_parked();
}

fn beside(knows_sizes: bool) -> Beside {
    Beside {
        drives: vec!["C:".into()],
        knows_sizes,
    }
}

fn as_typed(h: &Harness, cx: &TestAppContext, query: &str, path: &str) -> bool {
    h.explorer
        .read_with(cx, |e, cx| e.finds_as_typed(query, &Location::parse(path), cx))
}

fn sized(path: &str) -> SizeCall {
    SizeCall {
        path: path.into(),
        lane: "tab1".into(),
        index_only: true,
    }
}

#[gpui_kit::test]
fn everything_is_asked_only_while_settings_wants_it_and_until_it_answers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_everything(Some(beside(true)));
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(
        (h.disk.everything_wanted(), h.disk.everything_asked()),
        (vec![false], 0)
    );
    // It doesn't run yet, and is there a while later.
    h.disk.set_everything(None);
    want(cx, true);
    assert_eq!(
        (h.disk.everything_wanted(), h.disk.everything_asked()),
        (vec![false, true], 1)
    );
    assert!(!as_typed(&h, cx, "report", "C:\\a"));
    wait(cx, 10);
    assert_eq!(h.disk.everything_asked(), 2);
    h.disk.set_everything(Some(beside(true)));
    wait(cx, 10);
    assert!(as_typed(&h, cx, "report", "C:\\a"));
    // Then it is left alone until somebody opens a folder with an old answer.
    wait(cx, 60);
    assert_eq!(h.disk.everything_asked(), 3);
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.disk.everything_asked(), 4);
    assert!(h.go(cx, "C:\\a"));
    assert_eq!(h.disk.everything_asked(), 4);
    want(cx, false);
    assert!(!as_typed(&h, cx, "report", "C:\\a"));
    wait(cx, 60);
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(
        (h.disk.everything_wanted(), h.disk.everything_asked()),
        (vec![false, true, false], 4)
    );
}

#[gpui_kit::test]
fn a_folder_shows_its_sizes_from_an_everything_that_knows_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_indexed("C:\\a");
    h.disk.set_indexed("C:\\b");
    assert!(h.go(cx, "C:\\a"));
    h.disk.set_everything(Some(beside(false)));
    want(cx, true);
    assert_eq!(h.disk.size_calls(), [], "it knows names alone");
    want(cx, false);
    h.disk.set_everything(Some(beside(true)));
    want(cx, true);
    // The folder on screen, and each that opens after it.
    assert_eq!(h.disk.size_calls(), [sized("C:\\a")]);
    assert!(h.go(cx, "C:\\b"));
    assert_eq!(h.disk.size_calls(), [sized("C:\\a"), sized("C:\\b")]);
}

#[gpui_kit::test]
fn a_search_runs_as_typed_where_everything_answers_all_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.set_everything(Some(beside(false)));
    want(cx, true);
    // It reads filters and paths whatever the service does, which is older than the app here and has no drive.
    h.run(cx, |e: &mut Explorer, cx| {
        let outdated = SearchIndex {
            on: true,
            outdated: true,
            ..SearchIndex::default()
        };
        e.set_search_index(Some(outdated), cx);
    });
    assert!(as_typed(&h, cx, "report ext:pdf", "C:\\a"));
    assert!(!as_typed(&h, cx, "report", "D:\\"));
    // Tags and comments are Glint's own.
    assert!(!as_typed(&h, cx, "report tag:work", "C:\\a"));
}
