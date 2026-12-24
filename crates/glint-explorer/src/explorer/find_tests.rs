//! Headless tests of searching by name: a fake disk behind the same `Source` the app uses. The fake either
//! looks through its folders (fd's way, or the index's when the test says it has the drive) or lets a test say what
//! a search says, when it says it.

use super::fake::*;
use super::find::SLOW_WITHOUT_INDEX;
use super::find_types::{FindOptions, Matching};
use super::*;
use crate::testing;
use glint_model::entries::{Sort, SortKey};
use glint_model::location::{Location, Place};
use glint_model::store::SavedSearch;
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

fn rig(cx: &mut TestAppContext) -> Rig {
    let (explorer, disk, events) = explorer_on_disk(cx);
    Rig { explorer, disk, events }
}

#[gpui_kit::test]
fn a_better_name_that_a_search_does_not_find_is_taken_all_the_same(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let rig = rig(cx);
    let files = ["report.pdf", "report (1).pdf", "plan (1).pdf"];
    rig.disk
        .folder("C:\\a", files.map(|name| file("C:\\a", name, 10, 1)).into());
    rig.go(cx, "C:\\a");
    rig.find(cx, "(1)");
    let better = |cx: &mut TestAppContext, name: &str| {
        let path = Path::new("C:\\a").join(name);
        let task = rig
            .explorer
            .update(cx, |e, cx| e.better_names(e.active_tab_id(), &path, cx));
        let ideas = cx.foreground_executor().block_test(task);
        Vec::from_iter(ideas.into_iter().map(|idea| idea.name))
    };
    assert_eq!(better(cx, "plan (1).pdf"), ["plan.pdf"]);
    assert_eq!(better(cx, "report (1).pdf"), [""; 0]);
}

/// `C:\` with folders `a` and `b`; reports in both, an Arabic name in `b`, a hidden one in `a`.
fn reports(disk: &FakeDisk) {
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
    disk.folder(
        "C:\\a",
        vec![
            file("C:\\a", "report.pdf", 10, 1),
            file("C:\\a", "notes.md", 20, 2),
            hidden("C:\\a", "report-secret.txt"),
        ],
    );
    disk.folder(
        "C:\\b",
        vec![
            file("C:\\b", "report2.pdf", 30, 3),
            file("C:\\b", "تقرير السنة.pdf", 40, 4),
            file("C:\\b", "other.txt", 50, 5),
        ],
    );
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Rig {}

impl Rig {
    /// Searches the active tab and waits for the search to end.
    fn find(&self, cx: &mut TestAppContext, query: &str) {
        let task = self
            .explorer
            .update(cx, |e, cx| e.run_find(query, &Wider::default(), cx));
        cx.foreground_executor().block_test(task);
    }

    /// Starts a search and lets what is ready happen, without waiting for it to end.
    fn start(&self, cx: &mut TestAppContext, query: &str) -> gpui_kit::Task<()> {
        let task = self
            .explorer
            .update(cx, |e, cx| e.run_find(query, &Wider::default(), cx));
        cx.run_until_parked();
        task
    }

    fn found_events(&self) -> Vec<FindNotice> {
        self.events
            .borrow()
            .iter()
            .filter_map(|e| match e {
                ExplorerEvent::Find(notice) => Some(notice.clone()),
                _ => None,
            })
            .collect()
    }
}

fn found(dir: &str, names: &[&str]) -> Vec<glint_model::entries::FileEntry> {
    names.iter().map(|name| file(dir, name, 1, 1)).collect()
}

fn finished(count: usize) -> Found {
    Found::Finished {
        count,
        elapsed: 3.0,
        limited: false,
        fuzzy: false,
    }
}

#[gpui_kit::test]
fn a_search_looks_below_the_folder_and_shows_what_it_finds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "report");
    // Below the folder, hidden ones left out, named as found; sorted as the list is (folders first, then name).
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"]);
    let run = r.run_of(cx).expect("a search is shown");
    assert!(!run.running && run.error.is_none() && !run.caveats.limited && !run.caveats.fuzzy);
    assert_eq!(
        (run.query.as_str(), &run.scope, run.engine),
        ("report", &Location::parse("C:\\"), Some(FindEngine::Fd))
    );
    assert_eq!(run.entries.len(), 2);
    assert_eq!(
        run.skipped,
        [
            NotSearched::Named("node_modules".into()),
            NotSearched::Named(".git".into())
        ],
        "Settings' folders to skip are what it didn't look in"
    );
    // What the engine was asked: the tab's lane, the folder, Settings' options.
    let call = r.disk.finds().pop().expect("a search was started");
    assert_eq!(
        (call.lane.as_str(), call.roots.as_slice()),
        ("tab1", ["C:\\".to_string()].as_slice())
    );
    assert_eq!(
        call.options,
        FindOptions {
            hidden: false,
            respect_ignore: false,
            exclude: vec!["node_modules".into(), ".git".into()],
            max_results: Some(50_000),
            matching: Matching {
                fuzzy: true,
                rank: true,
                marks: true,
            },
        }
    );
    // The tab shows the search, not the folder: its columns are the search's, nothing is selected.
    r.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert!(tab.selection.is_empty());
        assert!(tab.view_key().starts_with("find:"));
        assert_eq!(
            tab.columns,
            [
                glint_model::columns::ColumnId::Modified,
                glint_model::columns::ColumnId::Size
            ]
        );
    });
}

#[gpui_kit::test]
fn a_selection_dropped_in_a_searchs_results_comes_back_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "report");
    let rows = r.read(cx, |e| e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default());
    r.run(cx, |e, cx| e.select_all(&rows, cx));
    r.run(cx, |e, cx| e.select_only(None, cx));
    r.run(cx, Explorer::reselect);
    assert_eq!(r.selected(cx), ["report.pdf", "report2.pdf"]);
    // It is of those results alone, though another search finds one of the two.
    r.run(cx, |e, cx| e.select_only(None, cx));
    r.find(cx, "report2");
    r.run(cx, Explorer::reselect);
    assert_eq!(r.selected(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn results_come_in_as_the_search_streams_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let live = r.disk.live_find("rep");
    let waiting = r.start(cx, "rep");
    // Running, nothing yet: the list shows its searching state.
    let run = r.run_of(cx).expect("a search is shown");
    assert!(run.running && run.entries.is_empty() && run.engine.is_none());
    assert_eq!(r.names(cx), Vec::<String>::new());

    live.try_send(Found::Started {
        engine: FindEngine::Index,
    })
    .expect("open");
    live.try_send(Found::Entries(found("C:\\a", &["report.pdf", "repo.txt"])))
        .expect("open");
    cx.run_until_parked();
    let run = r.run_of(cx).expect("a search is shown");
    assert!(run.running, "still searching");
    assert_eq!(run.engine, Some(FindEngine::Index));
    assert_eq!(r.names(cx), ["repo.txt", "report.pdf"]);

    // The next batch adds to them, and the search ends 40 ms after it started, by the executor's clock.
    cx.executor().advance_clock(Duration::from_millis(40));
    live.try_send(Found::Entries(found("C:\\b", &["report2.pdf"])))
        .expect("open");
    live.try_send(Found::Finished {
        count: 3,
        elapsed: 5.0,
        limited: true,
        fuzzy: false,
    })
    .expect("open");
    cx.run_until_parked();
    let run = r.run_of(cx).expect("a search is shown");
    assert!(!run.running && run.caveats.limited && !run.caveats.fuzzy);
    assert_eq!(run.elapsed, Duration::from_millis(40));
    assert_eq!(r.names(cx), ["repo.txt", "report.pdf", "report2.pdf"]);
    // The task the caller holds resolves when the search ends.
    cx.foreground_executor().block_test(waiting);
}

#[gpui_kit::test]
fn nothing_found_is_a_finished_search_with_no_entries_and_close_matches_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "zzz");
    let run = r.run_of(cx).expect("a search is shown");
    assert!(!run.running && run.entries.is_empty() && run.error.is_none());
    assert_eq!(r.names(cx), Vec::<String>::new());

    // The box holds the words, as when they are typed.
    r.explorer.update(cx, |e, cx| e.set_filter("repotr", None, cx));
    let live = r.disk.live_find("repotr");
    let waiting = r.start(cx, "repotr");
    live.try_send(Found::Started {
        engine: FindEngine::Index,
    })
    .expect("open");
    live.try_send(Found::Entries(found("C:\\a", &["report.pdf"])))
        .expect("open");
    live.try_send(Found::Finished {
        count: 1,
        elapsed: 2.0,
        limited: false,
        fuzzy: true,
    })
    .expect("open");
    cx.foreground_executor().block_test(waiting);
    let run = r.run_of(cx).expect("a search is shown");
    assert!(run.caveats.fuzzy, "the index looked again with typos allowed");
    assert_eq!(r.names(cx), ["report.pdf"]);
    // Other words narrow them, until they are searched for.
    r.explorer.update(cx, |e, cx| e.set_filter("repotr x", None, cx));
    assert_eq!(r.names(cx), Vec::<String>::new());
    // A filter without its value is no other word yet, and searching again keeps what is listed until the answer.
    r.explorer.update(cx, |e, cx| e.set_filter("repotr ext:", None, cx));
    assert_eq!(r.names(cx), ["report.pdf"]);
    let live = r.disk.live_find("repotr");
    let waiting = r.start(cx, "repotr");
    assert_eq!(r.names(cx), ["report.pdf"]);
    drop(live);
    cx.foreground_executor().block_test(waiting);
    assert_eq!(r.names(cx), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_search_that_fails_shows_its_error_with_nothing_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    // core refuses the query outright
    r.disk.refuse_next_find("Type part of a file name to search for");
    r.find(cx, "ext:");
    let run = r.run_of(cx).expect("a search is shown");
    assert!(!run.running && run.entries.is_empty());
    assert_eq!(fd_said(&run), Some("Type part of a file name to search for"));

    // fd fails halfway: what it found is dropped, the error stays through the end.
    let live = r.disk.live_find("half");
    let waiting = r.start(cx, "half");
    live.try_send(Found::Entries(found("C:\\a", &["report.pdf"])))
        .expect("open");
    live.try_send(Found::Error(glint_core::find::Error::Fd("fd stopped".into())))
        .expect("open");
    live.try_send(finished(0)).expect("open");
    cx.foreground_executor().block_test(waiting);
    let run = r.run_of(cx).expect("a search is shown");
    assert_eq!(fd_said(&run), Some("fd stopped"));
    assert!(run.entries.is_empty() && !run.running);
}

/// Core says nothing after a search's error (instant search stopping partway, say), and the stream may stay open
/// a while: the error alone ends the search, which shows as failed, not as running or finished.
#[gpui_kit::test]
fn a_search_ends_failed_at_its_error_without_a_finish(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let live = r.disk.live_find("half");
    let waiting = r.start(cx, "half");
    live.try_send(Found::Entries(found("C:\\a", &["report.pdf"])))
        .expect("open");
    live.try_send(Found::Error(glint_core::find::Error::Panicked))
        .expect("open");
    cx.run_until_parked();
    let run = r.run_of(cx).expect("a search is shown");
    assert!(!run.running, "the error ends the search");
    assert!(matches!(
        run.error.as_deref(),
        Some(FindError::Find(glint_core::find::Error::Panicked))
    ));
    assert!(run.entries.is_empty(), "what it found goes with it");
    assert!(live.try_send(finished(1)).is_err(), "nothing after the error is read");
    cx.foreground_executor().block_test(waiting);
}

/// A run keeps why its search failed, which is worded in the interface's language when it is shown.
#[test]
fn why_a_search_failed_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let said = speaking(Language::Pseudo, || {
        [FindError::NotReady, FindError::Find(glint_core::find::Error::NoQuery)].map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
}

#[gpui_kit::test]
fn arabic_names_are_found_and_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "تقرير");
    assert_eq!(r.names(cx), ["تقرير السنة.pdf"]);
    let run = r.run_of(cx).expect("a search is shown");
    assert_eq!(run.query, "تقرير");
    // Two words of a name, in either order, with a Latin one beside.
    r.find(cx, "السنة pdf");
    assert_eq!(r.names(cx), ["تقرير السنة.pdf"]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_newer_query_replaces_the_older_search_and_its_late_words_are_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let old = r.disk.live_find("old");
    let new = r.disk.live_find("new");
    let first = r.start(cx, "old");
    old.try_send(Found::Entries(found("C:\\a", &["old1.txt"])))
        .expect("open");
    cx.run_until_parked();
    assert_eq!(r.names(cx), ["old1.txt"]);
    let first_id = r.run_of(cx).expect("a search").id;

    let second = r.start(cx, "new");
    let run = r.run_of(cx).expect("a search is shown");
    assert_eq!(run.query, "new");
    assert_ne!(run.id, first_id, "each search has its own number");
    // The older one was replaced, not left to run on in the background.
    assert!(
        old.try_send(Found::Entries(found("C:\\a", &["old2.txt"]))).is_err(),
        "nobody reads the older stream"
    );
    cx.foreground_executor().block_test(first);

    new.try_send(Found::Entries(found("C:\\b", &["new1.txt"])))
        .expect("open");
    new.try_send(finished(1)).expect("open");
    cx.foreground_executor().block_test(second);
    assert_eq!(r.names(cx), ["new1.txt"]);
    assert!(!r.run_of(cx).expect("a search is shown").running);
    // Core replaces the older search in the lane itself: no cancel was needed.
    assert_eq!(r.disk.cancelled(), Vec::<String>::new());
    assert_eq!(r.disk.finds().len(), 2);
}

#[gpui_kit::test]
fn searching_the_same_folder_again_keeps_the_old_results_until_the_first_new_ones_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "report");
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"]);

    // F5 with results showing: the same search again.
    let live = r.disk.live_find("report");
    let waiting = r.run(cx, Explorer::rerun_find);
    assert!(r.run_of(cx).expect("a search").running);
    assert_eq!(
        r.names(cx),
        ["report.pdf", "report2.pdf"],
        "still the last results while it runs"
    );
    assert_eq!(
        r.run_of(cx).expect("a search").engine,
        Some(FindEngine::Fd),
        "and the engine that answered last"
    );
    live.try_send(Found::Entries(found("C:\\a", &["report-new.pdf"])))
        .expect("open");
    cx.run_until_parked();
    assert_eq!(r.names(cx), ["report-new.pdf"], "the first new ones replace them");
    live.try_send(finished(1)).expect("open");
    cx.foreground_executor().block_test(waiting);

    // A search that finds nothing new empties the list.
    let live = r.disk.live_find("report");
    let waiting = r.run(cx, Explorer::rerun_find);
    live.try_send(finished(0)).expect("open");
    cx.foreground_executor().block_test(waiting);
    assert_eq!(r.names(cx), Vec::<String>::new());

    // Another scope starts empty.
    r.find(cx, "report");
    let task = r.run(cx, |e, cx| {
        e.run_find("report", &Wider::in_scope(Location::from_path("C:\\b")), cx)
    });
    cx.foreground_executor().block_test(task);
    assert_eq!(r.names(cx), ["report2.pdf"]);
    assert_eq!(r.run_of(cx).expect("a search").scope, Location::parse("C:\\b"));
}

#[gpui_kit::test]
fn a_long_list_waits_for_small_batches_but_the_end_shows_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let live = r.disk.live_find("many");
    let waiting = r.start(cx, "many");
    let batch = |from: usize, n: usize| -> Vec<_> {
        (from..from + n)
            .map(|i| file("C:\\a", &format!("many{i:05}.txt"), 1, 1))
            .collect()
    };
    live.try_send(Found::Entries(batch(0, 3_000))).expect("open");
    cx.run_until_parked();
    let shown = |r: &Rig, cx: &TestAppContext| r.run_of(cx).expect("a search").entries.len();
    assert_eq!(shown(&r, cx), 3_000);
    // 100 more is under a quarter of what shows: it waits, so the list isn't copied for every batch.
    live.try_send(Found::Entries(batch(3_000, 100))).expect("open");
    cx.run_until_parked();
    assert_eq!(shown(&r, cx), 3_000);
    // A big one carries the waiting ones along.
    live.try_send(Found::Entries(batch(3_100, 1_000))).expect("open");
    cx.run_until_parked();
    assert_eq!(shown(&r, cx), 4_100);
    // Of tens of thousands, as many as show wait. Then the end: everything shows.
    live.try_send(Found::Entries(batch(4_100, 46_000))).expect("open");
    cx.run_until_parked();
    live.try_send(Found::Entries(batch(50_100, 20_000))).expect("open");
    cx.run_until_parked();
    assert_eq!(shown(&r, cx), 50_100);
    live.try_send(finished(70_100)).expect("open");
    cx.foreground_executor().block_test(waiting);
    assert_eq!(shown(&r, cx), 70_100);
    assert!(!r.run_of(cx).expect("a search").running);
}

/// `n` files of `C:\\a` named with the numbers from `from`, the last first: the list puts them in order.
fn numbered(from: usize, n: usize) -> Vec<glint_model::entries::FileEntry> {
    (from..from + n)
        .rev()
        .map(|i| file("C:\\a", &format!("many{i:05}.txt"), 1, 1))
        .collect()
}

/// More than is put in order on the spot: what is listed stays in order while what comes next is put in its place.
/// The list went back to the order the search found things in at every batch.
#[gpui_kit::test]
fn a_long_list_stays_in_order_while_the_search_adds_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let live = r.disk.live_find("many");
    let waiting = r.start(cx, "many");
    live.try_send(Found::Entries(numbered(6_000, 6_000))).expect("open");
    cx.run_until_parked();
    let drawn = rows_drawn(&r.explorer, cx);
    live.try_send(Found::Entries(numbered(0, 6_000))).expect("open");
    cx.run_until_parked();
    live.try_send(finished(12_000)).expect("open");
    cx.foreground_executor().block_test(waiting);
    cx.run_until_parked();
    assert_eq!(drawn.borrow().last().map(Vec::len), Some(12_000));
    // Searched again, it shows these until the first new ones are in order.
    let live = r.disk.live_find("many");
    let waiting = r.start(cx, "many");
    live.try_send(Found::Entries(numbered(0, 7_000))).expect("open");
    live.try_send(finished(7_000)).expect("open");
    cx.foreground_executor().block_test(waiting);
    cx.run_until_parked();
    assert_eq!(drawn.borrow().last().map(Vec::len), Some(7_000));
    assert!(drawn.borrow().iter().all(|names| names.is_sorted()));
}

/// What comes while a long list is put in order waits for it. Taken in at once, it threw that work away, and a search
/// that found things faster than they were put in order showed none of them in order before its end.
#[gpui_kit::test]
fn what_a_search_finds_meanwhile_waits_for_the_rows_being_put_in_order(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let found = |cx: &TestAppContext| r.run_of(cx).map_or(0, |run| run.entries.len());
    let listed = |cx: &TestAppContext| r.read(cx, |e| e.active_tab().map_or(0, |tab| tab.rows.len()));
    // One task at a time: the search has a batch, whose rows can't be in order yet, as the next one comes.
    let taken_in = |cx: &TestAppContext, all| {
        while found(cx) < all {
            assert!(cx.executor().tick(), "the batch is taken in");
        }
    };
    // What is found, and what of it the list shows, at every change.
    let steps = |cx: &TestAppContext| {
        let mut steps = Vec::new();
        while cx.executor().tick() {
            let now = (found(cx), listed(cx));
            if steps.last() != Some(&now) {
                steps.push(now);
            }
        }
        steps
    };
    let live = r.disk.live_find("many");
    let waiting = r.start(cx, "many");
    live.try_send(Found::Entries(numbered(0, 6_000))).expect("open");
    taken_in(cx, 6_000);
    assert_eq!(
        listed(cx),
        6_000,
        "with nothing listed yet, the first show as they came"
    );
    cx.run_until_parked();
    live.try_send(Found::Entries(numbered(6_000, 6_000))).expect("open");
    taken_in(cx, 12_000);
    live.try_send(Found::Entries(numbered(12_000, 6_000))).expect("open");
    assert_eq!(
        steps(cx),
        [(12_000, 6_000), (12_000, 12_000), (18_000, 12_000), (18_000, 18_000)]
    );
    // The last of it doesn't: rows without it would be replaced as soon as they show.
    live.try_send(Found::Entries(numbered(18_000, 6_000))).expect("open");
    taken_in(cx, 24_000);
    live.try_send(Found::Entries(numbered(24_000, 6_000))).expect("open");
    live.try_send(finished(30_000)).expect("open");
    drop(live);
    assert_eq!(steps(cx), [(24_000, 18_000), (30_000, 18_000), (30_000, 30_000)]);
    cx.foreground_executor().block_test(waiting);
}

/// A big folder's rows can still be on their way as a search starts in it. What it finds doesn't wait for them.
#[gpui_kit::test]
fn a_new_search_does_not_wait_for_the_rows_of_the_list_before_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.folder("C:\\a", numbered(0, 6_000));
    r.go(cx, "C:\\a");
    let newest_first = Sort {
        key: SortKey::Modified,
        desc: true,
    };
    let waits = |e: &Explorer| e.active_tab().is_some_and(|tab| tab.rows_on_their_way().is_some());
    let (folder, search) = r.explorer.update(cx, |e, cx| {
        e.set_sort(newest_first, cx);
        let folder = waits(e);
        e.run_find("many", &Wider::default(), cx).detach();
        (folder, waits(e))
    });
    assert!(folder && !search);
}

#[gpui_kit::test]
fn leaving_the_results_cancels_a_running_search_and_shows_the_folder_with_the_filter_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\a");
    r.run(cx, |e, cx| e.set_filter("report", None, cx));
    let live = r.disk.live_find("report");
    let _waiting = r.start(cx, "report");
    assert!(r.run_of(cx).expect("a search").running);

    r.run(cx, |e, cx| e.leave_find(None, cx));
    assert_eq!(r.disk.cancelled(), ["tab1"]);
    assert!(r.run_of(cx).is_none());
    // The folder is back (read again), narrowed by the text still in the box.
    assert_eq!(r.names(cx), ["report.pdf"]);
    r.read(cx, |e| assert_eq!(e.active_tab().expect("a tab").filter, "report"));
    assert!(r.disk.listed().len() >= 2, "the folder was read again");
    assert!(
        live.try_send(Found::Entries(found("C:\\a", &["late.txt"]))).is_err(),
        "nobody reads it any more"
    );
    // Leaving when nothing is shown does nothing.
    r.run(cx, |e, cx| e.leave_find(None, cx));
    assert_eq!(r.disk.cancelled().len(), 1);
}

#[gpui_kit::test]
fn clearing_the_search_cancels_it_and_empties_the_filter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\a");
    r.run(cx, |e, cx| e.set_filter("report", None, cx));
    let _live = r.disk.live_find("report");
    let _waiting = r.start(cx, "report");
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.disk.cancelled(), ["tab1"]);
    assert!(r.run_of(cx).is_none());
    assert_eq!(r.names(cx), ["notes.md", "report.pdf"]);
    r.read(cx, |e| assert_eq!(e.active_tab().expect("a tab").filter, ""));

    // A finished search has nothing to cancel.
    r.find(cx, "notes");
    r.run(cx, Explorer::clear_find);
    assert_eq!(r.disk.cancelled().len(), 1);
    // And an empty query is clearing.
    r.find(cx, "notes");
    r.run(cx, |e, cx| e.run_find("  ", &Wider::default(), cx).detach());
    assert!(r.run_of(cx).is_none());
}

#[gpui_kit::test]
fn leaving_the_folder_closing_the_tab_and_making_something_new_cancel_a_running_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");

    // Going to another folder.
    let _a = r.disk.live_find("one");
    let _waiting = r.start(cx, "one");
    r.go(cx, "C:\\b");
    assert_eq!(r.disk.cancelled(), ["tab1"]);
    assert!(r.run_of(cx).is_none(), "the search went with the folder");
    assert!(r.events.borrow().contains(&ExplorerEvent::FindDropped {
        tab: TabId(1),
        was_running: true
    }));

    // Closing the tab: its lane, not another's.
    r.run(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    cx.run_until_parked();
    let second = r.read(cx, Explorer::active_tab_id);
    assert_ne!(second, TabId(1));
    let _b = r.disk.live_find("two");
    let _waiting2 = r.start(cx, "two");
    r.run(cx, |e, cx| e.close_tab(None, cx));
    assert_eq!(r.disk.cancelled(), ["tab1".to_string(), second.to_string()]);
    assert!(r.events.borrow().contains(&ExplorerEvent::TabClosed {
        tab: second,
        find_running: true
    }));

    // New folder puts something in the folder: the search ends first.
    r.go(cx, "C:\\a");
    let _c = r.disk.live_find("three");
    let _waiting3 = r.start(cx, "three");
    let task = r.explorer.update(cx, |e, cx| e.new_item(NewItem::Folder, cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(r.disk.cancelled().len(), 3);
    assert!(r.run_of(cx).is_none());
    r.read(cx, |e| {
        assert!(
            e.active_tab().expect("a tab").renaming.is_some(),
            "the new folder is being named"
        );
    });
}

#[gpui_kit::test]
fn stop_cancels_the_search_and_keeps_what_it_found_once_it_says_it_ended(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let live = r.disk.live_find("rep");
    let waiting = r.start(cx, "rep");
    live.try_send(Found::Entries(found("C:\\a", &["report.pdf"])))
        .expect("open");
    cx.run_until_parked();
    r.explorer.update(cx, |e, _| e.stop_find());
    assert_eq!(r.disk.cancelled(), ["tab1"]);
    // Core ends a stopped search with its usual last word.
    live.try_send(finished(1)).expect("the stream is still read");
    cx.foreground_executor().block_test(waiting);
    let run = r.run_of(cx).expect("the results stay");
    assert!(!run.running);
    assert_eq!(r.names(cx), ["report.pdf"]);
    // Stop with nothing running does nothing.
    r.explorer.update(cx, |e, _| e.stop_find());
    assert_eq!(r.disk.cancelled().len(), 1);
}

#[gpui_kit::test]
fn a_search_from_this_pc_looks_through_the_fixed_and_removable_drives(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    let drive = |path: &str, kind| Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    };
    r.disk.set_drives(vec![
        drive("C:\\", DriveKind::Fixed),
        drive("D:\\", DriveKind::Removable),
        drive("E:\\", DriveKind::Cdrom),
        drive("Z:\\", DriveKind::Network),
    ]);
    r.run(cx, |e, cx| e.refresh_drives(cx).detach());
    r.go(cx, "");
    r.find(cx, "report");
    let call = r.disk.finds().pop().expect("a search was started");
    assert_eq!(call.roots, ["C:\\", "D:\\"]);
    assert_eq!(r.run_of(cx).expect("a search").scope, Location::parse(""));
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"]);
}

#[gpui_kit::test]
fn the_index_answers_when_it_has_the_drive_and_fd_walks_otherwise(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "report");
    assert_eq!(r.run_of(cx).expect("a search").engine, Some(FindEngine::Fd));

    r.disk.set_search_index(Some(SearchIndex {
        on: true,
        ready: vec!["C:".into()],
        ..Default::default()
    }));
    r.find(cx, "report");
    assert_eq!(r.run_of(cx).expect("a search").engine, Some(FindEngine::Index));
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"], "the same names either way");
}

#[gpui_kit::test]
fn settings_decide_the_options_and_a_wider_search_overrides_them_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    cx.update(|cx| {
        crate::state::update(cx, |s| {
            s.show_hidden = true;
            s.find_respect_ignore = true;
            s.find_max_results = Some(1);
            s.find_exclusions = vec!["target".into()];
        });
    });
    r.find(cx, "report");
    let call = r.disk.finds().pop().expect("a search was started");
    assert!(call.options.hidden && call.options.respect_ignore);
    assert_eq!(call.options.max_results, Some(1));
    assert_eq!(call.options.exclude, ["target"]);
    let run = r.run_of(cx).expect("a search");
    assert_eq!(
        run.skipped,
        [NotSearched::Named("target".into()), NotSearched::GitIgnored]
    );
    assert!(run.caveats.limited, "stopped at the result limit");
    assert_eq!(run.entries.len(), 1);

    let wider = Wider::in_scope(Location::from_path("C:\\"))
        .without_limit()
        .skipping_nothing();
    let task = r.run(cx, |e, cx| e.run_find("report", &wider, cx));
    cx.foreground_executor().block_test(task);
    // F5 asks for the same, and what is selected stays so. Other words are another search.
    let report = Path::new("C:\\a\\report.pdf");
    r.run(cx, |e, cx| e.select_only(Some(report), cx));
    for (query, selected) in [("report", vec!["report.pdf"]), ("report2", vec![])] {
        let task = r.run(cx, |e, cx| match query {
            "report" => e.rerun_find(cx),
            other => e.run_find(other, &wider, cx),
        });
        cx.foreground_executor().block_test(task);
        assert_eq!(r.selected(cx), selected, "{query}");
    }
    let task = r.run(cx, |e, cx| e.run_find("report", &wider, cx));
    cx.foreground_executor().block_test(task);
    let mut calls = r.disk.finds();
    let call = calls.pop().expect("a search was started");
    assert!(calls.iter().rev().take(3).all(|other| other.options == call.options));
    assert_eq!(call.options.max_results, None);
    assert!(!call.options.respect_ignore && call.options.exclude.is_empty());
    assert_eq!(r.run_of(cx).expect("a search").skipped, []);
    assert_eq!(
        r.run_of(cx).expect("a search").entries.len(),
        3,
        "hidden ones too, now that hidden items show"
    );
}

/// A command would reach it unseen.
#[gpui_kit::test]
fn what_isnt_found_again_is_no_longer_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.find(cx, "report");
    let [first, second] = ["C:\\a\\report.pdf", "C:\\b\\report2.pdf"].map(Path::new);
    let again = |cx: &mut TestAppContext| {
        let task = r.run(cx, Explorer::rerun_find);
        cx.foreground_executor().block_test(task);
    };
    r.run(cx, |e, cx| {
        e.select_only(Some(first), cx);
        e.toggle_selected(second, cx);
    });
    again(cx);
    assert_eq!(r.selected(cx), ["report.pdf", "report2.pdf"]);
    r.disk.folder("C:\\b", vec![file("C:\\b", "other.txt", 50, 5)]);
    again(cx);
    let selection = r.read(cx, |e| e.active_tab().expect("a tab").selection.clone());
    assert_eq!(selection.iter().collect::<Vec<_>>(), [first]);
    assert_eq!(selection.focus(), Some(first));
    // The keyboard's place alone, too.
    r.run(cx, |e, cx| e.toggle_selected(first, cx));
    r.disk.folder("C:\\a", Vec::new());
    again(cx);
    let focus = r.read(cx, |e| e.active_tab()?.selection.focus().map(Path::to_path_buf));
    assert_eq!(focus, None);
}

#[gpui_kit::test]
fn nothing_is_searched_below_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, glint_model::paths::RECYCLE_BIN);
    let task = r.run(cx, |e, cx| e.run_find("report", &Wider::default(), cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(r.found_events(), [FindNotice::NothingBelowRecycleBin]);
    assert_eq!(r.disk.finds(), []);
    assert!(r.run_of(cx).is_none());
}

/// They list files of many folders, and have none below them. Enter only keeps them narrowed.
#[gpui_kit::test]
fn nothing_is_searched_below_the_gallery_and_recent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    for place in [glint_model::paths::GALLERY, glint_model::paths::RECENT] {
        r.disk.folder(place, vec![file("C:\\a", "beach.jpg", 1, 1)]);
        r.go(cx, place);
        r.run(cx, |e, cx| e.set_filter("zzz", None, cx));
        r.find(cx, "zzz");
        assert_eq!(r.disk.finds(), [], "{place}");
        assert!(r.run_of(cx).is_none(), "{place}");
        assert_eq!(r.names(cx), Vec::<String>::new(), "{place}");
    }
    // A drive typed there is searched as from anywhere else.
    r.find(cx, "report D:\\");
    assert_eq!(r.run_of(cx).expect("a search").scope, Location::parse("D:\\"));
    // Bug: these results stayed for other words, though nothing was searched for them.
    r.run(cx, |e, cx| e.set_filter("beach", None, cx));
    r.find(cx, "beach");
    assert!(r.run_of(cx).is_none());
    assert_eq!(r.names(cx), ["beach.jpg"]);
}

/// Bug: what was found went away while a filter was being typed behind the words, and the page said that nothing was named
/// like them.
#[gpui_kit::test]
fn results_wait_for_a_filter_that_is_being_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.disk.folder(
        "C:\\a",
        vec![
            file("C:\\a", "report.pdf", 5, 1),
            file("C:\\a", "old report.txt", 50, 1),
        ],
    );
    r.go(cx, "C:\\a");
    let typed = |cx: &mut TestAppContext, text: &str| {
        r.run(cx, |e, cx| e.set_filter(text, None, cx));
        let mut names = r.names(cx);
        names.sort();
        names
    };
    let both = ["old report.txt", "report.pdf"];
    r.find(cx, "report");
    assert_eq!(typed(cx, "report"), both);
    for unfinished in ["report size:", "report size:>", "report label:", "report dm:"] {
        assert_eq!(typed(cx, unfinished), both, "{unfinished}");
    }
    assert_eq!(typed(cx, "report size:>20"), ["old report.txt"]);
}

#[gpui_kit::test]
fn a_drive_path_typed_outside_the_folder_searches_that_drive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.disk.folder("D:\\", vec![file("D:\\", "photos report.txt", 1, 1)]);
    r.go(cx, "C:\\a");
    r.find(cx, "report D:\\");
    let call = r.disk.finds().pop().expect("a search was started");
    assert_eq!(call.roots, ["D:\\"]);
    assert_eq!(r.run_of(cx).expect("a search").scope, Location::parse("D:\\"));
}

#[gpui_kit::test]
fn a_search_runs_as_typed_only_where_the_index_alone_answers_in_milliseconds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\a");
    let can = |r: &Rig, cx: &mut TestAppContext, query: &str, path: &str| {
        r.explorer
            .read_with(cx, |e, cx| e.finds_as_typed(query, &Location::parse(path), cx))
    };
    // Not known yet: nothing is the index's alone.
    assert!(!can(&r, cx, "report", "C:\\a"));

    r.run(cx, |e, cx| e.set_search_index(Some(indexed(&["C:"])), cx));
    assert!(can(&r, cx, "report", "C:\\a"));
    assert!(can(&r, cx, "report", "c:\\a"));
    assert!(!can(&r, cx, "report", "D:\\x"), "a drive the index hasn't read");
    // A path typed outside the folder moves the search to its drive.
    assert!(!can(&r, cx, "report D:\\", "C:\\a"));
    assert!(can(&r, cx, "report c:\\users", "C:\\a"));
    // What photos, videos and songs say is read from each file: Enter.
    assert!(!can(&r, cx, "holiday width:>1000", "C:\\a"));
    // .gitignore rules are fd's alone.
    cx.update(|cx| crate::state::update(cx, |s| s.find_respect_ignore = true));
    assert!(!can(&r, cx, "report", "C:\\a"));
    cx.update(|cx| crate::state::update(cx, |s| s.find_respect_ignore = false));
    // A service older than the app doesn't read filters or paths yet.
    r.run(cx, |e, cx| {
        e.set_search_index(
            Some(SearchIndex {
                outdated: true,
                ..indexed(&["C:"])
            }),
            cx,
        );
    });
    assert!(can(&r, cx, "report", "C:\\a"));
    assert!(!can(&r, cx, "report ext:pdf", "C:\\a"));
    assert!(!can(&r, cx, "src\\lib", "C:\\a"));
    // A stopped service answers nothing.
    r.run(cx, |e, cx| e.set_search_index(Some(SearchIndex::default()), cx));
    assert!(!can(&r, cx, "report", "C:\\a"));
}

#[gpui_kit::test]
fn this_pc_is_searched_as_typed_when_every_searched_drive_is_indexed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let drive = |path: &str, kind| Drive {
        path: path.into(),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total: 100,
        free: 50,
    };
    r.disk.set_drives(vec![
        drive("C:\\", DriveKind::Fixed),
        drive("D:\\", DriveKind::Removable),
        drive("Z:\\", DriveKind::Network),
    ]);
    r.run(cx, |e, cx| e.refresh_drives(cx).detach());
    let can = |r: &Rig, cx: &mut TestAppContext| {
        r.explorer
            .read_with(cx, |e, cx| e.finds_as_typed("report", &Location::parse(""), cx))
    };
    r.run(cx, |e, cx| e.set_search_index(Some(indexed(&["C:"])), cx));
    assert!(!can(&r, cx), "D: isn't read yet");
    r.run(cx, |e, cx| e.set_search_index(Some(indexed(&["C:", "D:"])), cx));
    assert!(
        can(&r, cx),
        "the network drive isn't searched, so it needn't be indexed"
    );
}

#[gpui_kit::test]
fn finding_as_typed_asks_the_service_first_when_it_is_not_known_and_then_searches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.disk.set_search_index(Some(indexed(&["C:"])));
    r.run(cx, |e, cx| e.set_filter("report", None, cx));
    let task = r.explorer.update(cx, |e, cx| e.find_as_typed("report", cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(r.disk.index_asked(), 1);
    assert_eq!(r.run_of(cx).expect("it searched").engine, Some(FindEngine::Index));
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"]);

    // Known now: no new question, and a drive the index doesn't have is left to Enter.
    r.run(cx, Explorer::clear_find);
    r.disk.folder("D:\\", vec![]);
    r.go(cx, "D:\\");
    let before = r.disk.finds().len();
    let task = r.explorer.update(cx, |e, cx| e.find_as_typed("report", cx));
    cx.foreground_executor().block_test(task);
    assert_eq!(r.disk.index_asked(), 1);
    assert_eq!(r.disk.finds().len(), before);
}

#[gpui_kit::test]
fn finding_as_typed_does_nothing_if_the_box_moved_on_while_the_service_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.disk.set_search_index(Some(indexed(&["C:"])));
    r.run(cx, |e, cx| e.set_filter("rep", None, cx));
    let task = r.explorer.update(cx, |e, cx| e.find_as_typed("report", cx));
    cx.foreground_executor().block_test(task);
    assert!(r.run_of(cx).is_none(), "the box says \"rep\" now, not \"report\"");
}

#[gpui_kit::test]
fn a_saved_search_opens_its_folder_puts_its_query_in_the_box_and_searches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    let task = r.explorer.update(cx, |e, cx| {
        e.run_saved_search(
            SavedSearch {
                query: "report".into(),
                folder: Location::from_path("C:\\b"),
            },
            cx,
        )
    });
    cx.foreground_executor().block_test(task);
    r.read(cx, |e| {
        let tab = e.active_tab().expect("a tab");
        assert_eq!(tab.location, Location::parse("C:\\b"));
        assert_eq!(tab.filter, "report");
    });
    assert_eq!(r.run_of(cx).expect("a search").scope, Location::parse("C:\\b"));
    assert_eq!(r.names(cx), ["report2.pdf"]);

    // A folder that can't be opened: nothing is searched.
    let before = r.disk.finds().len();
    let task = r.explorer.update(cx, |e, cx| {
        e.run_saved_search(
            SavedSearch {
                query: "x".into(),
                folder: Location::from_path("C:\\gone"),
            },
            cx,
        )
    });
    cx.foreground_executor().block_test(task);
    assert_eq!(r.disk.finds().len(), before);
}

#[gpui_kit::test]
fn a_saved_search_of_every_drive_runs_from_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.disk.set_drives(vec![Drive {
        path: "C:\\".into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 1,
        free: 1,
    }]);
    r.run(cx, |e, cx| e.refresh_drives(cx).detach());
    r.go(cx, "C:\\a");
    let task = r.explorer.update(cx, |e, cx| {
        e.run_saved_search(
            SavedSearch {
                query: "report".into(),
                folder: Location::Place(Place::ThisPc),
            },
            cx,
        )
    });
    cx.foreground_executor().block_test(task);
    assert!(r.read(cx, |e| e.active_tab().is_some_and(Tab::is_this_pc)));
    assert_eq!(r.names(cx), ["report.pdf", "report2.pdf"]);
}

#[gpui_kit::test]
fn a_slow_search_without_the_index_offers_instant_search_once_when_it_could_be_turned_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.disk.set_search_index(Some(SearchIndex {
        can_turn_on: true,
        ..Default::default()
    }));
    // A quick one says nothing.
    r.find(cx, "report");
    assert_eq!(r.found_events(), []);
    // One that took over a second does.
    let live = r.disk.live_find("slow");
    let waiting = r.start(cx, "slow");
    live.try_send(Found::Started { engine: FindEngine::Fd }).expect("open");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(SLOW_WITHOUT_INDEX + Duration::from_millis(50));
    live.try_send(finished(0)).expect("open");
    cx.foreground_executor().block_test(waiting);
    cx.run_until_parked();
    assert_eq!(r.found_events(), [FindNotice::OfferInstantSearch]);
}

#[gpui_kit::test]
fn a_slow_search_does_not_offer_instant_search_when_it_is_already_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    reports(&r.disk);
    r.go(cx, "C:\\");
    r.disk.set_search_index(Some(indexed(&["D:"])));
    let live = r.disk.live_find("slow");
    let waiting = r.start(cx, "slow");
    live.try_send(Found::Started { engine: FindEngine::Fd }).expect("open");
    cx.run_until_parked();
    cx.executor()
        .advance_clock(SLOW_WITHOUT_INDEX + Duration::from_millis(50));
    live.try_send(finished(0)).expect("open");
    cx.foreground_executor().block_test(waiting);
    cx.run_until_parked();
    assert_eq!(r.found_events(), []);
}

mod in_comments {
    use super::*;
    use crate::explorer::tags::{Backend, Fut};
    use glint_model::groups::GroupBy;
    use glint_model::marks::{Marks, NotMarked};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::ThreadId;

    const BOND: &str = "C:\\ops\\bond0.conf";
    const NOTES: &str = "C:\\ops\\lacp-notes.txt";

    /// A marks backend over a map (by path in lower case): it logs each `read_marks` call's paths and the thread
    /// that ran it, and holds its answers back while its gate is shut.
    type Reads = Vec<(Vec<String>, ThreadId)>;

    struct FakeMarks {
        marks: Arc<Mutex<HashMap<String, Marks>>>,
        reads: Arc<Mutex<Reads>>,
        open: Arc<AtomicBool>,
    }

    impl FakeMarks {
        fn new(items: &[(&str, Marks)]) -> Arc<Self> {
            let fake = FakeMarks {
                marks: Arc::default(),
                reads: Arc::default(),
                open: Arc::new(AtomicBool::new(true)),
            };
            for (path, marks) in items {
                fake.put(path, marks.clone());
            }
            Arc::new(fake)
        }

        fn put(&self, path: &str, marks: Marks) {
            self.marks.lock().expect("lock").insert(path.to_lowercase(), marks);
        }

        fn calls(&self) -> Vec<Vec<String>> {
            self.reads
                .lock()
                .expect("lock")
                .iter()
                .map(|(paths, _)| paths.clone())
                .collect()
        }
    }

    impl Backend for FakeMarks {
        fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
            Box::pin(async move { Ok(vec![Vec::new(); paths.len()]) })
        }

        fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
            let (marks, reads, open) = (self.marks.clone(), self.reads.clone(), self.open.clone());
            Box::pin(async move {
                // Runs where core runs it: never the thread of the window.
                reads
                    .lock()
                    .expect("lock")
                    .push((paths.clone(), std::thread::current().id()));
                for _ in 0..3000 {
                    if open.load(Ordering::SeqCst) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                let known = marks.lock().expect("lock").clone();
                Ok(paths
                    .iter()
                    .map(|p| known.get(&p.to_lowercase()).cloned().unwrap_or_default())
                    .collect())
            })
        }
    }

    fn comment(text: &str) -> Marks {
        Marks {
            comment: Some(text.to_string()),
            ..Marks::default()
        }
    }

    /// `C:\ops` with a note named for the word, a file found by its comment, one found inside, and one nothing finds.
    fn marked(cx: &mut TestAppContext, items: &[(&str, Marks)]) -> (Rig, Arc<FakeMarks>) {
        // Core's runtime answers the reads on its own threads.
        cx.executor().allow_parking();
        let r = rig(cx);
        let fake = FakeMarks::new(items);
        let backend: Arc<dyn Backend> = fake.clone();
        cx.update(|cx| tags::init_with(cx, backend));
        r.disk.folder("C:\\", vec![folder("C:\\", "ops")]);
        r.disk.folder(
            "C:\\ops",
            vec![
                file("C:\\ops", "bond0.conf", 2, 2),
                file("C:\\ops", "lacp-notes.txt", 1, 1),
                file("C:\\ops", "other.txt", 3, 3),
                file("C:\\ops", "run.sh", 4, 4),
            ],
        );
        r.go(cx, "C:\\ops");
        (r, fake)
    }

    /// Types `query` in the box and searches names (what is inside files is left alone), the search saying what the
    /// test sends it.
    fn search(r: &Rig, cx: &mut TestAppContext, query: &str) -> (async_channel::Sender<Found>, gpui_kit::Task<()>) {
        let live = r.disk.live_find(query);
        let task = r.explorer.update(cx, |e, cx| {
            e.set_filter(query, None, cx);
            e.run_find(query, &Wider::default().names_only(), cx)
        });
        cx.run_until_parked();
        (live, task)
    }

    fn settle(cx: &mut TestAppContext, mut done: impl FnMut(&TestAppContext) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the marks never came");
    }

    /// Lets everything in flight land, for a test of what does not happen.
    fn idle(cx: &mut TestAppContext) {
        for _ in 0..30 {
            cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    impl Rig {
        /// The list's lines as words: a header as "# name (n)", a row by its name, a line under it as " text".
        fn lines(&self, cx: &TestAppContext) -> Vec<String> {
            self.read(cx, |e| {
                let rows = &e.active_tab().expect("a tab").rows;
                (0..rows.line_count())
                    .map(|line| match rows.line(line) {
                        Line::Row(i) => rows.get(i).map(|entry| entry.name.clone()).unwrap_or_default(),
                        Line::Header(_, header) => format!("# {} ({})", header.label, header.count),
                        Line::Hit(at) if at.more > 0 => format!("  +{}", at.more),
                        Line::Hit(at) => match rows.hit(at) {
                            Some((_, hit)) => {
                                let text: String = hit.parts.iter().map(|p| p.text.as_str()).collect();
                                match hit.line {
                                    Some(n) => format!("  {n}: {text}"),
                                    None => format!("  {text}"),
                                }
                            }
                            None => "  ?".to_string(),
                        },
                        Line::Blank => String::new(),
                    })
                    .collect()
            })
        }
    }

    fn batch(by: &[(&str, u8)], files: &[&str]) -> [Found; 2] {
        let marked = by.iter().map(|(path, bits)| (path.to_string(), *bits)).collect();
        let entries = files
            .iter()
            .map(|path| {
                let (dir, name) = path.rsplit_once('\\').expect("a path");
                file(dir, name, 1, 1)
            })
            .collect();
        [Found::Marked(marked), Found::Entries(entries)]
    }

    #[gpui_kit::test]
    fn a_file_found_by_its_comment_is_listed_after_the_names_with_the_line_that_holds_the_word(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let (r, fake) = marked(cx, &[(BOND, comment("bond over two NICs\nLACP rate fast\nend"))]);
        let (live, waiting) = search(&r, cx, "lacp");
        for event in batch(&[(BOND, 2)], &[NOTES, BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(2)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |cx| r.lines(cx).len() == 5);
        assert_eq!(
            r.lines(cx),
            [
                "# Names (1)",
                "lacp-notes.txt",
                "# In comments (1)",
                "bond0.conf",
                "  LACP rate fast"
            ],
            "the second line of the comment, not the first"
        );
        // The service was asked for marks as the words were typed.
        let call = r.disk.finds().pop().expect("a search was started");
        assert!(call.options.matching.marks);
        assert_eq!(fake.calls(), [vec![BOND.to_string()]]);
    }

    #[gpui_kit::test]
    fn a_file_found_by_a_tag_alone_says_its_tags(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let tagged = Marks {
            tags: vec!["bond".into(), "lacp".into()],
            ..Marks::default()
        };
        let (r, _fake) = marked(cx, &[(BOND, tagged)]);
        let (live, waiting) = search(&r, cx, "lacp");
        for event in batch(&[(BOND, 4)], &[BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(1)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |cx| r.lines(cx).len() == 3);
        assert_eq!(
            r.lines(cx),
            ["# In comments (1)", "bond0.conf", "  tags: bond, lacp"].map(String::from)
        );
    }

    #[gpui_kit::test]
    fn names_then_comments_then_inside_files_are_three_parts_in_that_order(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (r, _fake) = marked(cx, &[(BOND, comment("LACP rate fast"))]);
        r.disk.live_inside();
        let live = r.disk.live_find("lacp");
        let waiting = r.explorer.update(cx, |e, cx| {
            e.set_filter("lacp", None, cx);
            e.run_find("lacp", &Wider::default(), cx)
        });
        cx.run_until_parked();
        for event in batch(&[(BOND, 2)], &[NOTES, BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(2)).expect("open");
        cx.foreground_executor().block_test(waiting);
        let id = r
            .disk
            .inside_searches()
            .last()
            .map(|(_, request)| request.id.clone())
            .expect("a content search");
        let heard = inside_event(
            &id,
            glint_core::TextSaid::Matches(vec![inside_match("C:\\ops\\run.sh", "start lacp\n", 3, 6, 10)]),
        );
        r.explorer.update(cx, |e, cx| e.inside_heard(&heard, cx));
        settle(cx, |cx| r.lines(cx).len() == 8);
        assert_eq!(
            r.lines(cx),
            [
                "# Names (1)",
                "lacp-notes.txt",
                "# In comments (1)",
                "bond0.conf",
                "  LACP rate fast",
                "# Inside files (1)",
                "run.sh",
                "  3: start lacp"
            ]
            .map(String::from)
        );
    }

    #[gpui_kit::test]
    fn the_row_has_no_line_until_its_marks_are_read_and_none_when_they_no_longer_hold_the_word(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let (r, fake) = marked(cx, &[(BOND, comment("LACP rate fast"))]);
        fake.open.store(false, Ordering::SeqCst);
        let (live, waiting) = search(&r, cx, "lacp");
        for event in batch(&[(BOND, 2)], &[BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(1)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |_| !fake.calls().is_empty());
        idle(cx);
        assert_eq!(
            r.lines(cx),
            ["# In comments (1)", "bond0.conf"].map(String::from),
            "no line, no placeholder"
        );
        fake.open.store(true, Ordering::SeqCst);
        settle(cx, |cx| r.lines(cx).len() == 3);
        assert_eq!(r.lines(cx)[2], "  LACP rate fast");

        // Changed since the index saw it: the row stays, with nothing under it.
        fake.put(BOND, comment("something else"));
        let (live, waiting) = search(&r, cx, "lacp ");
        for event in batch(&[(BOND, 2)], &[BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(1)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |_| fake.calls().len() == 2);
        idle(cx);
        assert_eq!(r.lines(cx), ["# In comments (1)", "bond0.conf"].map(String::from));
    }

    #[gpui_kit::test]
    fn only_flagged_paths_are_read_in_one_call_a_batch_off_the_window_thread(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (r, fake) = marked(cx, &[(BOND, comment("LACP")), (NOTES, comment("LACP again"))]);
        // No hit flagged: nothing is read.
        let (live, waiting) = search(&r, cx, "lacp");
        live.try_send(Found::Entries(vec![file("C:\\ops", "lacp-notes.txt", 1, 1)]))
            .expect("open");
        live.try_send(finished(1)).expect("open");
        cx.foreground_executor().block_test(waiting);
        idle(cx);
        assert_eq!(fake.calls(), Vec::<Vec<String>>::new());

        // Two batches, each with its flagged ones (and a hit by name between them).
        let (live, waiting) = search(&r, cx, "lacp ");
        for event in batch(&[(BOND, 2)], &[BOND, "C:\\ops\\other.txt"]) {
            live.try_send(event).expect("open");
        }
        cx.run_until_parked();
        idle(cx);
        for event in batch(&[(NOTES, 4)], &[NOTES]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(3)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |_| fake.calls().len() == 2);
        assert_eq!(fake.calls(), [vec![BOND.to_string()], vec![NOTES.to_string()]]);
        let here = std::thread::current().id();
        assert!(
            fake.reads
                .lock()
                .expect("lock")
                .iter()
                .all(|(_, thread)| *thread != here),
            "never the UI thread"
        );
    }

    #[gpui_kit::test]
    fn grouped_by_something_else_there_are_no_parts_and_the_line_follows_its_row(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (r, _fake) = marked(cx, &[(BOND, comment("LACP rate fast"))]);
        let (live, waiting) = search(&r, cx, "lacp");
        for event in batch(&[(BOND, 2)], &[NOTES, BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(2)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |cx| r.lines(cx).iter().any(|line| line == "  LACP rate fast"));
        r.run(cx, |e, cx| e.set_group(GroupBy::Type, cx));
        let lines = r.lines(cx);
        assert!(
            lines
                .iter()
                .all(|line| !line.starts_with("# Names") && !line.starts_with("# In comments")),
            "{lines:?}"
        );
        let at = lines
            .iter()
            .position(|line| line == "bond0.conf")
            .expect("the file is a row");
        assert_eq!(lines[at + 1], "  LACP rate fast");
    }

    #[gpui_kit::test]
    fn a_comment_in_arabic_matches_and_its_line_is_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(true);
        let (r, _fake) = marked(
            cx,
            &[(BOND, comment("إعداد الشبكة\nتجميع الروابط بالبروتوكول lacp\nنهاية"))],
        );
        let (live, waiting) = search(&r, cx, "الروابط");
        for event in batch(&[(BOND, 2)], &[BOND]) {
            live.try_send(event).expect("open");
        }
        live.try_send(finished(1)).expect("open");
        cx.foreground_executor().block_test(waiting);
        settle(cx, |cx| r.lines(cx).len() == 3);
        assert_eq!(
            r.lines(cx),
            ["# In comments (1)", "bond0.conf", "  تجميع الروابط بالبروتوكول lacp"].map(String::from)
        );
        testing::set_rtl(false);
    }
}
