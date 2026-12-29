//! Tests of Clean up.

use super::dialog::{CleanupDialog, open_with};
use super::model::{Cleanup, CleanupEvent};
use super::rules::{
    BadgeTier, Helper, Ignored, Kind, Line, Options, Ready, SIZES, Scan, Source, engine_text, entry_of, groups_of,
    in_root, request_for, summary,
};
use super::{DAY, Item};
use crate::components::file_grid::thumbnail::{self, NoThumbs};
use crate::core_bridge::CallError;
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{self, FileOp};
use crate::kit::prelude::*;
use crate::platform::pickers;
use crate::state;
use crate::testing::{self, Host, bounds_of, by_id, click, has, has_id, role_of};
use glint_core::cleanup::{Mode, Phase, Progress};
use glint_model::file_types::kind_of;
use glint_model::format::{format_date, format_size};
use glint_model::i18n::{Language, speaking};
use glint_model::location::Location;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    /// Each look asked for: its root, what to look for, its lane and how many items it lists.
    scans: Mutex<Vec<(String, Mode, String, usize)>>,
    held: Mutex<Option<async_channel::Sender<Result<Scan, CallError>>>>,
    cancels: AtomicUsize,
    /// When set, a cancel leaves the held scan held (the test answers it), as a slow engine takes a moment to stop.
    holds_cancel: AtomicBool,
    gone: Mutex<Vec<String>>,
    /// When set, checking what is gone fails with this.
    missing_fails: Mutex<Option<String>>,
    /// What a scan says of its progress before it answers, in order.
    says: Mutex<HashMap<Kind, Vec<Progress>>>,
    /// Where the scans under way report: a test sends more after the fact, as a slow scan would.
    sinks: Mutex<HashMap<Kind, async_channel::Sender<Progress>>>,
}

impl Fake {
    fn new() -> Arc<Fake> {
        Arc::new(Fake::default())
    }

    fn answer(&self, kind: Kind, answer: Answer) {
        lock(&self.answers).insert(kind, answer);
    }

    fn scans(&self) -> Vec<Mode> {
        lock(&self.scans).iter().map(|(_, mode, _, _)| *mode).collect()
    }

    /// How many items each look was asked to list.
    fn limits(&self) -> Vec<usize> {
        lock(&self.scans).iter().map(|(_, _, _, limit)| *limit).collect()
    }

    /// What the next scan of `kind` says of its progress, in order, before it answers.
    fn says(&self, kind: Kind, updates: impl IntoIterator<Item = Progress>) {
        lock(&self.says).insert(kind, updates.into_iter().collect());
    }

    /// Sends a progress message on the scan of `kind`, as if it were still running.
    fn send(&self, kind: Kind, update: Progress) {
        if let Some(sink) = lock(&self.sinks).get(&kind) {
            sink.try_send(update).ok();
        }
    }
}

/// A progress message of a scan at `phase` that has found `files` files and `folders` folders, `bytes` bytes big.
fn progress(phase: Phase, files: usize, folders: usize, bytes: u64) -> Progress {
    Progress {
        phase,
        files,
        folders,
        bytes,
    }
}

fn source(fake: &Arc<Fake>) -> Source {
    let (scan, cancel, missing) = (fake.clone(), fake.clone(), fake.clone());
    Source {
        scan: Arc::new(move |root, request, lane, progress| {
            lock(&scan.scans).push((root, request.mode, lane, request.limit));
            let kind = kind_of_mode(request.mode);
            for update in lock(&scan.says).get(&kind).cloned().unwrap_or_default() {
                progress.try_send(update).ok();
            }
            lock(&scan.sinks).insert(kind, progress);
            let answer = lock(&scan.answers).get(&kind).cloned();
            match answer.unwrap_or_else(|| Answer::Found(Scan::default())) {
                Answer::Found(found) => {
                    // As a disk does: what was recycled (or was below a recycled folder) isn't found again.
                    let gone = lock(&scan.gone).clone();
                    let mut found = found;
                    let is_gone = |path: &str| {
                        gone.iter().any(|g| {
                            path.eq_ignore_ascii_case(g)
                                || (path.get(..g.len()).is_some_and(|head| head.eq_ignore_ascii_case(g))
                                    && path.get(g.len()..).is_some_and(|rest| rest.starts_with('\\')))
                        })
                    };
                    found.items.retain(|item| !is_gone(&item.path));
                    found.total = found.items.iter().map(|item| item.size).sum();
                    Box::pin(async move { Ok(found) })
                }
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
            if cancel.holds_cancel.load(Ordering::SeqCst) {
                return;
            }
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

fn checked(cx: &mut VisualTestContext, start: &str) -> Option<bool> {
    checkbox(cx, start).and_then(|line| line.checked().or_else(|| line.selected()))
}

/// The line (a group's heading or an item) named with `start`: a line is named by its path, size and date (or its
/// group's), so a test finds it by the path it shows. Headings are checkboxes, items the list's options.
fn checkbox(cx: &mut VisualTestContext, start: &str) -> Option<ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        [Role::CheckBox, Role::ListBoxOption]
            .into_iter()
            .flat_map(|role| window.find_all_by_role(role))
            .find(|element| element.label().is_some_and(|label| label.starts_with(start)))
    })
}

/// There is a checkbox line whose name starts with `start`.
fn has_check(cx: &mut VisualTestContext, start: &str) -> bool {
    checkbox(cx, start).is_some()
}

/// The role of the checkbox line whose name starts with `start`.
fn role_check(cx: &mut VisualTestContext, start: &str) -> Option<Role> {
    checkbox(cx, start).and_then(|element| element.role())
}

/// The accessible name of the element with this id.
fn label_of(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<String> {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find(id)
            .and_then(|element| element.label().map(ToString::to_string))
    })
}

/// Whether the element with this id says it is disabled.
fn disabled_id(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Option<bool> {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).and_then(|element| element.disabled())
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
    assert_eq!(Kind::Big.helpers(), [Helper::All, Helper::UnchangedForAYear].as_slice());
}

/// Each quick choice is named as what it does to the selection (it replaces it), and its tooltip keeps the
/// explanation.
#[test]
fn helpers_are_named_for_what_they_do_to_the_selection() {
    let _guard = testing::lock();
    assert_eq!(Helper::All.label(), "Select all");
    assert_eq!(Helper::ProjectsUntouched30.label(), "Select untouched for 30 days");
    assert_eq!(Helper::OlderThanWeek.label(), "Select older than a week");
    assert_eq!(Helper::UnchangedForAYear.label(), "Select unchanged for a year");
    assert_eq!(Helper::All.title(), "Choose everything listed");
    assert_eq!(Helper::OlderThanWeek.title(), "Only what hasn't changed in a week");
    assert_eq!(
        Helper::ProjectsUntouched30.title(),
        "Only junk of projects nothing has changed in for 30 days (their build output and caches aside)"
    );
    assert_eq!(
        Helper::UnchangedForAYear.title(),
        "Only files that haven't changed in a year"
    );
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

/// The badge is quiet when there is nothing to free, amber for something, and red from 100 GB on.
#[test]
fn the_badge_is_quiet_amber_or_red_by_what_was_found() {
    assert_eq!(BadgeTier::of(&Scan::default()), BadgeTier::Neutral, "nothing found");
    assert_eq!(
        BadgeTier::of(&scan_of(vec![item("C:\\a\\x", 0, 0, "")])),
        BadgeTier::Neutral,
        "nothing to free"
    );
    assert_eq!(
        BadgeTier::of(&scan_of(vec![item("C:\\a\\x", GB, 0, "")])),
        BadgeTier::Amber
    );
    assert_eq!(
        BadgeTier::of(&scan_of(vec![item("C:\\a\\x", 99 * GB, 0, "")])),
        BadgeTier::Amber,
        "just under"
    );
    assert_eq!(
        BadgeTier::of(&scan_of(vec![item("C:\\a\\x", 100 * GB, 0, "")])),
        BadgeTier::Red,
        "a hundred gigabytes is very large"
    );
    assert_eq!(
        BadgeTier::of(&scan_of(vec![
            item("C:\\a\\x", 5 * GB, 0, ""),
            item("C:\\a\\y", 96 * GB, 0, "")
        ])),
        BadgeTier::Red,
        "the whole counts, not one item"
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
    settle(&mut visual, |cx| has_check(cx, "app\\node_modules"));
    // The scan was asked of the lane, for the folder.
    let asked: Vec<(String, Mode, String)> = lock(&fake.scans)
        .iter()
        .map(|(root, mode, lane, _)| (root.clone(), *mode, lane.clone()))
        .collect();
    assert_eq!(asked, [("C:\\Repos".to_string(), Mode::Junk, "cleanup".to_string())]);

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
    assert_eq!(role_of(&mut visual, "Found"), Some(Role::ListBox));
    for label in ["Rust builds", "Node packages"] {
        assert_eq!(role_check(&mut visual, label), Some(Role::CheckBox), "{label}");
        assert_eq!(checked(&mut visual, label), Some(false), "{label}");
    }
    for label in ["app\\target", "app\\node_modules", "app2\\node_modules"] {
        assert_eq!(role_check(&mut visual, label), Some(Role::ListBoxOption), "{label}");
        assert_eq!(checked(&mut visual, label), Some(false), "{label}");
    }
    // A row is named by its path, size and date, not the path alone.
    let row = checkbox(&mut visual, "app\\target").expect("the row is there");
    let name = row.label().expect("a row has a name").to_string();
    assert!(name.contains(&format_size(2 * GB)), "{name}");
    assert!(
        name.contains(&format_date(1_000, None, crate::i18n::language())),
        "{name}"
    );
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
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let all = format!("Recycle 3 · {}", format_size(2 * GB + 400 * MB));

    // A row: the button says how many and how much.
    click(&mut visual, ("cleanup-line", 1usize));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    assert!(enabled(&mut visual, &format!("Recycle 1 · {}", format_size(2 * GB))));
    // A heading is part-way when only some of its rows are chosen, and a click on it chooses the rest.
    click(&mut visual, ("cleanup-line", 3usize));
    assert_eq!(
        checkbox(&mut visual, "Node packages").and_then(|heading| heading.indeterminate()),
        Some(true)
    );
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
    assert!(enabled(&mut visual, "Select none"));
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
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));

    // Windows' own dialog was cancelled partway: the last one is still there, and no scan finds it again.
    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into(), "C:\\Repos\\app\\node_modules".into()];
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    // What a removed folder held is looked for again: a quiet second scan replaces the local guess.
    settle(&mut visual, |_| fake.scans().len() == 2);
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
    assert!(!has_check(&mut visual, "app\\node_modules"));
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
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-line", 1usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    // The person is told (a notification is an alert), and the list stays as it was.
    settle(&mut visual, |cx| {
        cx.update(|window, _| !window.find_all_by_role(Role::Alert).is_empty())
    });
    assert!(has_check(&mut visual, "app\\target"));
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
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    // The person is told (a notification is an alert).
    settle(&mut visual, |cx| {
        cx.update(|window, _| !window.find_all_by_role(Role::Alert).is_empty())
    });
    // Nothing was checked, so nothing leaves the list, and the button is usable again.
    assert!(has_check(&mut visual, "app\\target"));
    let again = format!("Recycle 1 · {}", format_size(2 * GB));
    settle(&mut visual, |cx| enabled(cx, &again));
}

#[gpui_kit::test]
fn recycling_asks_first_with_what_goes_and_cancel_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    // The question is how many and how much, asked before anything goes.
    let asked = by_id(&mut visual, "confirm");
    assert_eq!(asked.label(), Some("Move to the Recycle Bin"));
    let message = asked.description().unwrap_or_default().to_string();
    assert!(message.contains("3 folders"), "{message}");
    assert!(message.contains(&format_size(2 * GB + 400 * MB)), "{message}");
    assert_eq!(disk.ops().len(), 0, "nothing went before the answer");
    // Cancel keeps the list, and nothing goes.
    click(&mut visual, "confirm-cancel");
    visual.run_until_parked();
    assert_eq!(disk.ops().len(), 0);
    assert!(has_check(&mut visual, "app\\target"));
    // Answered, it goes through the explorer.
    *lock(&fake.gone) = vec![
        "C:\\Repos\\app\\target".into(),
        "C:\\Repos\\app\\node_modules".into(),
        "C:\\Repos\\app2\\node_modules".into(),
    ];
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert_eq!(disk.ops().len(), 1);
}

/// Bug: on a share the button and the question spoke of the Recycle Bin and of Ctrl+Z, and the notice said "Recycled".
#[gpui_kit::test]
fn on_a_drive_with_no_recycle_bin_they_are_said_to_go_for_good(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder(
        r"\\server\team",
        vec![
            file(r"\\server\team", "a.mkv", 3 * GB, 1),
            file(r"\\server\team", "b.mkv", 2 * GB, 1),
        ],
    );
    with_explorer(&mut visual, &disk);
    let films = [r"\\server\team\a.mkv", r"\\server\team\b.mkv"];
    let fake = Fake::new();
    let found = films.iter().map(|film| item(film, 2 * GB, 1, "video")).collect();
    fake.answer(Kind::Big, Answer::Found(scan_of(found)));
    let view = open_dialog(&mut visual, r"\\server\team", Kind::Big, &fake);
    settle(&mut visual, |cx| has_check(cx, "a.mkv"));
    assert_eq!(
        label_of(&mut visual, "cleanup-recycle").as_deref(),
        Some("Delete for good")
    );
    assert!(!has_id(&mut visual, "cleanup-delete-for-good"), "one button says it");

    let said = Rc::new(std::cell::Cell::new(None));
    let heard = said.clone();
    let model = view.read_with(&visual, |view, _| view.model().clone());
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&model, move |_, event: &CleanupEvent, _| {
            if let CleanupEvent::Recycled { for_good, .. } = event {
                heard.set(Some(*for_good));
            }
        })
    });
    let question = |visual: &mut VisualTestContext| {
        click(visual, "cleanup-recycle");
        let asked = by_id(visual, "confirm");
        assert_eq!(asked.label(), Some("Delete for good"));
        asked.description().unwrap_or_default().to_string()
    };
    click(&mut visual, ("cleanup-line", 1usize));
    let one = question(&mut visual);
    assert!(one.contains(".mkv") && one.contains("for good?"), "{one}");
    click(&mut visual, "confirm-cancel");
    click(&mut visual, ("cleanup-line", 2usize));
    let both = question(&mut visual);
    assert!(both.contains("2 files for good?"), "{both}");
    *lock(&fake.gone) = films.map(String::from).to_vec();
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "a.mkv"));
    assert_eq!(said.get(), Some(true));
}

/// Beside Recycle, and always asked about, whatever Settings say of recycling: nothing brings it back.
#[gpui_kit::test]
fn what_is_chosen_can_be_deleted_for_good_once_that_is_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    with_explorer(&mut visual, &disk);
    visual.update(|_, cx| state::update(cx, |settings| settings.cleanup.confirm_before_recycle = false));
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let said = Rc::new(std::cell::Cell::new(None));
    let heard = said.clone();
    let model = view.read_with(&visual, |view, _| view.model().clone());
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&model, move |_, event: &CleanupEvent, _| {
            if let CleanupEvent::Recycled { for_good, .. } = event {
                heard.set(Some(*for_good));
            }
        })
    });
    assert_eq!(disabled_id(&mut visual, "cleanup-delete-for-good"), Some(true));
    click(&mut visual, ("cleanup-line", 1usize));
    click(&mut visual, "cleanup-delete-for-good");
    let asked = by_id(&mut visual, "confirm");
    assert_eq!(asked.label(), Some("Delete for good"));
    let message = asked.description().unwrap_or_default().to_string();
    assert!(message.contains("“target” for good?"), "{message}");
    click(&mut visual, "confirm-cancel");
    visual.run_until_parked();
    assert_eq!(disk.ops().len(), 0);

    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into()];
    click(&mut visual, "cleanup-delete-for-good");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert_eq!(
        disk.ops(),
        [FileOp::Delete {
            paths: vec!["C:\\Repos\\app\\target".into()],
            how: explorer::Deleting::ForGood,
            confirm: explorer::Confirmation::Skip,
        }]
    );
    assert_eq!(said.get(), Some(true));
}

/// The two that take the chosen away are beside each other, and in the dialog also where it is at its narrowest.
#[gpui_kit::test]
fn the_buttons_that_delete_are_in_the_dialog_in_a_narrow_window_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-helper", 0usize));
    for (width, one_line) in [(1000., true), (760., true), (560., false)] {
        visual.simulate_resize(size(px(width), px(700.)));
        visual.run_until_parked();
        let [dialog, for_good, recycle] =
            ["surface", "cleanup-delete-for-good", "cleanup-recycle"].map(|id| bounds_of(&mut visual, id));
        if one_line {
            assert_eq!(for_good.top(), recycle.top());
            assert!(for_good.right() < recycle.left(), "{for_good:?} / {recycle:?}");
        }
        assert!(
            for_good.left() > dialog.left() && recycle.right() < dialog.right(),
            "{for_good:?} / {recycle:?} in {dialog:?}"
        );
        assert!(recycle.bottom() < dialog.bottom(), "{recycle:?} in {dialog:?}");
    }
}

#[gpui_kit::test]
fn recycling_skips_the_question_when_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    with_explorer(&mut visual, &disk);
    visual.update(|_, cx| state::update(cx, |settings| settings.cleanup.confirm_before_recycle = false));
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-line", 1usize));
    click(&mut visual, "cleanup-recycle");
    // No question: it goes at once.
    assert!(!has_id(&mut visual, "confirm"));
    settle(&mut visual, |_| disk.ops().len() == 1);
}

#[gpui_kit::test]
fn recycling_says_what_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let said: Rc<std::cell::RefCell<Vec<CleanupEvent>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = said.clone();
    let model = view.read_with(&visual, |view, _| view.model().clone());
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&model, move |_, event: &CleanupEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into()];
    click(&mut visual, ("cleanup-line", 1usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert!(
        matches!(said.borrow().as_slice(), [CleanupEvent::Recycled { kind: Kind::Junk, count: 1, size, stayed: 0, for_good: false }] if *size == 2 * GB),
        "{:?}",
        said.borrow()
    );
    // And the window says it, once.
    assert_eq!(testing::notices(&mut visual), 1);
}

/// A recycle Windows' own question was cancelled partway through says how many stayed: they are still listed
/// and still chosen.
#[gpui_kit::test]
fn a_partly_cancelled_recycle_says_what_stayed(cx: &mut TestAppContext) {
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
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let said: Rc<std::cell::RefCell<Vec<CleanupEvent>>> = Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = said.clone();
    let model = view.read_with(&visual, |view, _| view.model().clone());
    let _subscription = visual.update(|_, cx| {
        cx.subscribe(&model, move |_, event: &CleanupEvent, _| {
            heard.borrow_mut().push(event.clone());
        })
    });
    // All three were asked for; only the first went (Windows' question was cancelled after it).
    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into()];
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert!(
        matches!(
            said.borrow().as_slice(),
            [CleanupEvent::Recycled {
                kind: Kind::Junk,
                count: 1,
                stayed: 2,
                ..
            }]
        ),
        "{:?}",
        said.borrow()
    );
    // What stayed is still there to choose (and still chosen).
    assert_eq!(checked(&mut visual, "app\\node_modules"), Some(true));
    assert_eq!(checked(&mut visual, "app2\\node_modules"), Some(true));
}

/// After a recycle and its quiet rescan, a shorter list offers to look for folders that are now empty: pressing
/// the offer shows Empty folders and looks, and recycles nothing by itself.
#[gpui_kit::test]
fn a_recycle_that_shortens_the_list_offers_to_check_for_empty_folders(cx: &mut TestAppContext) {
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
    fake.answer(
        Kind::Empty,
        Answer::Found(scan_of(vec![item("C:\\Repos\\app\\cache", 0, 0, "")])),
    );
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    *lock(&fake.gone) = vec!["C:\\Repos\\app\\target".into()];
    click(&mut visual, ("cleanup-helper", 0usize));
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    // The quiet rescan lists two where three were: the footer offers to look for what is empty now.
    settle(&mut visual, |cx| has(cx, "Check for folders that are now empty"));
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).kind()),
        Kind::Junk
    );
    // The notice of what went is over the offer where the footer has two lines, as it does with the tests' font.
    visual.update(WindowExt::clear_notifications);
    settle(&mut visual, |cx| testing::notices(cx) == 0);
    click(&mut visual, "cleanup-check-empties");
    settle(&mut visual, |cx| has_check(cx, "app\\cache"));
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).kind()),
        Kind::Empty
    );
    assert_eq!(fake.scans().last(), Some(&Mode::Empty));
    assert!(!has(&mut visual, "Check for folders that are now empty"));
    // Only what the person asks for is recycled: the offer did nothing by itself.
    assert_eq!(disk.ops().len(), 1);
}

#[gpui_kit::test]
fn ignoring_a_folder_saves_it_takes_it_out_and_shows_it_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    // Ignore the first row.
    click(&mut visual, ("cleanup-ignore", 1usize));
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).cleanup.keep.clone()),
        ["C:\\Repos\\app\\target"]
    );
    // Looked for again, and out of the list.
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert_eq!(fake.scans().len(), 2);
    // A shorter list after an ignore is no recycle: it doesn't offer to look for empty folders.
    assert!(!has(&mut visual, "Check for folders that are now empty"));
    // The strip lists it, with a way to show it again.
    assert_eq!(role_of(&mut visual, "Ignored (1)"), Some(Role::Group));
    click(&mut visual, ("cleanup-unignore", 0usize));
    assert!(visual.update(|_, cx| state::settings(cx).cleanup.keep.is_empty()));
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    assert!(!has(&mut visual, "Ignored (1)"));
}

#[gpui_kit::test]
fn a_saved_ignored_folder_is_never_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| state::update(cx, |settings| settings.cleanup.keep = vec!["C:\\Repos\\app".into()]));
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app2\\node_modules"));
    // The folder and what is below it are left out.
    assert!(!has_check(&mut visual, "app\\target"));
    assert!(!has_check(&mut visual, "app\\node_modules"));
    assert_eq!(role_of(&mut visual, "Ignored (1)"), Some(Role::Group));
}

#[gpui_kit::test]
fn the_kind_picked_last_is_read_from_settings_and_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| state::update(cx, |settings| settings.cleanup.last_kind = Some("Empty".into())));
    let fake = Fake::new();
    let source = source(&fake);
    let view = visual
        .update(|window, cx| open_with(window, cx, &Location::parse("C:\\Repos"), None, source))
        .expect("the dialog opens");
    visual.run_until_parked();
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).kind()),
        Kind::Empty
    );
    assert_eq!(fake.scans(), [Mode::Empty]);
    // Picking another saves it for next time.
    click(&mut visual, ("cleanup-kind", 3usize));
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).cleanup.last_kind.clone()),
        Some("Big".to_string())
    );
}

#[test]
fn a_saved_kind_is_read_by_name_and_unknown_ones_are_junk() {
    assert_eq!(Kind::from_saved(None), Kind::Junk);
    assert_eq!(Kind::from_saved(Some("Big")), Kind::Big);
    assert_eq!(Kind::from_saved(Some("empty")), Kind::Empty, "compared without case");
    assert_eq!(Kind::from_saved(Some("Nonsense")), Kind::Junk);
}

#[gpui_kit::test]
fn the_saved_big_files_size_and_prefetch_are_read_from_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.cleanup.big_at_least = Some(4 * GB);
            settings.cleanup.prefetch = false;
        });
    });
    let fake = Fake::new();
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    // The saved size is the smallest size listed, and the one looked for.
    assert_eq!(fake.scans(), [Mode::Big { at_least: 4 * GB }]);
    assert!(!view.read_with(&visual, |view, cx| view.model().read(cx).prefetch()));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find_by_label("Minimum size").value(), Some("4.0 GB"));
    });
    // Picking another saves it.
    let at_least = view.read_with(&visual, |view, _| view.at_least.clone());
    confirm(&mut visual, &at_least, "10 GB");
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).cleanup.big_at_least),
        Some(10 * GB)
    );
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
    assert_eq!(role_of(&mut visual, "Minimum size"), Some(Role::ComboBox));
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
    settle(&mut visual, |cx| has_check(cx, "big.iso"));
    assert_eq!(fake.scans().len(), 2);
}

/// Stop is one press: between it and the cancelled answer the notice says it is stopping, with Stop out of use,
/// and then the stopped notice takes its place.
#[gpui_kit::test]
fn stopping_says_so_until_the_cancelled_answer_comes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    // The engine takes a moment to stop: the answer is held until the test sends it.
    fake.holds_cancel.store(true, Ordering::SeqCst);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "Looking below “Repos”…"), Some(Role::Status));
    click(&mut visual, "cleanup-stop");
    assert_eq!(fake.cancels.load(Ordering::SeqCst), 1);
    // It says it is stopping, and Stop can't be pressed again.
    assert_eq!(role_of(&mut visual, "Stopping…"), Some(Role::Status));
    assert_eq!(disabled(&mut visual, "Stop"), Some(true));
    // The engine answers that it was cancelled: the stopped notice, with Look again, takes its place.
    let held = lock(&fake.held).take().expect("the scan is held");
    held.try_send(Err(CallError::Cancelled)).ok();
    settle(&mut visual, |cx| has(cx, "Stopped before it finished"));
    assert!(!has(&mut visual, "Stopping…"));
    assert_eq!(role_of(&mut visual, "Stopped before it finished"), Some(Role::Status));
    assert!(enabled(&mut visual, "Look again"));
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
    settle(&mut visual, |cx| has_check(cx, "x.tmp"));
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
    // Retry looks again, and what it finds is listed.
    fake.answer(
        Kind::Junk,
        Answer::Found(scan_of(vec![item("C:\\Repos\\left.tmp", 5, 9, "Temporary files")])),
    );
    click(&mut visual, "cleanup-retry");
    settle(&mut visual, |cx| has_check(cx, "left.tmp"));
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
    settle(&mut visual, |cx| has_check(cx, "a.iso"));
    // The box shows the size in force; picking another from its list looks again.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Minimum size").is_some());
    });
    let at_least = view.read_with(&visual, |v, _| v.at_least.clone());
    confirm(&mut visual, &at_least, "4.0 GB");
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find_by_label("Minimum size").value(),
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
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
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

/// Shift and a click, and Shift+Space, do to every row since the one before what was done to that one.
#[gpui_kit::test]
fn shift_chooses_and_unchooses_a_run_of_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let files = (1..=6u64).map(|n| item(&format!("C:\\Repos\\{n}.iso"), (10 - n) * GB, 0, "Disk images"));
    fake.answer(Kind::Big, Answer::Found(scan_of(files.collect())));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    settle(&mut visual, |cx| has_check(cx, "1.iso"));
    let chosen = |visual: &mut VisualTestContext| {
        let is_on = |n: &usize| by_id(visual, ("cleanup-line", *n)).selected() == Some(true);
        (1..=6usize).filter(is_on).collect::<Vec<_>>()
    };
    // The heading is line 0.
    click_line(&mut visual, 2, Modifiers::none());
    click_line(&mut visual, 5, Modifiers::shift());
    assert_eq!(chosen(&mut visual), [2, 3, 4, 5]);
    click_line(&mut visual, 5, Modifiers::none());
    click_line(&mut visual, 3, Modifiers::shift());
    assert_eq!(chosen(&mut visual), [2]);

    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| window.focus(&focus, cx));
    for key in ["home", "down", "down", "down", "space", "down", "down", "shift-space"] {
        testing::press(&mut visual, key);
    }
    assert_eq!(chosen(&mut visual), [2, 3, 4, 5]);
}

/// Clicks line `ix` of the results with `modifiers` held.
fn click_line(cx: &mut VisualTestContext, ix: usize, modifiers: Modifiers) {
    let at = by_id(cx, ("cleanup-line", ix)).bounds().center();
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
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

/// The dialog's own Escape is a key binding, which would run before a listener on the box.
#[gpui_kit::test]
fn escape_clears_the_search_before_it_closes_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Hold);
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    visual.run_until_parked();
    let query = view.read_with(&visual, |view, _| view.query.clone());
    visual.update(|window, cx| query.update(cx, |query, cx| query.focus(window, cx)));
    visual.simulate_input("rust");
    visual.run_until_parked();
    for (typed, open) in [("rust", true), ("", false)] {
        assert_eq!(query.read_with(&visual, |query, _| query.value().to_string()), typed);
        visual.update(|window, cx| {
            window.press("escape", cx);
        });
        visual.run_until_parked();
        visual.update(|window, cx| assert_eq!(window.has_active_dialog(cx), open, "after {typed:?}"));
    }
}

#[gpui_kit::test]
fn letting_go_of_the_model_stops_the_scan_it_started(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Hold);
    let source = source(&fake);
    let model = visual
        .update(|_, cx| cx.new(|cx| Cleanup::new("C:\\Repos".into(), Kind::Junk, source, Ignored::default(), cx)));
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
fn showing_an_item_opens_its_folder_and_leaves_the_dialog_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    disk.folder("C:\\Repos", vec![folder("C:\\Repos", "app")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-reveal", 1usize));
    visual.update(|window, cx| assert!(window.has_active_dialog(cx), "revealing must not close the dialog"));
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
    settle(&mut visual, |cx| has_check(cx, "تطبيق\\target"));
    // Names are exposed as they are, without the layout-only isolates.
    assert_eq!(role_check(&mut visual, "تطبيق\\target"), Some(Role::ListBoxOption));
    assert_eq!(role_check(&mut visual, "بناء"), Some(Role::CheckBox));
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
    settle(&mut visual, |cx| has_check(cx, "~$report.docx"));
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
    settle(&mut visual, |cx| has_check(cx, "a.iso"));
    assert_eq!(fake.scans()[1], Mode::Big { at_least: GB });
    visual.update(|window, _| {
        assert_eq!(window.find_by_label("Big files").selected(), Some(true));
        assert_eq!(window.find_by_label("Temporary files").selected(), Some(false));
        assert_eq!(window.find_by_label("Minimum size").value(), Some("1.0 GB"));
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
    settle(&mut visual, |cx| has_check(cx, "a.jpg"));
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
    settle(&mut visual, |cx| has_check(cx, "C:\\Repos\\app\\target"));
    assert_eq!(asked.borrow().len(), before);
}

/// A page is the rows the viewport holds, whatever their number (it was eight, always).
#[test]
fn a_page_is_the_rows_the_viewport_holds() {
    use super::dialog::page_rows;
    assert_eq!(page_rows(px(480.), px(16.)), 10);
    assert_eq!(page_rows(px(960.), px(16.)), 20);
    assert_eq!(page_rows(px(10.), px(16.)), 1);
}

/// The dialog takes most of the window's width, up to what it reads well at, and never less than its floor.
#[test]
fn the_dialogs_width_follows_the_window() {
    use super::dialog::dialog_width;
    assert_eq!(dialog_width(px(1000.)), px(920.), "92% of the window");
    assert_eq!(dialog_width(px(2000.)), px(960.), "no wider than it reads well at");
    assert_eq!(dialog_width(px(400.)), px(520.), "never under the floor");
}

/// Opened in the tests' 1000 px window, the dialog is 920 px wide.
#[gpui_kit::test]
fn the_dialog_opens_at_the_width_the_window_allows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    visual.run_until_parked();
    assert_eq!(bounds_of(&mut visual, "surface").size.width, px(920.));
}

/// The root reads as a breadcrumb: its drive, then each folder below it (Arabic names too), each a step of its own.
#[test]
fn a_root_reads_as_its_drive_then_its_folders() {
    use super::dialog::crumb_names;
    assert_eq!(crumb_names("C:\\Repos\\app"), ["C:", "Repos", "app"]);
    assert_eq!(crumb_names("C:\\"), ["C:"], "the drive alone");
    assert_eq!(crumb_names("C:\\مشاريع\\تطبيق"), ["C:", "مشاريع", "تطبيق"]);
    assert_eq!(crumb_names("\\\\server\\share\\x"), ["\\\\server", "share", "x"]);
}

/// The header's breadcrumb is named with the whole root, which is also its tooltip.
#[gpui_kit::test]
fn the_header_names_the_root(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let _view = open_dialog(&mut visual, "C:\\Repos\\app", Kind::Junk, &fake);
    visual.run_until_parked();
    assert_eq!(
        label_of(&mut visual, "cleanup-root"),
        Some("C:\\Repos\\app".to_string())
    );
    assert_eq!(role_of(&mut visual, "C:\\Repos\\app"), Some(Role::Group));
}

/// Changing the folder asks for one (starting at the root), then looks in the new one.
#[gpui_kit::test]
fn changing_the_folder_rescans_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    pickers::fake::answer_with(vec![Ok(vec!["D:\\Data".to_string()])]);
    click(&mut visual, "cleanup-change-folder");
    settle(&mut visual, |_| {
        lock(&fake.scans).iter().any(|(root, ..)| root == "D:\\Data")
    });
    // The dialog now names the new folder everywhere, and the model looks there.
    assert_eq!(label_of(&mut visual, "cleanup-root"), Some("D:\\Data".to_string()));
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).root().to_string()),
        "D:\\Data"
    );
    // The picker was asked for one folder, starting where the dialog was.
    let asked = pickers::fake::asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].kind, pickers::Kind::Folders { multiple: false });
    assert_eq!(asked[0].options.start.as_deref(), Some("C:\\Repos"));
}

/// The dialog is shown again for another folder, and a question that came up meanwhile stays.
#[gpui_kit::test]
fn changing_the_folder_leaves_the_question_over_the_dialog_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    visual.run_until_parked();
    pickers::fake::answer_with(vec![Ok(vec!["D:\\Data".to_string()])]);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("cleanup-change-folder", cx);
        crate::dialogs::interrupt(window, cx);
    });
    settle(&mut visual, |cx| {
        label_of(cx, "cleanup-root").as_deref() == Some("D:\\Data")
    });
    // The dialog closes, and the question is what is left.
    testing::press(&mut visual, "escape");
    assert!(!has_id(&mut visual, "cleanup-root"));
    assert!(has_id(&mut visual, "confirm-cancel"));
}

/// A picked name that reads as something else than a folder on a disk (a folder inside an archive, say) is
/// refused, and the dialog says why and stays where it was.
#[gpui_kit::test]
fn changing_to_something_that_is_no_disk_folder_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    visual.run_until_parked();
    let before = lock(&fake.scans).len();
    pickers::fake::answer_with(vec![Ok(vec!["C:\\Work\\photos.zip\\2024".to_string()])]);
    click(&mut visual, "cleanup-change-folder");
    visual.run_until_parked();
    assert_eq!(lock(&fake.scans).len(), before, "nothing looked there");
    assert_eq!(label_of(&mut visual, "cleanup-root"), Some("C:\\Repos".to_string()));
    // It says why (a notice is an alert).
    assert_eq!(testing::notices(&mut visual), 1);
}

/// Until the scan has said anything, the results are drawn as rows still coming; once it reports progress the
/// notice says the phase and what it found, and the skeleton gives way to it.
#[gpui_kit::test]
fn a_scan_with_nothing_to_show_yet_draws_skeleton_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    assert!(
        has_id(&mut visual, "cleanup-skeleton"),
        "the results are drawn as loading"
    );
    assert_eq!(role_of(&mut visual, "Looking below “Repos”…"), Some(Role::Status));
    fake.send(Kind::Big, progress(Phase::Searching, 2, 0, MB));
    settle(&mut visual, |cx| has_id(cx, "cleanup-progress-facts"));
    assert!(
        !has_id(&mut visual, "cleanup-skeleton"),
        "the notice has something to say"
    );
    click(&mut visual, "cleanup-stop");
    settle(&mut visual, |cx| has(cx, "Stopped before it finished"));
    assert!(!has_id(&mut visual, "cleanup-skeleton"));
}

#[gpui_kit::test]
fn page_keys_move_by_a_page_and_ctrl_a_chooses_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let items: Vec<Item> = (0..40)
        .map(|i| item(&format!("C:\\Repos\\f{i:02}.bin"), 10, 0, "Rust builds"))
        .collect();
    fake.answer(Kind::Junk, Answer::Found(scan_of(items)));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "f00.bin"));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
    });
    let page = view.read_with(&visual, |view, _| view.page());
    assert!(page > 1);
    visual.update(|window, cx| window.press("pagedown", cx));
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), page);
    visual.update(|window, cx| window.press("pageup", cx));
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 0);
    // Ctrl+A chooses everything listed, as Select all does.
    visual.update(|window, cx| window.press("ctrl-a", cx));
    visual.run_until_parked();
    assert_eq!(checked(&mut visual, "f00.bin"), Some(true));
    assert_eq!(checked(&mut visual, "Rust builds"), Some(true));
    // Every item is chosen, the ones the virtualized list isn't drawing too.
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).chosen().len()),
        40
    );
}

/// A running scan shows its phase, what it found so far, how long it ran, and a bar: no total is known, so the
/// bar can only say something is going on.
#[gpui_kit::test]
fn a_running_scan_says_its_phase_and_what_it_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    fake.says(Kind::Big, [progress(Phase::Searching, 3, 0, 5 * MB)]);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    visual.run_until_parked();
    // What it found so far, and how long it has run, beside a bar that has no total to fill.
    assert_eq!(role_of(&mut visual, "Looking below “Repos”…"), Some(Role::Status));
    assert_eq!(
        label_of(&mut visual, "cleanup-progress-facts"),
        Some(format!("3 files · {}", format_size(5 * MB)))
    );
    assert!(label_of(&mut visual, "cleanup-progress-time").is_some());
    assert_eq!(
        by_id(&mut visual, "cleanup-progress").role(),
        Some(Role::ProgressIndicator)
    );
    // The phase changes as it goes, and its words with it.
    fake.send(Kind::Big, progress(Phase::Sizing, 9, 0, 12 * MB));
    settle(&mut visual, |cx| has(cx, "Measuring sizes…"));
    assert_eq!(
        label_of(&mut visual, "cleanup-progress-facts"),
        Some(format!("9 files · {}", format_size(12 * MB)))
    );
    fake.send(Kind::Big, progress(Phase::Done, 9, 0, 12 * MB));
    settle(&mut visual, |cx| has(cx, "Finishing…"));
}

/// What a look that was replaced says later is dropped: another kind's notice mustn't show it.
#[gpui_kit::test]
fn a_stale_runs_progress_is_ignored_after_another_kind_is_picked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Big, Answer::Hold);
    fake.answer(Kind::Temporary, Answer::Hold);
    fake.says(Kind::Big, [progress(Phase::Sizing, 5, 0, 5 * MB)]);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    settle(&mut visual, |cx| has(cx, "Measuring sizes…"));
    // Another kind is picked: its look starts from nothing.
    click(&mut visual, ("cleanup-kind", 2usize));
    assert_eq!(role_of(&mut visual, "Looking below “Repos”…"), Some(Role::Status));
    assert!(!has_id(&mut visual, "cleanup-progress-facts"));
    // The old look goes on, but what it says is not shown.
    fake.send(Kind::Big, progress(Phase::Sizing, 99, 0, 99 * MB));
    visual.run_until_parked();
    assert!(!has_id(&mut visual, "cleanup-progress-facts"));
}

/// Stop works from a scan that has reported progress, and its progress goes with it.
#[gpui_kit::test]
fn stop_from_the_progress_state_stops_the_scan(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Hold);
    fake.says(Kind::Junk, [progress(Phase::Searching, 2, 4, MB)]);
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_id(cx, "cleanup-progress-facts"));
    click(&mut visual, "cleanup-stop");
    settle(&mut visual, |cx| has(cx, "Stopped before it finished"));
    assert_eq!(fake.cancels.load(Ordering::SeqCst), 1);
    assert!(!has_id(&mut visual, "cleanup-progress-facts"));
    assert!(!has_id(&mut visual, "cleanup-progress"));
}

/// The results are one list: its rows are options, its headings toggles, and a screen reader hears the line that the
/// keyboard is on. Bug: that line was said to be selected, and whether an item is chosen wasn't said at all.
#[gpui_kit::test]
fn the_results_are_a_listbox_and_the_keyboards_line_is_heard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    assert_eq!(role_of(&mut visual, "Found"), Some(Role::ListBox));
    // Its items are the list's options; a heading is a toggle.
    assert_eq!(role_check(&mut visual, "app\\target"), Some(Role::ListBoxOption));
    assert_eq!(role_check(&mut visual, "Rust builds"), Some(Role::CheckBox));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| window.focus(&focus, cx));
    let first = testing::heard(&mut visual);
    assert!(
        first.starts_with("Rust builds") && first.ends_with("CheckBox"),
        "{first}"
    );
    // The keyboard goes on, and Space chooses what it is on.
    testing::press(&mut visual, "down");
    let item = testing::heard(&mut visual);
    assert!(item.starts_with("app\\target"), "{item}");
    let was = checked(&mut visual, "app\\target");
    assert_eq!(item.ends_with("ListBoxOption, selected"), was == Some(true), "{item}");
    testing::press(&mut visual, "space");
    let item = testing::heard(&mut visual);
    assert_eq!(item.ends_with("ListBoxOption, selected"), was == Some(false), "{item}");
}

/// A row is named by what it found (path, size, date), not by the buttons it holds.
/// The headings and the rows reach from edge to edge of the list, so the sizes stand under one another.
#[gpui_kit::test]
fn every_line_is_as_wide_as_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let fake = Fake::new();
        fake.answer(Kind::Junk, Answer::Found(junk_scan()));
        let mut visual = window(cx);
        testing::set_rtl(rtl);
        open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
        settle(&mut visual, |cx| has_id(cx, ("cleanup-line", 0usize)));
        let list = bounds_of(&mut visual, "cleanup-found");
        for ix in 0..5usize {
            let line = by_id(&mut visual, ("cleanup-line", ix)).bounds();
            assert_eq!(
                (line.left(), line.right()),
                (list.left(), list.right()),
                "rtl {rtl}, line {ix}"
            );
        }
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn a_rows_name_is_its_path_size_and_date_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let name = checkbox(&mut visual, "app\\target")
        .and_then(|row| row.label().map(ToString::to_string))
        .expect("the row is there");
    let expected = crate::i18n::join(
        &[
            "app\\target".to_string(),
            format_size(2 * GB),
            format_date(1_000, None, crate::i18n::language()),
        ],
        crate::i18n::Separator::Comma,
    );
    assert_eq!(name, expected);
    assert!(!name.contains("Show it in its folder"), "{name}");
    assert!(!name.contains("Ignore"), "{name}");
}

/// A virtualized list holds a row for everything on screen, but only the row the keyboard is on offers its
/// buttons to Tab.
#[gpui_kit::test]
fn only_the_cursor_rows_buttons_are_in_the_tab_ring(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    // The lines are: a heading, an item, a heading, an item, an item.
    let handle = |view: &CleanupDialog, ix: usize| view.row_focus.borrow().get(&ix).map(|handles| handles[0].clone());
    let first = view
        .read_with(&visual, |view, _| handle(view, 1))
        .expect("the first item was drawn");
    let second = view
        .read_with(&visual, |view, _| handle(view, 3))
        .expect("the second item was drawn");
    // The keyboard starts on the first line: put it on the first item.
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("down", cx);
    });
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 1);
    assert!(
        testing::tab_reaches(&mut visual, &first),
        "the cursor row's button is reached"
    );
    assert!(!testing::tab_reaches(&mut visual, &second), "another row's is not");
    // The cursor moves: the ring moves with it.
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("down", cx);
        window.press("down", cx);
    });
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 3);
    assert!(
        testing::tab_reaches(&mut visual, &second),
        "the new cursor row's is reached"
    );
    assert!(
        !testing::tab_reaches(&mut visual, &first),
        "the old row's left the ring"
    );
}

#[test]
fn a_group_label_from_core_is_translated_when_glint_knows_it() {
    let _guard = testing::lock();
    let known = vec![item("C:\\a\\build", 10, 0, "Rust builds")];
    let unknown = vec![item("C:\\a\\x", 10, 0, "Some new tool's cache")];
    let (known, unknown) = speaking(Language::Pseudo, || {
        (groups_of(Kind::Junk, &known), groups_of(Kind::Junk, &unknown))
    });
    assert!(known[0].title.starts_with('['), "{}", known[0].title);
    assert_eq!(unknown[0].title, "Some new tool's cache");
}

#[gpui_kit::test]
fn headings_and_the_footer_say_what_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    fake.answer(
        Kind::Empty,
        Answer::Found(scan_of(vec![
            item("C:\\Repos\\a\\x", 0, 0, ""),
            item("C:\\Repos\\a\\y", 0, 0, ""),
        ])),
    );
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let total = 2 * GB + 400 * MB;
    // Nothing chosen: the choice is still a line, before what was found.
    let summary = label_of(&mut visual, "cleanup-summary").expect("the footer has a name");
    assert!(summary.starts_with("0 of 3 chosen"), "{summary}");
    assert!(summary.contains("3 folders"), "{summary}");
    // A heading says how many it holds and their size.
    let heading = checkbox(&mut visual, "Rust builds")
        .and_then(|heading| heading.label().map(ToString::to_string))
        .expect("the heading is there");
    assert!(heading.contains("1 folder"), "{heading}");
    assert!(heading.contains(&format_size(2 * GB)), "{heading}");
    // Chosen, it says what of them is chosen, against the whole.
    click(&mut visual, ("cleanup-line", 0usize));
    let heading = checkbox(&mut visual, "Rust builds")
        .and_then(|heading| heading.label().map(ToString::to_string))
        .expect("the heading is there");
    assert!(heading.contains("1 chosen"), "{heading}");
    let said = label_of(&mut visual, "cleanup-summary").expect("the footer has a name");
    assert!(
        said.starts_with(&format!(
            "1 of 3 chosen · {} of {}",
            format_size(2 * GB),
            format_size(total)
        )),
        "{said}"
    );
    click(&mut visual, ("cleanup-helper", 0usize));
    let said = label_of(&mut visual, "cleanup-summary").expect("the footer has a name");
    assert!(
        said.starts_with(&format!(
            "3 of 3 chosen · {} of {}",
            format_size(total),
            format_size(total)
        )),
        "{said}"
    );
    // Empty folders have no size: the count alone.
    click(&mut visual, ("cleanup-kind", 1usize));
    settle(&mut visual, |cx| has_check(cx, "a\\x"));
    click(&mut visual, ("cleanup-helper", 0usize));
    let said = label_of(&mut visual, "cleanup-summary").expect("the footer has a name");
    assert!(said.starts_with("2 of 2 chosen"), "{said}");
}

/// More found than listed: the footer says so and offers to list everything. Asking looks again for the whole
/// answer with a limit past the cap, keeps what was chosen, and stops offering once it is all there.
#[gpui_kit::test]
fn more_offers_a_wide_look_that_keeps_the_choice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let mut capped = junk_scan();
    capped.more = 2;
    fake.answer(Kind::Junk, Answer::Found(capped));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    // The line says what was left out, and the footer offers it.
    let line = label_of(&mut visual, "cleanup-summary").expect("the footer has a name");
    assert!(line.contains("the 3 biggest listed"), "{line}");
    assert!(has(&mut visual, "Show everything"));
    click(&mut visual, ("cleanup-line", 1usize));
    // The next look answers the whole list.
    let full = scan_of(vec![
        item("C:\\Repos\\app\\target", 2 * GB, 1_000, "Rust builds"),
        item("C:\\Repos\\app\\node_modules", 300 * MB, 2_000, "Node packages"),
        item("C:\\Repos\\app2\\node_modules", 100 * MB, 3_000, "Node packages"),
        item("C:\\Repos\\big\\target", 50 * MB, 4_000, "Rust builds"),
        item("C:\\Repos\\big\\node_modules", 5 * MB, 5_000, "Node packages"),
    ]);
    fake.answer(Kind::Junk, Answer::Found(full));
    click(&mut visual, "cleanup-show-everything");
    settle(&mut visual, |_| fake.scans().len() == 2);
    // It asked for everything, for the same kind in the same lane; the first look was capped.
    assert_eq!(fake.scans()[1], Mode::Junk);
    assert_eq!(fake.limits()[1], usize::MAX);
    assert!(fake.limits()[0] < usize::MAX);
    settle(&mut visual, |cx| has_check(cx, "big\\target"));
    // The chosen path that still exists is still chosen, and everything listed means no second press.
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    assert!(
        view.read_with(&visual, |view, cx| view
            .model()
            .read(cx)
            .chosen()
            .contains("C:\\Repos\\app\\target")),
        "the choice is kept in the model too"
    );
    assert!(!has(&mut visual, "Show everything"));
}

/// While a look runs, the footer keeps the last line (greyed) and what it offered is disabled, not gone.
#[gpui_kit::test]
fn a_running_look_keeps_the_footers_line_and_disables_showing_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    let mut capped = junk_scan();
    capped.more = 2;
    fake.answer(Kind::Junk, Answer::Found(capped));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-line", 1usize));
    // A frame with the choice, as the person would see it before pressing.
    visual.update(TestWindowExt::render_frame);
    // The wide look is held: the line is the last answer's, and the action waits.
    fake.answer(Kind::Junk, Answer::Hold);
    click(&mut visual, "cleanup-show-everything");
    let line = label_of(&mut visual, "cleanup-summary").expect("the footer keeps its line");
    assert!(line.starts_with("1 of 3 chosen"), "{line}");
    assert_eq!(disabled_id(&mut visual, "cleanup-show-everything"), Some(true));
    // Let it answer: the choice that still exists stays, and the action goes.
    let held = lock(&fake.held).take().expect("the look is held");
    held.try_send(Ok(junk_scan())).ok();
    settle(&mut visual, |cx| !has_id(cx, "cleanup-show-everything"));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
}

/// While a recycle runs, everything but its progress is disabled, and nothing changes underneath it.
#[gpui_kit::test]
fn while_recycling_only_the_progress_stays_live(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos", vec![file("C:\\Repos", "a.iso", 5 * GB, 7)]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(
        Kind::Big,
        Answer::Found(scan_of(vec![item("C:\\Repos\\a.iso", 5 * GB, 7, "")])),
    );
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Big, &fake);
    settle(&mut visual, |cx| has_check(cx, "a.iso"));
    click(&mut visual, ("cleanup-helper", 0usize));
    let held = disk.hold_ops();
    click(&mut visual, "cleanup-recycle");
    click(&mut visual, "confirm-ok");
    // The kinds, the helpers, None, the rows, Refresh and the size box are disabled.
    assert_eq!(disabled(&mut visual, "Big files"), Some(true));
    assert_eq!(disabled(&mut visual, "Select all"), Some(true));
    assert_eq!(disabled(&mut visual, "Select none"), Some(true));
    assert_eq!(disabled(&mut visual, "Refresh"), Some(true));
    assert_eq!(disabled_id(&mut visual, "cleanup-at-least"), Some(true));
    assert_eq!(
        checkbox(&mut visual, "a.iso").and_then(|row| row.disabled()),
        Some(true)
    );
    // Clicks and keys change nothing: the kind, the choice and the size stay.
    click(&mut visual, ("cleanup-kind", 0usize));
    click(&mut visual, "cleanup-none");
    click(&mut visual, ("cleanup-helper", 1usize));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("space", cx);
    });
    assert_eq!(checked(&mut visual, "a.iso"), Some(true));
    let at_least = view.read_with(&visual, |view, _| view.at_least.clone());
    confirm(&mut visual, &at_least, "4.0 GB");
    assert_eq!(fake.scans(), [Mode::Big { at_least: GB }]);
    held.try_send(()).ok();
    settle(&mut visual, |cx| disabled(cx, "Big files") != Some(true));
}

#[gpui_kit::test]
fn typing_in_the_search_narrows_the_list_and_clearing_restores_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "node");
    // Only the rows whose path holds it, and only the heading they are under.
    assert!(has_check(&mut visual, "app\\node_modules"));
    assert!(has_check(&mut visual, "app2\\node_modules"));
    assert!(!has_check(&mut visual, "app\\target"));
    assert!(!has_check(&mut visual, "Rust builds"));
    let heading = checkbox(&mut visual, "Node packages").expect("the heading is there");
    let name = heading.label().expect("a heading has a name").to_string();
    assert!(name.contains("2 folders"), "the heading counts what is left: {name}");
    // The box's clear button empties it, and the list comes back whole.
    click(&mut visual, "clean");
    assert!(has_check(&mut visual, "app\\target"));
    assert!(has_check(&mut visual, "Rust builds"));
}

#[gpui_kit::test]
fn a_search_that_matches_nothing_says_so_and_can_be_cleared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "nothing like this");
    assert!(has(&mut visual, "Nothing matches"));
    assert!(!has_check(&mut visual, "app\\target"));
    click(&mut visual, "cleanup-clear-search");
    assert!(has_check(&mut visual, "app\\target"));
    assert_eq!(
        query.read_with(&visual, |input, _| input.value().to_string()),
        "",
        "the box is empty again"
    );
}

/// The lines of a role, in the order they are drawn.
fn labels(cx: &mut VisualTestContext, role: Role) -> Vec<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(role)
            .into_iter()
            .filter_map(|element| element.label().map(ToString::to_string))
            .collect()
    })
}

#[gpui_kit::test]
fn the_sort_control_orders_the_list_and_the_toggle_turns_it_round(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let first_heading = |cx: &mut VisualTestContext| labels(cx, Role::CheckBox).first().cloned().unwrap_or_default();
    // By size (the default), the biggest group and row first.
    assert!(first_heading(&mut visual).starts_with("Rust builds"));
    assert!(labels(&mut visual, Role::ListBoxOption)[0].starts_with("app\\target"));
    // By path, A to Z: Node packages' first path is before Rust builds'.
    let sort = view.read_with(&visual, |view, _| view.sort_key.clone());
    confirm(&mut visual, &sort, "Path");
    assert!(first_heading(&mut visual).starts_with("Node packages"));
    // Windows orders "app2" before "app\": the rows are in that order too.
    assert!(labels(&mut visual, Role::ListBoxOption)[0].starts_with("app2\\node_modules"));
    // The toggle turns it round: Z to A.
    click(&mut visual, ("cleanup-sort-direction", 0usize));
    assert!(first_heading(&mut visual).starts_with("Rust builds"));
    assert!(labels(&mut visual, Role::ListBoxOption)[0].starts_with("app\\target"));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find_by_label("Sort by").value(), Some("Path"));
    });
}

/// The grouping toggle is junk's own: ecosystems as before, or one heading per project that names the folder and
/// lists the ecosystems inside it, with their count and size.
#[gpui_kit::test]
fn the_grouping_toggle_switches_between_ecosystems_and_projects(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let group_by = view.read_with(&visual, |view, _| view.group_by.clone());
    assert!(has_check(&mut visual, "Rust builds"));
    assert!(has_check(&mut visual, "Node packages"));
    confirm(&mut visual, &group_by, "Project");
    let heading = checkbox(&mut visual, "app")
        .and_then(|heading| heading.label().map(ToString::to_string))
        .expect("the project's heading is there");
    assert!(heading.contains("Rust builds and Node packages"), "{heading}");
    assert!(heading.contains("2 folders"), "{heading}");
    assert!(heading.contains(&format_size(2 * GB + 300 * MB)), "{heading}");
    assert!(!has_check(&mut visual, "Rust builds"), "no ecosystem heading now");
    assert!(has_check(&mut visual, "app2"));
    // Back to ecosystems.
    confirm(&mut visual, &group_by, "Ecosystem");
    assert!(has_check(&mut visual, "Rust builds"));
    // The other kinds group as they did, and aren't offered the toggle.
    click(&mut visual, ("cleanup-kind", 3usize));
    visual.run_until_parked();
    assert!(has(&mut visual, "Minimum size"));
    assert!(!has(&mut visual, "Group by"));
    // Picking junk again keeps the dialog's choice: projects.
    confirm(&mut visual, &group_by, "Project");
    click(&mut visual, ("cleanup-kind", 0usize));
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    assert!(!has_check(&mut visual, "Rust builds"));
}

/// A heading's chevron folds its rows away: the heading stays, saying how many and how much, and the chevron
/// offers to show them again.
#[gpui_kit::test]
fn a_headings_chevron_folds_its_rows_and_keeps_its_heading(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let _view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    assert_eq!(
        label_of(&mut visual, ("cleanup-fold", 0usize)),
        Some("Fold Rust builds".to_string())
    );
    click(&mut visual, ("cleanup-fold", 0usize));
    assert!(
        !has_check(&mut visual, "app\\target"),
        "the folded group's rows are gone"
    );
    let heading = checkbox(&mut visual, "Rust builds")
        .and_then(|heading| heading.label().map(ToString::to_string))
        .expect("the heading is still there");
    assert!(heading.contains("1 folder"), "{heading}");
    assert!(heading.contains(&format_size(2 * GB)), "{heading}");
    assert_eq!(
        label_of(&mut visual, ("cleanup-fold", 0usize)),
        Some("Show Rust builds".to_string())
    );
    click(&mut visual, ("cleanup-fold", 0usize));
    assert!(has_check(&mut visual, "app\\target"), "and opens again");
}

/// The keyboard skips the rows a fold hides: Down from a folded heading goes to the line after them.
#[gpui_kit::test]
fn the_cursor_skips_the_rows_a_fold_hides(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-fold", 0usize));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("down", cx);
    });
    visual.run_until_parked();
    assert_eq!(
        view.read_with(&visual, |view, _| view.cursor()),
        1,
        "the next heading, not the row under the fold"
    );
    visual.update(|window, cx| window.press("space", cx));
    visual.run_until_parked();
    assert!(!has_check(&mut visual, "app\\target"), "the folded row stays hidden");
    assert_eq!(checked(&mut visual, "app\\node_modules"), Some(true));
}

/// Left folds the cursor heading and Right opens it; in the mirrored interface the two swap, as in any mirrored
/// tree.
#[gpui_kit::test]
fn left_and_right_fold_and_unfold_the_cursor_heading(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("left", cx);
    });
    assert!(!has_check(&mut visual, "app\\target"));
    visual.update(|window, cx| window.press("right", cx));
    assert!(has_check(&mut visual, "app\\target"));
    testing::set_rtl(true);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press("right", cx);
    });
    assert!(!has_check(&mut visual, "app\\target"), "mirrored, Right folds");
    visual.update(|window, cx| window.press("left", cx));
    testing::set_rtl(false);
    assert!(has_check(&mut visual, "app\\target"), "and Left opens");
}

/// A fold is kept by the group, not by its line: sorting and searching keep it folded, and its rows come back
/// when it is opened.
#[gpui_kit::test]
fn a_fold_survives_sorting_and_searching(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    // Node packages is line 2: the Rust builds heading, its row, then it.
    click(&mut visual, ("cleanup-fold", 2usize));
    assert!(!has_check(&mut visual, "app\\node_modules"));
    let sort = view.read_with(&visual, |view, _| view.sort_key.clone());
    confirm(&mut visual, &sort, "Path");
    assert!(has_check(&mut visual, "Node packages"), "the heading sorts to the top");
    assert!(!has_check(&mut visual, "app\\node_modules"), "and stays folded");
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "node");
    assert!(!has_check(&mut visual, "app\\node_modules"));
    click(&mut visual, "clean");
    assert!(!has_check(&mut visual, "app\\node_modules"));
    click(&mut visual, ("cleanup-fold", 0usize));
    assert!(has_check(&mut visual, "app\\node_modules"), "opened, its rows are back");
}

#[gpui_kit::test]
fn ctrl_a_chooses_only_what_the_search_lists(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "node_modules");
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("ctrl-a", cx);
    });
    visual.run_until_parked();
    // The two rows listed, not the third the search hides.
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).chosen().len()),
        2
    );
    assert!(!has_check(&mut visual, "app\\target"));
    assert_eq!(checked(&mut visual, "app\\node_modules"), Some(true));
}

/// The cursor is kept on a line that is still listed when the search leaves fewer.
#[gpui_kit::test]
fn the_cursor_stays_on_the_list_the_search_leaves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        window.press("end", cx);
    });
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 4, "the last line");
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "node");
    // Three lines are left (a heading and two rows): the cursor is on the last of them.
    assert_eq!(view.read_with(&visual, |view, _| view.cursor()), 2);
}

/// What a search hides is no longer chosen, so the big button never takes what isn't listed.
#[gpui_kit::test]
fn what_the_search_hides_is_no_longer_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    click(&mut visual, ("cleanup-line", 1usize));
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).chosen().len()),
        1
    );
    let query = view.read_with(&visual, |view, _| view.query.clone());
    testing::type_into(&mut visual, &query, "node");
    assert_eq!(
        view.read_with(&visual, |view, cx| view.model().read(cx).chosen().len()),
        0,
        "the chosen row is hidden, so it is not chosen"
    );
}

/// The menu key opens the cursor line's menu where the row is, as a right click does.
#[gpui_kit::test]
fn the_menu_key_opens_the_cursor_lines_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let focus = view.read_with(&visual, |view, _| view.focus_handle().clone());
    visual.update(|window, cx| {
        window.focus(&focus, cx);
        window.render_frame(cx);
        // Down to the first row, then the key a keyboard has for a right click.
        window.press("down", cx);
        window.press("shift-f10", cx);
    });
    visual.run_until_parked();
    let rows = view
        .read_with(&visual, CleanupDialog::menu_rows)
        .expect("the menu is open");
    assert_eq!(
        rows.first().map(|(label, _)| label.as_str()),
        Some("Show it in its folder")
    );
}

/// A right click on a row opens its menu: show it, copy its path, ignore it, select it.
#[gpui_kit::test]
fn a_rows_menu_shows_copies_selects_and_ignores(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let disk = FakeDisk::new();
    disk.folder("C:\\Repos\\app", vec![folder("C:\\Repos\\app", "target")]);
    disk.folder("C:\\Repos", vec![folder("C:\\Repos", "app")]);
    with_explorer(&mut visual, &disk);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let right_click = |visual: &mut VisualTestContext, ix: usize| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.right_click(("cleanup-line", ix), cx);
        });
        visual.run_until_parked();
    };
    let menu = |visual: &mut VisualTestContext| -> Vec<String> {
        view.read_with(visual, CleanupDialog::menu_rows)
            .expect("the menu is open")
            .into_iter()
            .map(|(label, _)| label)
            .collect()
    };
    right_click(&mut visual, 1);
    assert_eq!(
        menu(&mut visual),
        ["Show it in its folder", "Copy path", "Ignore this folder", "Select"]
    );
    click(&mut visual, ("menu-row", 0usize));
    settle(&mut visual, |cx| {
        cx.update(|_, cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .is_some_and(|tab| tab.location == Location::parse("C:\\Repos\\app"))
        })
    });
    right_click(&mut visual, 1);
    click(&mut visual, ("menu-row", 1usize));
    assert_eq!(
        testing::clipboard_text(&mut visual).as_deref(),
        Some("C:\\Repos\\app\\target")
    );
    right_click(&mut visual, 1);
    click(&mut visual, ("menu-row", 3usize));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    right_click(&mut visual, 1);
    assert_eq!(
        menu(&mut visual).last().map(String::as_str),
        Some("Deselect"),
        "a chosen row offers to unchoose it"
    );
    click(&mut visual, ("menu-row", 3usize));
    assert_eq!(checked(&mut visual, "app\\target"), Some(false));
    right_click(&mut visual, 1);
    click(&mut visual, ("menu-row", 2usize));
    settle(&mut visual, |cx| !has_check(cx, "app\\target"));
    assert_eq!(
        visual.update(|_, cx| state::settings(cx).cleanup.keep.clone()),
        ["C:\\Repos\\app\\target"]
    );
}

/// A right click on a heading selects its whole group, and again unchooses it.
#[gpui_kit::test]
fn a_headings_menu_selects_its_group_and_then_deselects_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let fake = Fake::new();
    fake.answer(Kind::Junk, Answer::Found(junk_scan()));
    let view = open_dialog(&mut visual, "C:\\Repos", Kind::Junk, &fake);
    settle(&mut visual, |cx| has_check(cx, "app\\target"));
    let right_click = |visual: &mut VisualTestContext, ix: usize| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.right_click(("cleanup-line", ix), cx);
        });
        visual.run_until_parked();
    };
    right_click(&mut visual, 0);
    assert_eq!(
        view.read_with(&visual, CleanupDialog::menu_rows)
            .expect("the menu is open"),
        [("Select".to_string(), None)]
    );
    click(&mut visual, ("menu-row", 0usize));
    assert_eq!(checked(&mut visual, "Rust builds"), Some(true));
    assert_eq!(checked(&mut visual, "app\\target"), Some(true));
    right_click(&mut visual, 0);
    assert_eq!(
        view.read_with(&visual, CleanupDialog::menu_rows)
            .expect("the menu is open"),
        [("Deselect".to_string(), None)]
    );
    click(&mut visual, ("menu-row", 0usize));
    assert_eq!(checked(&mut visual, "app\\target"), Some(false));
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
        IconName::ArrowDown,
        IconName::ArrowUp,
        IconName::SearchX,
        IconName::X,
        IconName::Copy,
        IconName::EyeOff,
        IconName::FolderOpen,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::List,
    ]);
    for name in icons {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}
