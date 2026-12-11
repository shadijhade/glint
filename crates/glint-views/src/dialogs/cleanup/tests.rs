//! Tests of Clean up.

use super::dialog::{CleanupDialog, open_with};
use super::model::Cleanup;
use super::rules::{
    Helper, Kind, Line, Options, Ready, SIZES, Scan, Source, engine_text, entry_of, groups_of, in_root, request_for,
    summary,
};
use super::{DAY, Item};
use crate::components::file_grid::thumbnail::{self, NoThumbs};
use crate::core_bridge::CallError;
use crate::explorer::fake::{FakeDisk, folder};
use crate::explorer::{self, FileOp};
use crate::kit::prelude::*;
use crate::testing::{self, Host, click, has, role_of};
use glint_core::cleanup::Mode;
use glint_model::file_types::kind_of;
use glint_model::format::format_size;
use glint_model::location::Location;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

const MB: u64 = 1024 * 1024;
const GB: u64 = 1024 * MB;

fn item(path: &str, size: u64, date: i64, kind: &str) -> Item {
    Item {
        path: path.into(),
        size,
        date,
        kind: kind.into(),
    }
}

fn scan_of(items: Vec<Item>) -> Scan {
    let total = items.iter().map(|i| i.size).sum();
    Scan {
        items,
        total,
        engine: "index + fd".into(),
        elapsed: 12.0,
        ..Default::default()
    }
}

fn junk_scan() -> Scan {
    scan_of(vec![
        item("C:\\Repos\\app\\target", 2 * GB, 1_000, "Rust builds"),
        item("C:\\Repos\\app\\node_modules", 300 * MB, 2_000, "Node packages"),
        item("C:\\Repos\\app2\\node_modules", 100 * MB, 3_000, "Node packages"),
    ])
}

#[derive(Clone)]
enum Answer {
    Found(Scan),
    Fail(String),
    /// Never answers until the scan is stopped (then `Err(CallError::Cancelled)`).
    Hold,
}

fn kind_of_mode(mode: Mode) -> Kind {
    match mode {
        Mode::Junk => Kind::Junk,
        Mode::Empty => Kind::Empty,
        Mode::Temporary => Kind::Temporary,
        Mode::Big { .. } => Kind::Big,
    }
}

#[derive(Default)]
struct Fake {
    answers: Mutex<HashMap<Kind, Answer>>,
    scans: Mutex<Vec<(String, Mode, String)>>,
    held: Mutex<Option<async_channel::Sender<Result<Scan, CallError>>>>,
    cancels: AtomicUsize,
    gone: Mutex<Vec<String>>,
    /// When set, checking what is gone fails with this.
    missing_fails: Mutex<Option<String>>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake::default())
    }

    fn answer(&self, kind: Kind, answer: Answer) {
        lock(&self.answers).insert(kind, answer);
    }

    fn scans(&self) -> Vec<Mode> {
        lock(&self.scans).iter().map(|(_, mode, _)| *mode).collect()
    }
}

fn source(fake: &Arc<Fake>) -> Source {
    let (scan, cancel, missing) = (fake.clone(), fake.clone(), fake.clone());
    Source {
        scan: Arc::new(move |root, mode, lane| {
            lock(&scan.scans).push((root, mode, lane));
            let answer = lock(&scan.answers).get(&kind_of_mode(mode)).cloned();
            match answer.unwrap_or_else(|| Answer::Found(Scan::default())) {
                Answer::Found(found) => Box::pin(async move { Ok(found) }),
                Answer::Fail(reason) => Box::pin(async move { Err(CallError::Failed(reason)) }),
                Answer::Hold => {
                    let (sender, receiver) = async_channel::bounded(1);
                    *lock(&scan.held) = Some(sender);
                    Box::pin(async move {
                        receiver
                            .recv()
                            .await
                            .map_err(|e| CallError::Failed(e.to_string()))
                            .and_then(|r| r)
                    })
                }
            }
        }),
        cancel: Arc::new(move |_| {
            cancel.cancels.fetch_add(1, Ordering::SeqCst);
            let held = lock(&cancel.held).take();
            if let Some(held) = held {
                held.try_send(Err(CallError::Cancelled)).ok();
            }
        }),
        missing: Arc::new(move |paths| {
            let gone = lock(&missing.gone).clone();
            let failure = lock(&missing.missing_fails).clone();
            Box::pin(async move {
                if let Some(reason) = failure {
                    return Err(glint_core::host::async_runtime::JoinError::Panicked(reason));
                }
                Ok(paths.into_iter().filter(|p| gone.contains(p)).collect())
            })
        }),
    }
}

fn checked(cx: &mut VisualTestContext, label: &str) -> Option<bool> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).and_then(|element| element.checked())
    })
}

fn disabled(cx: &mut VisualTestContext, label: &str) -> Option<bool> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).and_then(|element| element.disabled())
    })
}

/// There is such a control and it is not disabled (a control that isn't says nothing about it).
fn enabled(cx: &mut VisualTestContext, label: &str) -> bool {
    has(cx, label) && disabled(cx, label) != Some(true)
}

/// Picks `title` in one of the option boxes, as its list does when an item is chosen (the headless windows
/// don't open the list's popup, so its `Confirm` event is sent from the box).
fn confirm(cx: &mut VisualTestContext, state: &Entity<SelectState<Vec<SharedString>>>, title: &str) {
    let title = SharedString::from(title.to_string());
    cx.update(|_, cx| {
        state.update(cx, |_, cx| cx.emit(SelectEvent::Confirm(Some(title))));
    });
    cx.run_until_parked();
}

/// Lets core's runtime answer to the foreground until `done`.
fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "what the dialog waits for", done);
}

/// An app with the skeleton's globals and no pictures, and a window with the dialog layer.
fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(testing::init);
    cx.update(|cx| {
        thumbnail::init_with(cx, Rc::new(NoThumbs));
    });
    testing::open_window(cx, |_, cx| cx.new(|_| Host)).0
}

fn open_dialog(cx: &mut VisualTestContext, root: &str, kind: Kind, fake: &Arc<Fake>) -> Entity<CleanupDialog> {
    let source = source(fake);
    cx.update(|window, cx| open_with(window, cx, &Location::parse(root), Some(kind), source))
        .expect("the dialog opens")
}

/// A fake explorer over `disk`, so a recycle has somewhere to go.
fn with_explorer(cx: &mut VisualTestContext, disk: &FakeDisk) {
    let source_of_disk = disk.source();
    cx.update(|_, cx| explorer::init_with(cx, source_of_disk));
}

#[test]
fn the_sections_list_every_kind_once() {
    let _guard = testing::lock();
    let listed: Vec<Kind> = Kind::section_list().into_iter().flat_map(|(_, kinds)| kinds).collect();
    assert_eq!(listed, Kind::ALL);
    let titles: Vec<String> = Kind::section_list().into_iter().map(|(t, _)| t.to_string()).collect();
    assert_eq!(titles, ["Free up space"]);
    let labels: Vec<String> = Kind::ALL.iter().map(|k| k.label().to_string()).collect();
    assert_eq!(
        labels,
        ["Developer junk", "Empty folders", "Temporary files", "Big files"]
    );
}

#[test]
fn kinds_know_what_they_find() {
    let _guard = testing::lock();
    assert!(Kind::Junk.folders() && Kind::Empty.folders() && !Kind::Big.folders());
    assert_eq!(Kind::Big.count(1), "1 file");
    assert_eq!(Kind::Empty.count(2), "2 empty folders");
    assert_eq!(
        Kind::Junk.helpers(),
        [Helper::All, Helper::ProjectsUntouched30].as_slice()
    );
    assert_eq!(Kind::Big.helpers(), [Helper::UnchangedForAYear].as_slice());
}

#[test]
fn requests_follow_the_options() {
    let o = Options::default();
    assert_eq!(o.at_least, GB);
    assert_eq!(request_for(Kind::Big, o), Mode::Big { at_least: GB });
    let bigger = Options { at_least: SIZES[4] };
    assert_eq!(request_for(Kind::Big, bigger), Mode::Big { at_least: 10 * GB });
    for (kind, mode) in [
        (Kind::Junk, Mode::Junk),
        (Kind::Empty, Mode::Empty),
        (Kind::Temporary, Mode::Temporary),
    ] {
        assert_eq!(request_for(kind, o), mode);
    }
}

#[test]
fn engines_are_named_for_a_sentence() {
    let _guard = testing::lock();
    assert_eq!(engine_text("index + fd + pdu"), "the index, fd and pdu");
    assert_eq!(engine_text("index + fd"), "the index and fd");
    assert_eq!(engine_text("fd"), "fd");
    assert_eq!(engine_text("something new"), "something new");
    assert_eq!(engine_text(""), "");
}

#[test]
fn paths_are_shown_from_the_scanned_folder() {
    assert_eq!(
        in_root("C:\\Repos", "C:\\Repos\\web\\node_modules"),
        "web\\node_modules"
    );
    assert_eq!(in_root("c:\\repos\\", "C:\\Repos\\web"), "web");
    assert_eq!(in_root("C:\\", "C:\\a\\b"), "a\\b");
    // Another folder that merely starts the same, or outside, stays whole.
    assert_eq!(in_root("C:\\Repos", "C:\\ReposX\\a"), "C:\\ReposX\\a");
    assert_eq!(in_root("C:\\Repos", "D:\\other"), "D:\\other");
    assert_eq!(in_root("C:\\مشاريع", "C:\\مشاريع\\تطبيق"), "تطبيق");
}

#[test]
fn helpers_choose_as_the_page_did() {
    let now = 1000 * DAY;
    let items = vec![
        item("a", 1, 0, ""),
        item("b", 1, now - 40 * DAY, ""),
        item("c", 1, now - 10 * DAY, ""),
        item("d", 1, now - 2 * DAY, ""),
        item("e", 1, now - 400 * DAY, ""),
    ];
    assert_eq!(Helper::All.pick(&items, now), [0, 1, 2, 3, 4]);
    // No date is not old.
    assert_eq!(Helper::ProjectsUntouched30.pick(&items, now), [1, 4]);
    assert_eq!(Helper::OlderThanWeek.pick(&items, now), [1, 2, 4]);
    assert_eq!(Helper::UnchangedForAYear.pick(&items, now), [4]);
}

#[test]
fn groups_are_biggest_first() {
    let _guard = testing::lock();
    let items = vec![
        item("C:\\a\\build", 10, 0, "Rust builds"),
        item("C:\\b\\node_modules", 500, 0, "Node packages"),
        item("C:\\c\\build", 20, 0, "Rust builds"),
    ];
    let groups = groups_of(Kind::Junk, &items);
    let titles: Vec<_> = groups.iter().map(|g| g.title.to_string()).collect();
    assert_eq!(titles, ["Node packages", "Rust builds"]);
    assert_eq!(groups[1].items, [0, 2]);
    assert_eq!(groups[1].size, 30);

    // Empty folders have no kind and no size: one group.
    let empties = vec![item("C:\\a\\x", 0, 0, ""), item("C:\\a\\y", 0, 0, "")];
    let groups = groups_of(Kind::Empty, &empties);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].title, "Empty folders");

    // Big files without a kind are grouped by the type of file they are.
    let big = vec![item("C:\\v\\movie.mp4", 9, 0, ""), item("C:\\v\\song.mp3", 5, 0, "")];
    let groups = groups_of(Kind::Big, &big);
    let expect = |name: &str| kind_of(&entry_of(Kind::Big, &item(name, 0, 0, ""))).group.name;
    assert_eq!(groups[0].title, expect("movie.mp4"));
    assert_eq!(groups[1].title, expect("song.mp3"));
}

#[test]
fn lines_are_a_heading_then_its_rows() {
    let ready = Ready::new(Kind::Junk, junk_scan());
    assert_eq!(
        ready.lines,
        [
            Line::Group(0),
            Line::Row { group: 0, item: 0 },
            Line::Group(1),
            Line::Row { group: 1, item: 1 },
            Line::Row { group: 1, item: 2 },
        ]
    );
}

#[test]
fn the_summary_says_what_was_found_and_what_was_left_out() {
    let _guard = testing::lock();
    let mut scan = scan_of(vec![item("a", GB, 0, "x"), item("b", GB, 0, "x")]);
    assert_eq!(
        summary(Kind::Junk, &scan),
        format!(
            "2 folders · {} · found by the index and fd in 12 ms",
            format_size(2 * GB)
        )
    );
    // Empty folders have no size to show.
    assert_eq!(
        summary(Kind::Empty, &scan),
        "2 empty folders · found by the index and fd in 12 ms"
    );
    scan.more = 4995;
    scan.held = 1;
    scan.engine = "fd".into();
    let text = summary(Kind::Temporary, &scan);
    assert!(text.starts_with("4,997 files · "), "{text}");
    assert!(
        text.ends_with(" · the 2 biggest listed · 1 file in use left out"),
        "{text}"
    );
    assert!(summary(Kind::Empty, &scan).contains("the first 2 listed"));
}

#[test]
fn the_badge_says_it_the_way_each_kind_does() {
    let _guard = testing::lock();
    let scan = scan_of(vec![item("a", 3 * MB, 0, "x")]);
    assert_eq!(
        Kind::Junk.badge(&scan),
        format!("{} of developer junk", format_size(3 * MB))
    );
    assert_eq!(Kind::Empty.badge(&scan), "1 empty folder");
    assert_eq!(
        Kind::Temporary.badge(&scan),
        format!("{} left behind", format_size(3 * MB))
    );
    assert_eq!(Kind::Big.badge(&scan), format!("{} in big files", format_size(3 * MB)));
    assert_eq!(
        Kind::Big.nothing_found(Options::default()),
        format!("No files of {} or more here", format_size(GB))
    );
}

/// Clean up opens only on a folder on a disk: it took any text but an empty one, the Recycle Bin's included, as a
/// folder to scan.
#[gpui_kit::test]
fn clean_up_opens_only_on_a_folder_on_a_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    for place in [
        glint_model::paths::RECYCLE_BIN,
        glint_model::paths::THIS_PC,
        "C:\\Work\\photos.zip\\2024",
    ] {
        let source = source(&fake);
        let view = visual.update(|window, cx| open_with(window, cx, &Location::parse(place), Some(Kind::Junk), source));
        assert!(view.is_none(), "{place:?}");
    }
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
}

#[gpui_kit::test]
fn junk_is_found_in_the_background_and_listed_in_labelled_groups(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);

    // The dialog layer is up and named after the folder.
    visual.update(|window, cx| {
        assert!(window.has_active_dialog(cx));
        window.render_frame(cx);
        assert!(!window.find_all_by_role(Role::Dialog).is_empty(), "no Dialog role");
    });
    assert_eq!(role_of(&mut visual, "Clean up Repos"), Some(Role::Group));
    settle(&mut visual, |cx| has(cx, "app\\node_modules"));
    // The scan was asked of the lane, for the folder.
    assert_eq!(
        lock(&fake.scans).as_slice(),
        [("C:\\Repos".to_string(), Mode::Junk, "cleanup".to_string())]
    );

    // The kinds are tabs in one list.
    for label in ["Developer junk", "Empty folders", "Temporary files", "Big files"] {
        assert_eq!(role_of(&mut visual, label), Some(Role::Tab), "{label}");
    }
    // The one picked is selected, the others are not.
    visual.update(|window, _| {
        assert_eq!(window.find_by_label("Developer junk").selected(), Some(true));
        assert_eq!(window.find_by_label("Empty folders").selected(), Some(false));
    });
    assert_eq!(role_of(&mut visual, "Free up space"), Some(Role::TabList));
    // Each group has a heading and each item a row, all checkboxes, none chosen yet.
    assert_eq!(role_of(&mut visual, "Found"), Some(Role::Group));
    for label in [
        "Rust builds",
        "Node packages",
        "app\\target",
        "app\\node_modules",
        "app2\\node_modules",
    ] {
        assert_eq!(role_of(&mut visual, label), Some(Role::CheckBox), "{label}");
        assert_eq!(checked(&mut visual, label), Some(false), "{label}");
    }
    // What was found is the badge, and the big button waits for a choice.
    let badge = format!("{} of developer junk", format_size(2 * GB + 400 * MB));
    assert_eq!(role_of(&mut visual, &badge), Some(Role::Status));
    assert_eq!(disabled(&mut visual, "Recycle"), Some(true));
}

#[gpui_kit::test]
fn choosing_rows_groups_and_helpers_updates_the_big_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));
    let all = format!("Recycle 3 · {}", format_size(2 * GB + 400 * MB));

    // A row: the button says how many and how much.
    click(&mut visual, ("cleanup-line", 1usize));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    assert!(enabled(&mut visual, &format!("Recycle 1 · {}", format_size(2 * GB))));
    // A heading is part-way when only some of its rows are chosen, and a click on it chooses the rest.
    click(&mut visual, ("cleanup-line", 3usize));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find_by_label("Node packages").indeterminate(), Some(true));
    });
    click(&mut visual, ("cleanup-line", 2usize));
    assert_eq!(checked(&mut visual, "app2\\node_modules"), Some(true));
    assert!(has(&mut visual, &all));
    // A click on a heading with everything chosen unchooses its group.
    click(&mut visual, ("cleanup-line", 2usize));
    assert_eq!(checked(&mut visual, "app\\node_modules"), Some(false));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    // None clears; All chooses everything; the projects helper takes the old ones (these are from 1970).
    click(&mut visual, "cleanup-none");
    assert_eq!(disabled(&mut visual, "Recycle"), Some(true));
    click(&mut visual, ("cleanup-helper", 0usize));
    assert!(has(&mut visual, &all));
    click(&mut visual, "cleanup-none");
    click(&mut visual, ("cleanup-helper", 1usize));
    assert!(has(&mut visual, &all));
    assert!(enabled(&mut visual, "None"));
}

#[gpui_kit::test]
fn recycling_goes_through_the_explorer_and_only_what_went_leaves_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\Repos\\app",
        vec![
            folder("C:\\Repos\\app", "target"),
            folder("C:\\Repos\\app", "node_modules"),
        ],
    );
    disk.folder("C:\\Repos\\app2", vec![folder("C:\\Repos\\app2", "node_modules")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    // Windows' own dialog was cancelled partway: the last one is still there.
    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into(), "C:\\Repos\\app\\node_modules".into()];
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));

    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    settle(&mut visual, |cx| !has(cx, "app\\target"));
    // Asked of Windows' file engine to recycle, with its own confirmation, all three in the list's order.
    assert_eq!(
        disk.ops(),
        [FileOp::Delete {
            paths: vec![
                "C:\\Repos\\app\\target".into(),
                "C:\\Repos\\app\\node_modules".into(),
                "C:\\Repos\\app2\\node_modules".into()
            ],
            how: explorer::Deleting::ToRecycleBin,
            confirm: explorer::Confirmation::Ask,
        }]
    );
    assert!(!has(&mut visual, "app\\node_modules"));
    // What stayed is still listed and still chosen; the badge follows the list.
    assert_eq!(checked(&mut visual, "app2\\node_modules"), Some(true));
    assert!(has(
        &mut visual,
        &format!("{} of developer junk", format_size(100 * MB))
    ));
    assert!(has(&mut visual, &format!("Recycle 1 · {}", format_size(100 * MB))));
}

#[gpui_kit::test]
fn a_failed_recycle_says_so_and_keeps_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.fail_next("Access is denied");
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));
    click(&mut visual, ("cleanup-line", 1usize));
    click(&mut visual, "cleanup-recycle");
    // The person is told (a notification is an alert), and the list stays as it was.
    settle(&mut visual, |cx| {
        cx.update(|window, _| !window.find_all_by_role(Role::Alert).is_empty())
    });
    assert!(has(&mut visual, "app\\target"));
    // The button is usable again.
    let again = format!("Recycle 1 · {}", format_size(2 * GB));
    settle(&mut visual, |cx| enabled(cx, &again));
}

/// Bug: a failed check of what is gone was dropped, so the list kept showing recycled items in silence.
#[gpui_kit::test]
fn a_failed_missing_check_says_so_and_frees_the_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(
        Kind::Junk,
        Answer::Found(scan_of(vec![item(
            "C:\\Repos\\app\\target",
            2 * GB,
            1_000,
            "Rust builds",
        )])),
    );
    *lock(&fake.missing_fails) = Some("the task stopped".into());
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    // The person is told (a notification is an alert).
    settle(&mut visual, |cx| {
        cx.update(|window, _| !window.find_all_by_role(Role::Alert).is_empty())
    });
    // Nothing was checked, so nothing leaves the list, and the button is usable again.
    assert!(has(&mut visual, "app\\target"));
    let again = format!("Recycle 1 · {}", format_size(2 * GB));
    settle(&mut visual, |cx| enabled(cx, &again));
}

#[gpui_kit::test]
fn a_scan_can_be_stopped_and_looked_for_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    // Looking: a status line and a Stop button, and the options of the kind.
    assert_eq!(role_of(&mut visual, "Looking below “Repos”…"), Some(Role::Status));
    assert_eq!(role_of(&mut visual, "At least"), Some(Role::ComboBox));
    let before = fake.cancels.load(Ordering::SeqCst);
    click(&mut visual, "cleanup-stop");
    settle(&mut visual, |cx| has(cx, "Stopped before it finished"));
    assert_eq!(fake.cancels.load(Ordering::SeqCst), before + 1);
    assert_eq!(role_of(&mut visual, "Stopped before it finished"), Some(Role::Status));

    fake.answer(
        Kind::Big,
        Answer::Found(scan_of(vec![item("C:\\Repos\\big.iso", 5 * GB, 7, "")])),
    );
    click(&mut visual, "cleanup-look-again");
    settle(&mut visual, |cx| has(cx, "big.iso"));
    assert_eq!(fake.scans().len(), 2);
}

#[gpui_kit::test]
fn another_kind_stops_the_one_looking_and_it_looks_again_when_picked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    fake.answer(
        Kind::Temporary,
        Answer::Found(scan_of(vec![item("C:\\Repos\\x.tmp", 10, 5, "Temporary files")])),
    );
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    click(&mut visual, ("cleanup-kind", 2usize));
    settle(&mut visual, |cx| has(cx, "x.tmp"));
    // Big files was cut short by it and must not claim it stopped: it looks again when picked.
    visual.update(|_, cx| {
        let model = view.read(cx).model().clone();
        let model = model.read(cx);
        assert!(model.outcome(Kind::Big).is_none());
        assert_eq!(model.found_count(Kind::Temporary), Some(1));
        assert_eq!(model.kind(), Kind::Temporary);
    });
    assert_eq!(fake.scans(), [Mode::Big { at_least: GB }, Mode::Temporary]);
    fake.answer(Kind::Big, Answer::Found(Scan::default()));
    click(&mut visual, ("cleanup-kind", 3usize));
    let none = format!("No files of {} or more here", format_size(GB));
    settle(&mut visual, |cx| has(cx, &none));
    assert_eq!(fake.scans().len(), 3);
}

#[gpui_kit::test]
fn failures_and_empty_results_have_their_own_messages(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Fail("access denied".into()));
    fake.answer(
        Kind::Empty,
        Answer::Found(Scan {
            elapsed: 3.0,
            ..Scan::default()
        }),
    );
    fake.answer(
        Kind::Temporary,
        Answer::Found(Scan {
            elapsed: 3.0,
            held: 2,
            ..Scan::default()
        }),
    );
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "Couldn't look below “Repos”: access denied"));
    assert_eq!(
        role_of(&mut visual, "Couldn't look below “Repos”: access denied"),
        Some(Role::Alert)
    );
    click(&mut visual, ("cleanup-kind", 1usize));
    settle(&mut visual, |cx| has(cx, "No empty folders here"));
    assert_eq!(role_of(&mut visual, "No empty folders here"), Some(Role::Status));
    click(&mut visual, ("cleanup-kind", 2usize));
    settle(&mut visual, |cx| has(cx, "Nothing left behind here"));
    // Nothing is listed to choose from, so there is no big button.
    assert!(!has(&mut visual, "Recycle"));
}

#[gpui_kit::test]
fn the_options_look_again_with_the_new_choice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(
        Kind::Big,
        Answer::Found(scan_of(vec![item("C:\\Repos\\a.iso", 5 * GB, 7, "")])),
    );
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    settle(&mut visual, |cx| has(cx, "a.iso"));
    // The box shows the size in force; picking another from its list looks again.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("At least").is_some());
    });
    let at_least = view.read_with(&visual, |v, _| v.at_least.clone());
    confirm(&mut visual, &at_least, "4.0 GB");
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_by_label("At least").value(),
            Some("4.0 GB"),
            "the box shows it"
        );
    });
    settle(&mut visual, |_| fake.scans().len() == 2);
    assert_eq!(fake.scans()[1], Mode::Big { at_least: 4 * GB });
}

#[gpui_kit::test]
fn the_keyboard_walks_the_results_and_chooses(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    visual.update(|window, cx| {
        window.press("down", cx);
        window.press("space", cx);
    });
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 1);
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    visual.update(|window, cx| {
        window.press("end", cx);
        window.press("space", cx);
        // Space on a heading chooses its whole group.
        window.press("up", cx);
        window.press("up", cx);
        window.press("up", cx);
        window.press("space", cx);
    });
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 1);
    assert_eq!(checked(&mut visual, "app2\\node_modules"), Some(true));
    visual.update(|window, cx| {
        window.press("home", cx);
        window.press("enter", cx);
        // Enter chooses on the results and doesn't close the dialog.
        assert!(window.has_active_dialog(cx));
    });
    visual.run_until_parked();
    assert_eq!(checked(&mut visual, "Rust builds"), Some(true));
}

#[gpui_kit::test]
fn escape_closes_the_dialog_and_focus_starts_inside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Hold);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    visual.run_until_parked();
    visual.update(|window, cx| {
        assert!(window.has_active_dialog(cx));
        assert!(
            window.focused(cx).is_some(),
            "nothing has focus after the dialog opened"
        );
        window.render_frame(cx);
        window.press("escape", cx);
    });
    visual.run_until_parked();
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "Escape must close the dialog"));
}

#[gpui_kit::test]
fn letting_go_of_the_model_stops_the_scan_it_started(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Hold);
    let source = source(&fake);
    let model = visual.update(|_, cx| cx.new(|cx| Cleanup::new("C:\\Repos".into(), Kind::Junk, source, cx)));
    visual.run_until_parked();
    assert_eq!(fake.scans(), [Mode::Junk]);
    assert_eq!(fake.cancels.load(Ordering::SeqCst), 0);
    drop(model);
    // GPUI lets go of dropped entities when it next flushes its effects.
    visual.update(|_, _| ());
    visual.run_until_parked();
    assert_eq!(fake.cancels.load(Ordering::SeqCst), 1, "the scan was left running");
}

#[gpui_kit::test]
fn showing_an_item_closes_the_dialog_and_opens_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    disk.folder("C:\\Repos", vec![folder("C:\\Repos", "app")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "app\\target"));
    click(&mut visual, ("cleanup-reveal", 1usize));
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    settle(&mut visual, |cx| {
        cx.update(|_, cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .is_some_and(|tab| tab.location == Location::parse("C:\\Repos\\app"))
        })
    });
}

#[gpui_kit::test]
fn arabic_names_and_the_mirrored_layout_render_without_trouble(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let fake = Fake::new();
    fake.answer(
        Kind::Junk,
        Answer::Found(scan_of(vec![
            item("C:\\مشاريع\\تطبيق\\target", 4 * MB, 9, "بناء"),
            item("C:\\مشاريع\\تطبيق\\node_modules", 2 * MB, 9, "حزم"),
        ])),
    );
    let _view = open_dialog(&mut visual, "C:\\مشاريع", Kind::Junk, &fake);
    settle(&mut visual, |cx| has(cx, "تطبيق\\target"));
    // Names are exposed as they are, without the layout-only isolates.
    assert_eq!(role_of(&mut visual, "تطبيق\\target"), Some(Role::CheckBox));
    assert_eq!(role_of(&mut visual, "بناء"), Some(Role::CheckBox));
    assert_eq!(role_of(&mut visual, "Clean up مشاريع"), Some(Role::Group));
    click(&mut visual, ("cleanup-line", 1usize));
    assert_eq!(checked(&mut visual, "تطبيق\\target"), Some(true));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn kinds_are_tabs_the_arrows_walk_and_options_are_boxes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(
        Kind::Temporary,
        Answer::Found(scan_of(vec![item(
            "C:\\Repos\\~$report.docx",
            1,
            7,
            "Office owner files",
        )])),
    );
    fake.answer(
        Kind::Big,
        Answer::Found(scan_of(vec![item("C:\\Repos\\a.iso", 5 * GB, 7, "")])),
    );
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Temporary, &fake);
    settle(&mut visual, |cx| has(cx, "~$report.docx"));
    // The picked kind is the selected one.
    visual.update(|window, _| {
        assert_eq!(window.find_by_label("Temporary files").selected(), Some(true));
        assert_eq!(window.find_by_label("Big files").selected(), Some(false));
    });
    let tabs = view.read_with(&visual, |view, _| view.tab_focus.clone());
    let focus = |cx: &mut VisualTestContext, handle: &FocusHandle| {
        let handle = handle.clone();
        cx.update(|window, cx| {
            window.focus(&handle, cx);
            window.render_frame(cx);
        });
    };

    // Down on a kind moves to the next one and picks it (looking for it the first time); its box shows the
    // size in force.
    focus(&mut visual, &tabs[2]);
    visual.update(|window, cx| window.press("down", cx));
    settle(&mut visual, |cx| has(cx, "a.iso"));
    assert_eq!(fake.scans()[1], Mode::Big { at_least: GB });
    visual.update(|window, _| {
        assert_eq!(window.find_by_label("Big files").selected(), Some(true));
        assert_eq!(window.find_by_label("Temporary files").selected(), Some(false));
        assert_eq!(window.find_by_label("At least").value(), Some("1.0 GB"));
    });
    // Only the picked tab is a tab stop; Up goes back to the kind before.
    visual.update(|window, cx| window.press("up", cx));
    visual.run_until_parked();
    visual.update(|window, _| {
        assert_eq!(window.find_by_label("Temporary files").selected(), Some(true));
    });
}

/// A thumbnail source that remembers what is asked of it and has no pictures.
struct Recorder {
    asked: Rc<std::cell::RefCell<Vec<thumbnail::Ask>>>,
}

impl thumbnail::ThumbSource for Recorder {
    fn thumbnail(&self, ask: thumbnail::Ask) -> thumbnail::Fut<Result<thumbnail::Thumbnail, CallError>> {
        self.asked.borrow_mut().push(ask);
        Box::pin(async { Err(CallError::Failed("no picture".to_string())) })
    }

    fn cancel(&self, _: &str, _: Option<Vec<String>>, _: u32) {}
}

#[gpui_kit::test]
fn pictures_and_videos_ask_for_thumbnails_in_the_dialogs_lane_and_folders_do_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let asked = Rc::new(std::cell::RefCell::new(Vec::new()));
    let recorder = Recorder { asked: asked.clone() };
    cx.update(|cx| {
        thumbnail::init_with(cx, Rc::new(recorder));
    });
    let mut visual = testing::open_window(cx, |_, cx| cx.new(|_| Host)).0;
    let fake = Fake::new();
    fake.answer(
        Kind::Big,
        Answer::Found(scan_of(vec![
            item("C:\\Pics\\a.jpg", 900 * MB, 7, ""),
            item("C:\\Pics\\b.png", 100 * MB, 7, ""),
            item("C:\\Pics\\c.mp4", 5 * GB, 7, ""),
            item("C:\\Pics\\d.mp4", 4 * GB, 7, ""),
        ])),
    );
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Pics", Kind::Big, &fake);
    settle(&mut visual, |cx| has(cx, "a.jpg"));
    settle(&mut visual, |_| asked.borrow().len() == 4);
    let mut paths: Vec<String> = asked.borrow().iter().map(|ask| ask.path.clone()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "C:\\Pics\\a.jpg",
            "C:\\Pics\\b.png",
            "C:\\Pics\\c.mp4",
            "C:\\Pics\\d.mp4"
        ]
    );
    assert!(asked.borrow().iter().all(|ask| ask.lane == "cleanup"));
    // Folders (developer junk) have no picture to ask for.
    let before = asked.borrow().len();
    click(&mut visual, ("cleanup-kind", 0usize));
    // (Outside the folder scanned, a path is shown whole.)
    settle(&mut visual, |cx| has(cx, "C:\\Repos\\app\\target"));
    assert_eq!(asked.borrow().len(), before);
}

#[test]
fn every_icon_the_dialog_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing; kit.rs's own list can't be edited from here.
    let mut icons: Vec<IconName> = Kind::ALL.iter().map(|k| k.icon()).collect();
    icons.extend([
        IconName::BrushCleaning,
        IconName::RefreshCw,
        IconName::Square,
        IconName::RotateCw,
        IconName::TriangleAlert,
        IconName::CircleCheck,
        IconName::FolderInput,
        IconName::Trash,
        IconName::Check,
        IconName::Minus,
    ]);
    for name in icons {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}
