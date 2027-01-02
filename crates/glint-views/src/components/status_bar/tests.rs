//! Headless tests of the status bar: what it draws, and that clicks and keys change the explorer. A fake disk stands
//! behind the explorer, and a fake index behind the bar.

use super::index::{Index, IndexError, IndexModel, IndexState, Source, Volume, VolumeState};
use super::summary::Thumbs;
use super::{StatusBar, summary};
use crate::components::file_grid::thumbnail::{self, Ask, Fut, ThumbSource, Want};
use crate::explorer::fake::{FakeDisk, file, folder, hidden};
use crate::explorer::{self, Drive, DriveKind, Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::state;
use crate::testing::{self, has, index, role_of};
use glint_kit::testing::passes_on;
use glint_model::format::format_duration;
use glint_model::location::Location;
use glint_model::store::{StatusCounts, ViewMode};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{ElementId, Entity, TestAppContext, VisualTestContext};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// What the fake service answers now: shared, so a test can change it.
type Answer = Arc<Mutex<Index>>;

/// How often a fake service was asked how it does, and was turned on.
#[derive(Clone, Default)]
struct Counts {
    asked: Arc<AtomicUsize>,
    enabled: Arc<AtomicUsize>,
}

/// An index source answering with what `answer` holds, and turning on as `enable` says. As with a real service, a
/// turn-on that works is what it answers from then on. Counts the questions and the turn-ons.
fn fake_index(answer: Index, enable: Result<Index, IndexError>) -> (Source, Answer, Counts) {
    let shared: Answer = Arc::new(Mutex::new(answer));
    let counts = Counts::default();
    let (status_answer, turned) = (shared.clone(), shared.clone());
    let Counts {
        asked,
        enabled: enable_count,
    } = counts.clone();
    let source = Source {
        status: Arc::new(move || {
            asked.fetch_add(1, Ordering::SeqCst);
            let now = status_answer
                .lock()
                .map_or_else(|poisoned| poisoned.into_inner().clone(), |guard| guard.clone());
            Box::pin(async move { Ok(now) })
        }),
        enable: Arc::new(move || {
            enable_count.fetch_add(1, Ordering::SeqCst);
            if let Ok(on) = &enable {
                *turned.lock().unwrap_or_else(PoisonError::into_inner) = on.clone();
            }
            let answer = enable.clone();
            Box::pin(async move { answer })
        }),
    };
    (source, shared, counts)
}

/// A drive that has been read.
fn done(drive: &str) -> Volume {
    Volume {
        drive: drive.into(),
        state: VolumeState::Ready,
        progress: 0,
        progress_total: 0,
    }
}

fn scanning(progress: u64, total: u64) -> Volume {
    Volume {
        drive: "C:".into(),
        state: VolumeState::Scanning,
        progress,
        progress_total: total,
    }
}

/// `C:\` with folders `a`, `b` and `ar`; `C:\a` with a subfolder, three files and a hidden one; `C:\ar` with an
/// Arabic file name.
fn standard_disk(disk: &FakeDisk) {
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "ar")],
    );
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "file10.txt", 100, 10),
            file("C:\\a", "file2.txt", 300, 30),
            file("C:\\a", "notes.md", 200, 20),
            hidden("C:\\a", ".secret"),
        ],
    );
    disk.folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)]);
    disk.folder("C:\\b", vec![]);
    disk.folder("C:\\ar", vec![file("C:\\ar", "تقرير الربع.pdf", 2048, 5)]);
}

fn drive(path: &str, label: &str) -> Drive {
    Drive {
        path: path.into(),
        label: label.into(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 500,
        free: 200,
    }
}

/// The window's content: the bar at the bottom edge, where the workspace puts it, so its details open above it.
struct Frame {
    bar: Entity<StatusBar>,
}

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col().size_full().justify_end().child(self.bar.clone())
    }
}

struct Setup {
    visual: VisualTestContext,
    bar: Entity<StatusBar>,
    explorer: Entity<Explorer>,
    answer: Answer,
    counts: Counts,
    disk: FakeDisk,
}

/// The skeleton's globals, a fake disk, a fake index answering `answer`, and a window holding the status bar.
fn setup(cx: &mut TestAppContext, answer: Index, enable: Result<Index, IndexError>) -> Setup {
    setup_with(cx, answer, enable, None)
}

/// [`setup`], with the thumbnail service answering from `thumbs` (the file grid's source, in tests).
fn setup_with(
    cx: &mut TestAppContext,
    answer: Index,
    enable: Result<Index, IndexError>,
    thumbs: Option<Rc<dyn ThumbSource>>,
) -> Setup {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    standard_disk(&disk);
    disk.set_drives(vec![drive("C:\\", "Windows"), drive("D:\\", "Data")]);
    let (source, answer, counts) = fake_index(answer, enable);
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        super::init_with(cx, source);
        if let Some(thumbs) = thumbs {
            thumbnail::init_with(cx, thumbs);
        }
    });
    let (mut visual, frame) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| StatusBar::new(window, cx));
        cx.new(|_| Frame { bar })
    });
    let bar = visual.update(|_, cx| frame.read(cx).bar.clone());
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let mut setup = Setup {
        visual,
        bar,
        explorer,
        answer,
        counts,
        disk,
    };
    // This PC's drives come from the explorer's own refresh, as start-up does it.
    let explorer = setup.explorer.clone();
    setup
        .visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.refresh_drives(cx).detach()));
    setup.visual.run_until_parked();
    setup
}

/// Opens `path` in the active tab, as the person would.
fn go(setup: &mut Setup, path: &str) {
    let explorer = setup.explorer.clone();
    let location = Location::parse(path);
    setup.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| e.navigate(location.clone(), NavOptions::default(), cx));
    });
    setup.visual.run_until_parked();
}

/// Changes the explorer, and lets what it starts run.
fn with_explorer<R>(setup: &mut Setup, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>) -> R) -> R {
    let explorer = setup.explorer.clone();
    let result = setup.visual.update(|_, cx| explorer.update(cx, f));
    setup.visual.run_until_parked();
    result
}

/// Clicks the element `id` in the last frame (a frame is rendered first, so a change just made is there).
fn click(setup: &mut Setup, id: impl Into<ElementId>) {
    testing::click(&mut setup.visual, id);
}

/// Presses a key where the focus is.
fn press(setup: &mut Setup, key: &str) {
    testing::press(&mut setup.visual, key);
}

/// Lets the index's answer (on core's runtime, another thread) come back to the foreground until `done`.
fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the status bar's state", done);
}

fn bar_summary(setup: &Setup) -> summary::Summary {
    setup.bar.read_with(&setup.visual, |bar, _| bar.summary.clone())
}

fn filter_of(setup: &Setup) -> Option<String> {
    setup
        .explorer
        .read_with(&setup.visual, |e, _| e.active_tab().map(|t| t.filter.clone()))
}

fn names_shown(setup: &Setup) -> Vec<String> {
    setup.explorer.read_with(&setup.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
            .unwrap_or_default()
    })
}

#[gpui_kit::test]
fn the_bar_is_a_status_region_and_counts_the_folder_and_hidden_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    assert_eq!(role_of(&mut setup.visual, "Status bar"), Some(Role::Status));
    // Hidden items are left out of the count and named apart.
    assert_eq!(
        role_of(&mut setup.visual, "4 items · 1 hidden item"),
        Some(Role::Status)
    );
    let s = bar_summary(&setup);
    assert_eq!((s.shown, s.hidden), (4, 1));
}

/// Somebody wants the numbers alone. A screen reader still says what they count
/// ([#229](https://github.com/shadijhade/glint/issues/229)).
#[gpui_kit::test]
fn the_items_are_counted_in_numbers_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    setup.visual.update(|_, cx| {
        state::update(cx, |settings| settings.status.counts = StatusCounts::Numbers);
    });
    assert!(has(&mut setup.visual, "4 items · 1 hidden item"));
    assert_eq!(summary::counts(&bar_summary(&setup)), "0 / 4 / 1");
    with_explorer(&mut setup, |e, cx| {
        e.select_only(Some(Path::new("C:\\a\\notes.md")), cx);
    });
    assert!(has(
        &mut setup.visual,
        "4 items · 1 hidden item · 1 selected item · 200 B"
    ));
    assert_eq!(summary::counts(&bar_summary(&setup)), "1 / 4 / 1 · 200 B");
}

/// The corner where File Explorer has them, whatever becomes of the toolbar
/// ([#232](https://github.com/shadijhade/glint/issues/232)).
#[gpui_kit::test]
fn the_list_and_the_grid_have_a_button_each_at_the_bars_end_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    assert!(!testing::has_id(&mut setup.visual, "status-bar-grid"));
    setup.visual.update(|_, cx| {
        state::update(cx, |settings| settings.status.view_buttons = true);
    });
    let view = |setup: &Setup| {
        let tab = |e: &Explorer| e.active_tab().map(|tab| tab.view);
        setup.explorer.read_with(&setup.visual, |e, _| tab(e))
    };
    for (button, shown) in [("status-bar-grid", ViewMode::Grid), ("status-bar-list", ViewMode::List)] {
        click(&mut setup, button);
        assert_eq!(view(&setup), Some(shown));
    }
    // They are the last thing on the bar.
    let end = testing::by_id(&mut setup.visual, "status-bar-grid").bounds().right();
    let bar = testing::by_id(&mut setup.visual, "status-bar").bounds().right();
    assert!(bar - end <= px(17.), "{end:?} of {bar:?}");
    // This PC has no views.
    with_explorer(&mut setup, |e, cx| {
        e.navigate(Location::default(), NavOptions::default(), cx);
    });
    assert!(!testing::has_id(&mut setup.visual, "status-bar-grid"));
}

/// The bar counts what there is. Of a folder whose first listing is on its way it says nothing: "0 items" would be said
/// of a folder that has some.
#[gpui_kit::test]
fn the_bar_counts_no_items_before_the_folder_is_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    let held = setup.disk.hold("C:\\a\\sub");
    with_explorer(&mut setup, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\a\\sub")), cx);
    });
    assert_eq!(summary::counts(&bar_summary(&setup)), "");
    assert!(!has(&mut setup.visual, "0 items"), "nothing is counted yet");
    drop(held);
    settle(&mut setup.visual, |visual| has(visual, "1 item · 1 B in all"));
}

/// Nor does it count what a search has found while it has found nothing and is still looking: the bar's other end says
/// that it searches.
#[gpui_kit::test]
fn the_bar_counts_no_items_while_a_search_has_found_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    let live = setup.disk.live_find("rep");
    with_explorer(&mut setup, |e, cx| {
        e.run_find("rep", &explorer::Wider::default(), cx).detach();
    });
    let s = bar_summary(&setup);
    assert!(s.find.as_ref().is_some_and(|find| find.running && find.found == 0));
    assert_eq!(summary::counts(&s), "");
    assert!(!has(&mut setup.visual, "0 items"), "nothing is counted while it looks");
    // One that ends without a find has counted them.
    let ended = explorer::Found::Finished {
        count: 0,
        elapsed: 1.,
        limited: false,
        fuzzy: false,
    };
    live.try_send(ended).expect("the search listens");
    settle(&mut setup.visual, |visual| has(visual, "0 items"));
}

#[gpui_kit::test]
fn selecting_a_file_adds_its_count_and_size(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    with_explorer(&mut setup, |e, cx| {
        e.select_only(Some(Path::new("C:\\a\\notes.md")), cx);
    });
    assert!(has(
        &mut setup.visual,
        "4 items · 1 hidden item · 1 selected item · 200 B"
    ));
    // A folder selected alone adds no size.
    with_explorer(&mut setup, |e, cx| e.select_only(Some(Path::new("C:\\a\\sub")), cx));
    assert!(has(&mut setup.visual, "4 items · 1 hidden item · 1 selected item"));
}

#[gpui_kit::test]
fn several_selected_items_are_counted_and_copy_paths_copies_them_one_to_a_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    let rows = setup
        .explorer
        .read_with(&setup.visual, |e, _| e.active_tab().map(|t| t.rows.clone()))
        .unwrap_or_default();
    let paths: Vec<&str> = rows.iter().map(|r| r.path.to_str().unwrap()).collect();
    with_explorer(&mut setup, |e, cx| e.select_all(&rows, cx));
    assert!(has(
        &mut setup.visual,
        "4 items · 1 hidden item · 4 selected items · 600 B"
    ));
    click(&mut setup, "status-bar-copy-paths");
    let copied = setup.visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some(paths.join("\r\n").as_str()));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut setup.visual, "before");
    click(&mut setup, "status-bar-copy-paths");
    assert_eq!(testing::clipboard_text(&mut setup.visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut setup.visual));
}

/// Copy paths says one path as one, and any other count in its language's form.
#[test]
fn copy_paths_says_one_path_as_one_and_counts_the_rest() {
    use glint_model::i18n::{Language, speaking};
    assert_eq!(speaking(Language::En, || super::copied_paths(1)), "Copied the path");
    assert_eq!(speaking(Language::En, || super::copied_paths(4)), "Copied 4 paths");
    let pseudo = speaking(Language::Pseudo, || super::copied_paths(4));
    assert_eq!(pseudo.matches('[').count(), 2, "the sentence and its count: {pseudo}");
}

#[gpui_kit::test]
fn the_details_name_how_the_folder_was_read_and_its_kinds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    assert!(!has(&mut setup.visual, "What's in this folder"), "closed until asked");
    click(&mut setup, "status-bar-details");
    assert_eq!(role_of(&mut setup.visual, "What's in this folder"), Some(Role::Group));
    // The fake disk reads a folder in 1.5 ms, from the drive.
    assert_eq!(
        role_of(&mut setup.visual, "Folder read · from the drive, 1.5 ms"),
        Some(Role::Group)
    );
    // The folder's kinds: a segment per kind, named with its count.
    assert!(has(&mut setup.visual, "Folders: 1 (click to filter)"));
}

/// Nothing a screen reader hears as a name in the bar and its details holds a direction control, though the sizes and
/// times drawn in an Arabic line keep their reading order with them. Descriptions are left out, since the kit's
/// button describes itself with its tooltip, which is drawn text and keeps its controls.
#[gpui_kit::test]
fn the_bar_and_its_details_name_things_without_direction_controls(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    with_explorer(&mut setup, Explorer::calc_sizes);
    click(&mut setup, "status-bar-details");
    let (named, size) = speaking(Language::Ar, || {
        let named: Vec<String> = setup.visual.update(|window, cx| {
            window.refresh();
            window.render_frame(cx);
            window
                .elements()
                .iter()
                .flat_map(|e| [e.label(), e.value()])
                .flatten()
                .map(str::to_string)
                .collect()
        });
        (named, crate::kit::spoken(glint_model::format::format_size(601)))
    });
    assert!(
        named.iter().any(|name| name.contains(size.as_str())),
        "the measured size is said: {named:?}"
    );
    let controlled: Vec<&String> = named
        .iter()
        .filter(|name| name.contains(['\u{202A}', '\u{202C}']))
        .collect();
    assert!(controlled.is_empty(), "{controlled:?}");
}

#[gpui_kit::test]
fn a_stage_of_the_details_is_said_with_the_languages_separators(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    click(&mut setup, "status-bar-details");
    let (label, role) = speaking(Language::Pseudo, || {
        let stages = summary::stages(&bar_summary(&setup));
        let read = stages.first().expect("the folder was read");
        // The pseudo-language words the catalog's "{line} · {part}" as "[{line} · {part} ·]", and its
        // "{line}, {part}" as "[{line}, {part} ·]".
        let label = format!("[[{} · {} ·], {} ·]", read.label, read.detail, format_duration(read.ms));
        let role = role_of(&mut setup.visual, &label);
        (label, role)
    });
    assert_eq!(role, Some(Role::Group), "{label}");
}

#[gpui_kit::test]
fn a_kind_chip_filters_the_folder_and_choosing_it_again_shows_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    click(&mut setup, "status-bar-details");
    let folders = setup
        .bar
        .read_with(&setup.visual, |bar, _| {
            bar.summary.spectrum.iter().position(|c| c.query == "folder:")
        })
        .expect("folders are a kind here");
    click(&mut setup, ("status-chip", folders));
    assert_eq!(filter_of(&setup).as_deref(), Some("folder:"));
    assert_eq!(names_shown(&setup), ["sub"], "only the folder is shown");
    // The filter has closed the details; opening them again offers to show everything, and choosing the chip clears it.
    click(&mut setup, "status-bar-details");
    assert!(has(&mut setup.visual, "Show everything again"));
    click(&mut setup, ("status-chip", folders));
    assert_eq!(filter_of(&setup).as_deref(), Some(""));
    assert_eq!(names_shown(&setup).len(), 4);
}

#[gpui_kit::test]
fn escape_closes_the_details_and_one_press_on_the_button_closes_them_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    click(&mut setup, "status-bar-details");
    assert!(has(&mut setup.visual, "What's in this folder"));
    assert!(!passes_on(&mut setup.visual, "escape"), "Escape closes it, and no more");
    assert!(!has(&mut setup.visual, "What's in this folder"));

    // Open again, then press the button that opened it: the press closes it, and its click doesn't reopen it.
    click(&mut setup, "status-bar-details");
    assert!(has(&mut setup.visual, "What's in this folder"));
    click(&mut setup, "status-bar-details");
    assert!(!has(&mut setup.visual, "What's in this folder"), "one press, one close");

    // A click on the counts, outside the details, closes them too.
    click(&mut setup, "status-bar-details");
    click(&mut setup, "status-counts");
    assert!(!has(&mut setup.visual, "What's in this folder"));
}

#[gpui_kit::test]
fn this_pc_counts_drives_and_offers_instant_search_when_it_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    assert!(has(&mut setup.visual, "2 drives"));
    assert_eq!(role_of(&mut setup.visual, "Turn on instant search"), Some(Role::Button));
    // Turning it on goes through the source, and its answer replaces the offer.
    click(&mut setup, "status-bar-turn-on");
    assert_eq!(setup.counts.enabled.load(Ordering::SeqCst), 1);
    settle(&mut setup.visual, |cx| {
        !has(cx, "Turn on instant search") && !has(cx, "Turning on instant search…")
    });
}

#[gpui_kit::test]
fn a_declined_turn_on_says_nothing_and_keeps_the_offer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Err(IndexError::Cancelled));
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    click(&mut setup, "status-bar-turn-on");
    assert_eq!(setup.counts.enabled.load(Ordering::SeqCst), 1);
    // The button says it's working until the answer comes back, then offers again: nothing was turned on.
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    assert!(!has(&mut setup.visual, "Instant search is on"));
}

/// Instant search turned on from another view (the offer, the disk usage map, History) is seen by the bar.
#[gpui_kit::test]
fn instant_search_turned_on_elsewhere_is_seen_by_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    setup
        .visual
        .update(|window, cx| super::index::turn_on(window, cx).detach());
    let enabled = setup.counts.enabled.clone();
    settle(&mut setup.visual, |_| enabled.load(Ordering::SeqCst) == 1);
    settle(&mut setup.visual, |cx| !has(cx, "Turn on instant search"));
}

/// A bar made once the index has answered (another window's) starts from that answer, which isn't said again.
#[gpui_kit::test]
fn a_bar_made_once_the_index_has_answered_starts_from_that_answer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    let (mut second, _frame) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| StatusBar::new(window, cx));
        cx.new(|_| Frame { bar })
    });
    second.run_until_parked();
    assert!(has(&mut second, "Turn on instant search"));
}

/// A question asked while one is under way is asked once that one is answered, so a change in between (instant
/// search turned on meanwhile) isn't missed.
#[gpui_kit::test]
fn a_question_asked_while_one_is_under_way_is_asked_once_it_is_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    let answer: Answer = Arc::new(Mutex::new(index(IndexState::Off, vec![])));
    let asked = Arc::new(AtomicUsize::new(0));
    let (release, held) = async_channel::unbounded::<()>();
    let (now, count) = (answer.clone(), asked.clone());
    let source = Source {
        status: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            // The service answers as it was when asked.
            let then = now.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let held = held.clone();
            Box::pin(async move {
                held.recv().await.ok();
                Ok(then)
            })
        }),
        enable: Arc::new(|| Box::pin(async { Err(IndexError::Cancelled) })),
    };
    let model = setup.visual.update(|_, cx| {
        let model = cx.new(|_| IndexModel::new(source));
        model.update(cx, IndexModel::refresh);
        model
    });
    *answer.lock().unwrap_or_else(PoisonError::into_inner) = index(IndexState::On, vec![done("C:")]);
    setup.visual.update(|_, cx| model.update(cx, IndexModel::refresh));
    release.try_send(()).unwrap();
    release.try_send(()).unwrap();
    settle(&mut setup.visual, |cx| {
        cx.update(|_, cx| model.read(cx).info().map(|info| info.state)) == Some(IndexState::On)
    });
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

/// From now on the fake service answers with `index`.
fn answer_with(setup: &Setup, index: Index) {
    *setup.answer.lock().unwrap_or_else(PoisonError::into_inner) = index;
}

/// The time goes on by `by`.
fn wait(setup: &mut Setup, by: Duration) {
    setup.visual.executor().advance_clock(by);
    setup.visual.run_until_parked();
}

/// Whether the sizes in `folder` are there, from the index.
fn is_sized(setup: &mut Setup, folder: &str) -> bool {
    let folder = Location::parse(folder);
    let explorer = setup.explorer.clone();
    let run = setup
        .visual
        .update(|_, cx| explorer.read(cx).size_run(&folder).cloned());
    run.is_some_and(|run| run.engine == "index")
}

/// Waits until the sizes in `folder` are there, though nobody asked to have them measured.
fn sized_by_itself(setup: &mut Setup, folder: &str) {
    let started = std::time::Instant::now();
    while !is_sized(setup, folder) {
        assert!(started.elapsed() < Duration::from_secs(60), "no sizes in {folder}");
        // The service answers on another thread.
        std::thread::sleep(Duration::from_millis(5));
        setup.visual.run_until_parked();
    }
    assert!(setup.disk.size_calls().iter().all(|call| call.index_only));
}

/// Issue #192: folders had no sizes until somebody searched, as only a search told the explorer about the index.
#[gpui_kit::test]
fn folders_show_their_sizes_from_the_index_and_nobody_has_to_search_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let reading = index(IndexState::On, vec![scanning(50, 100)]);
    let mut setup = setup(cx, reading.clone(), Err(IndexError::Cancelled));
    setup.disk.set_indexed("C:\\a");
    setup.disk.set_indexed("C:\\b");
    settle(&mut setup.visual, |cx| has(cx, "Indexing C: 50%…"));
    go(&mut setup, "C:\\a");
    assert!(!is_sized(&mut setup, "C:\\a"));
    // The folder on screen gets them once its drive has been read, and the next one as it opens.
    answer_with(&setup, index(IndexState::On, vec![done("C:")]));
    wait(&mut setup, reading.next_poll().expect("it is asked again"));
    sized_by_itself(&mut setup, "C:\\a");
    go(&mut setup, "C:\\b");
    assert!(is_sized(&mut setup, "C:\\b"));
}

/// Windows starts the service minutes after a Glint that starts with it.
#[gpui_kit::test]
fn a_service_that_starts_after_glint_is_noticed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let stopped = index(IndexState::Stopped, vec![]);
    let mut setup = setup(cx, stopped.clone(), Err(IndexError::Cancelled));
    setup.disk.set_indexed("C:\\a");
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    go(&mut setup, "C:\\a");
    answer_with(&setup, index(IndexState::On, vec![done("C:")]));
    wait(&mut setup, stopped.next_poll().expect("it is asked again"));
    sized_by_itself(&mut setup, "C:\\a");
}

/// After an update of Glint the service is replaced a few seconds after the start. A folder opened meanwhile, of which it
/// had nothing to say, isn't left without its sizes.
#[gpui_kit::test]
fn a_folder_opened_while_the_service_is_replaced_gets_its_sizes_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let old = Index {
        version: Some("0.9.5".into()),
        ..index(IndexState::On, vec![done("C:")])
    };
    let mut setup = setup(cx, old.clone(), Err(IndexError::Cancelled));
    let explorer = setup.explorer.clone();
    settle(&mut setup.visual, |cx| {
        cx.update(|_, cx| explorer.read(cx).search_index().is_some())
    });
    go(&mut setup, "C:\\a");
    assert_eq!(setup.disk.size_calls().len(), 1);
    assert!(!is_sized(&mut setup, "C:\\a"));
    setup.disk.set_indexed("C:\\a");
    answer_with(&setup, index(IndexState::On, vec![done("C:")]));
    wait(&mut setup, old.next_poll().expect("it is asked again"));
    sized_by_itself(&mut setup, "C:\\a");
}

/// Nothing tells of a drive that was plugged in or of a service that another Glint turned on, so an old answer is asked
/// for again as someone goes on to another folder.
#[gpui_kit::test]
fn an_old_answer_is_asked_for_again_when_another_folder_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Err(IndexError::Cancelled));
    settle(&mut setup.visual, |cx| has(cx, "Turn on instant search"));
    let asked = setup.counts.asked.clone();
    setup.disk.set_indexed("C:\\b");
    answer_with(&setup, index(IndexState::NoAccess, vec![]));
    setup
        .bar
        .update(&mut setup.visual, |bar, cx| bar.index.update(cx, IndexModel::refresh));
    go(&mut setup, "C:\\a");
    assert_eq!(asked.load(Ordering::SeqCst), 2, "it was asked a moment ago");
    settle(&mut setup.visual, |cx| !has(cx, "Turn on instant search"));
    answer_with(&setup, index(IndexState::On, vec![done("C:")]));
    wait(&mut setup, Duration::from_secs(30));
    assert_eq!(asked.load(Ordering::SeqCst), 2, "nobody looks");
    go(&mut setup, "C:\\b");
    assert_eq!(asked.load(Ordering::SeqCst), 3);
    sized_by_itself(&mut setup, "C:\\b");
}

#[gpui_kit::test]
fn a_drive_being_read_shows_its_progress(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(
        cx,
        index(IndexState::On, vec![scanning(50, 100)]),
        Ok(index(IndexState::On, vec![])),
    );
    settle(&mut setup.visual, |cx| has(cx, "Indexing C: 50%…"));
    assert_eq!(role_of(&mut setup.visual, "Indexing C: 50%…"), Some(Role::Status));
    // Once the drive is done, the next answer no longer says so and the line goes.
    *setup.answer.lock().unwrap_or_else(PoisonError::into_inner) = index(IndexState::On, vec![]);
    setup
        .bar
        .update(&mut setup.visual, |bar, cx| bar.index.update(cx, IndexModel::refresh));
    settle(&mut setup.visual, |cx| !has(cx, "Indexing C: 50%…"));
}

#[gpui_kit::test]
fn a_breakdown_segment_takes_the_keyboard_and_enter_filters_to_its_kind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    click(&mut setup, "status-bar-details");
    let folders = setup
        .bar
        .read_with(&setup.visual, |bar, _| {
            bar.summary.spectrum.iter().position(|c| c.query == "folder:")
        })
        .expect("folders are a kind here");
    // The segment is a button a person can reach with Tab: it has a focus of its own.
    let focus = setup
        .bar
        .read_with(&setup.visual, |bar, _| bar.segment_focus.get(folders).cloned())
        .expect("the segment has a focus handle");
    setup.visual.update(|window, cx| {
        window.render_frame(cx);
        focus.focus(window, cx);
    });
    press(&mut setup, "enter");
    assert_eq!(
        filter_of(&setup).as_deref(),
        Some("folder:"),
        "Enter filters as the click does"
    );
    assert_eq!(names_shown(&setup), ["sub"]);
}

/// Answers every thumbnail with a picture from core's memory, as core does for a file it has just made.
struct Pictures;

impl ThumbSource for Pictures {
    fn thumbnail(&self, _ask: Ask) -> Fut<Result<glint_core::thumbs::Thumbnail, crate::core_bridge::CallError>> {
        // Found, from memory, not lasting, and no time spent by the shell.
        let answer = glint_core::thumbs::Thumbnail {
            pixels: Some(Arc::new(glint_core::thumbs::Pixels {
                width: 1,
                height: 1,
                bgra: vec![0, 0, 255, 255],
            })),
            lasting: false,
            from: glint_core::thumbs::ThumbFrom::Memory,
            ms: 0.0,
            shows: glint_core::thumbs::Shows::Contents,
        };
        Box::pin(async move { Ok(answer) })
    }

    fn cancel(&self, _lane: &str, _paths: Option<Vec<String>>, _up_to: u32) {}
}

/// The tab's thumbnail lane and grid scope, as the file grid names them.
fn grid_keys(setup: &Setup) -> (String, String) {
    setup.explorer.read_with(&setup.visual, |e, _| {
        let tab = e.active_tab().expect("a tab is open");
        (tab.id.to_string(), format!("{}:grid", tab.view_key()))
    })
}

/// The thumbnail run of `lane`, if the service has one.
fn run_of(cx: &mut VisualTestContext, lane: &str) -> Option<thumbnail::ThumbRun> {
    cx.update(|_, app| {
        let service = thumbnail::thumbnails(app);
        service.read(app).run(lane).cloned()
    })
}

#[gpui_kit::test]
fn the_thumbnails_of_the_grid_show_in_the_bar_once_they_come(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup_with(
        cx,
        index(IndexState::Off, vec![]),
        Ok(index(IndexState::On, vec![])),
        Some(Rc::new(Pictures)),
    );
    go(&mut setup, "C:\\a");
    with_explorer(&mut setup, |e, cx| e.set_view(ViewMode::Grid, None, cx));
    let (lane, scope) = grid_keys(&setup);
    // The grid asks for its items' thumbnails and times the burst, as FileGrid does on first showing.
    let wants: Vec<Want> = setup.explorer.read_with(&setup.visual, |e, _| {
        e.active_tab()
            .map(|t| {
                t.entries()
                    .iter()
                    .filter_map(|entry| Want::for_entry(entry, 100., 1.))
                    .collect()
            })
            .unwrap_or_default()
    });
    assert!(!wants.is_empty(), "the folder has files a thumbnail can be made of");
    let viewer = setup.bar.entity_id();
    setup.visual.update(|_, cx| {
        let service = thumbnail::thumbnails(cx);
        service.update(cx, |t, cx| {
            t.time(&lane, &scope, cx);
            t.show(viewer, &lane, wants, cx);
        });
    });
    settle(&mut setup.visual, |cx| {
        run_of(cx, &lane).is_some_and(|run| run.found > 0 && run.pending == 0)
    });
    // The line says how many came and how long they took, and the stage in the details says the same.
    let run = run_of(&mut setup.visual, &lane).expect("the burst is timed");
    let burst = Thumbs::of(&run);
    let counted = summary::thumbs_line(&burst);
    assert_eq!(role_of(&mut setup.visual, &counted), Some(Role::Status));
    click(&mut setup, "status-bar-details");
    let stage = summary::thumbs_stage(&burst).expect("done thumbnails have a stage");
    let row = format!("{} · {}, {}", stage.label, stage.detail, format_duration(stage.ms));
    assert_eq!(role_of(&mut setup.visual, &row), Some(Role::Group));

    // In the list there is no grid, so the bar says nothing about thumbnails.
    click(&mut setup, "status-bar-details");
    with_explorer(&mut setup, |e, cx| e.set_view(ViewMode::List, None, cx));
    assert!(!has(&mut setup.visual, &counted), "the list shows no thumbnails line");
}

#[gpui_kit::test]
fn an_arabic_name_and_the_mirrored_bar_render_without_trouble(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    testing::set_rtl(true);
    go(&mut setup, "C:\\ar");
    with_explorer(&mut setup, |e, cx| {
        e.select_only(Some(Path::new("C:\\ar\\تقرير الربع.pdf")), cx);
    });
    let expected = summary::counts(&bar_summary(&setup));
    assert!(has(&mut setup.visual, &expected), "{expected} is drawn");
    click(&mut setup, "status-bar-details");
    assert_eq!(role_of(&mut setup.visual, "What's in this folder"), Some(Role::Group));
    testing::set_rtl(false);
}

/// A label (a status piece, a stage) that starts with `start`, drawn now.
fn label_starting(setup: &mut Setup, start: &str) -> Option<String> {
    setup.visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .iter()
            .filter_map(|element| element.label())
            .find(|label| label.starts_with(start))
            .map(str::to_string)
    })
}

#[gpui_kit::test]
fn the_details_time_the_folder_sizes_after_reading_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    with_explorer(&mut setup, Explorer::calc_sizes);
    click(&mut setup, "status-bar-details");
    let stages: Vec<String> = setup.visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .elements()
            .iter()
            .filter_map(|element| element.label())
            .filter(|label| label.contains(" · ") && label.contains(", "))
            .map(str::to_string)
            .collect()
    });
    let at = |what: &str| stages.iter().position(|label| label.starts_with(what));
    let (read, sizes) = (at("Folder read"), at("Folder sizes (pdu)"));
    assert!(
        read.is_some() && read < sizes,
        "folder read, then folder sizes: {stages:?}"
    );
}

#[gpui_kit::test]
fn the_work_line_says_what_the_folder_sizes_took_once_they_are_measured(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    assert!(
        label_starting(&mut setup, "pdu sized").is_none(),
        "nothing measured yet"
    );
    let gate = setup.disk.hold_sizes();
    with_explorer(&mut setup, Explorer::calc_sizes);
    assert!(
        label_starting(&mut setup, "pdu sized").is_none(),
        "not while it is being measured"
    );
    drop(gate);
    settle(&mut setup.visual, |cx| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .elements()
                .iter()
                .any(|e| e.label().is_some_and(|l| l.starts_with("pdu sized")))
        })
    });
    let said = label_starting(&mut setup, "pdu sized").unwrap_or_default();
    // The files in the folder, and the one inside `sub`; the fake disk measures in 1.5 ms.
    assert_eq!(said, "pdu sized 601 B in 1.5 ms");
    assert_eq!(bar_summary(&setup).sized.map(|s| s.total), Some(601));
    // The breakdown counts the folder's bytes now: `sub` holds one byte.
    let folders = bar_summary(&setup)
        .spectrum
        .into_iter()
        .find(|category| category.group == summary::FOLDERS);
    assert_eq!(folders.map(|category| category.bytes), Some(1));
}

/// Issue #144: no part of the bar says how long anything took, nor its button's hover; what a click opens still does.
#[gpui_kit::test]
fn the_times_are_left_out_of_the_bar_where_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    with_explorer(&mut setup, Explorer::calc_sizes);
    let sized = |setup: &mut Setup| label_starting(setup, "pdu sized").is_some();
    settle(&mut setup.visual, |visual| has(visual, "pdu sized 601 B in 1.5 ms"));
    assert!(sized(&mut setup));
    let button = |setup: &mut Setup| testing::by_id(&mut setup.visual, "status-bar-details").bounds();
    let wide = button(&mut setup).size.width;
    setup
        .visual
        .update(|_, cx| state::update(cx, |s| s.status.hide_times = true));
    setup.visual.run_until_parked();
    assert!(!sized(&mut setup));
    assert!(button(&mut setup).size.width < wide / 2., "its picture alone is left");
    // The counts stay, and the details say the times to whoever opens them.
    assert!(has(&mut setup.visual, "4 items · 1 hidden item · 601 B in all"));
    click(&mut setup, "status-bar-details");
    assert!(has(&mut setup.visual, "Folder read · from the drive, 1.5 ms"));
}

/// Selects the listed items of the open folder with these names, the first alone and the rest added to it.
fn select_names(setup: &mut Setup, names: &[&str]) {
    let paths: Vec<PathBuf> = setup.explorer.read_with(&setup.visual, |e, _| {
        e.active_tab()
            .map(|t| {
                t.rows
                    .iter()
                    .filter(|r| names.contains(&r.name.as_str()))
                    .map(|r| r.path.clone())
                    .collect()
            })
            .unwrap_or_default()
    });
    with_explorer(setup, |e, cx| {
        e.select_only(None, cx);
        for path in &paths {
            e.toggle_selected(path, cx);
        }
    });
}

#[gpui_kit::test]
fn x_ray_is_offered_for_one_selected_file_and_for_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    assert!(!has(&mut setup.visual, "X-Ray"), "nothing selected");
    select_names(&mut setup, &["notes.md"]);
    assert!(has(&mut setup.visual, "X-Ray"));
    assert_eq!(role_of(&mut setup.visual, "X-Ray"), Some(Role::Button));
    // A folder is not a file to look into.
    select_names(&mut setup, &["sub"]);
    assert!(!has(&mut setup.visual, "X-Ray"));
    // Several are renamed and zipped, not looked into.
    select_names(&mut setup, &["notes.md", "file2.txt"]);
    assert!(!has(&mut setup.visual, "X-Ray"));
}

#[gpui_kit::test]
fn rename_and_zip_are_offered_for_several_selected_items_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    select_names(&mut setup, &["notes.md"]);
    assert!(!has(&mut setup.visual, "Rename") && !has(&mut setup.visual, "Zip"));
    select_names(&mut setup, &["notes.md", "file2.txt"]);
    assert_eq!(role_of(&mut setup.visual, "Rename"), Some(Role::Button));
    assert_eq!(role_of(&mut setup.visual, "Zip"), Some(Role::Button));
}

/// [#208](https://github.com/shadijhade/glint/issues/208)
#[gpui_kit::test]
fn the_buttons_for_what_is_selected_are_gone_once_they_are_hidden(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    setup.visual.simulate_resize(size(px(1600.), px(600.)));
    go(&mut setup, "C:\\a");
    let shown = |setup: &mut Setup, names: &[&str]| {
        select_names(setup, names);
        ["X-Ray", "Rename", "Zip", "Copy paths"].map(|button| has(&mut setup.visual, button))
    };
    let (one, two) = (["notes.md"], ["notes.md", "file2.txt"]);
    assert_eq!(shown(&mut setup, &one), [true, false, false, false]);
    assert_eq!(shown(&mut setup, &two), [false, true, true, true]);
    setup
        .visual
        .update(|_, cx| state::update(cx, |s| s.status.hide_buttons = true));
    assert_eq!(shown(&mut setup, &one), [false; 4]);
    assert_eq!(shown(&mut setup, &two), [false; 4]);
}

#[gpui_kit::test]
fn no_selection_button_shows_in_an_archive_or_on_a_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    setup.disk.archive_folder(
        "C:\\pack.zip",
        "C:\\pack.zip",
        vec![file("C:\\pack.zip", "a.txt", 1, 1), file("C:\\pack.zip", "b.txt", 2, 2)],
    );
    go(&mut setup, "C:\\pack.zip");
    select_names(&mut setup, &["a.txt", "b.txt"]);
    assert!(bar_summary(&setup).selected == 2 && !bar_summary(&setup).rights.writable);
    assert!(!has(&mut setup.visual, "Rename") && !has(&mut setup.visual, "Zip"));
    select_names(&mut setup, &["a.txt"]);
    assert!(!has(&mut setup.visual, "X-Ray"));
    let storage = r"shell:Devices\Pixel 8\Storage";
    setup.disk.folder(
        storage,
        vec![file(storage, "a.txt", 1, 1), file(storage, "b.txt", 2, 2)],
    );
    go(&mut setup, storage);
    select_names(&mut setup, &["a.txt", "b.txt"]);
    assert!(bar_summary(&setup).selected == 2 && !has(&mut setup.visual, "Rename") && !has(&mut setup.visual, "Zip"));
    // A folder on disk is writable again.
    go(&mut setup, "C:\\a");
    assert!(bar_summary(&setup).rights.writable);
}

#[gpui_kit::test]
fn the_buttons_wait_for_their_widths(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    select_names(&mut setup, &["notes.md", "file2.txt"]);
    // Rename shows from the medium width (28 rem), Zip from the large (32 rem); a 30 rem window has the first.
    let rem = setup.visual.update(|window, _| f32::from(window.rem_size()));
    setup.visual.simulate_resize(size(px(rem * 30.), px(600.)));
    assert!(has(&mut setup.visual, "Rename"));
    assert!(!has(&mut setup.visual, "Zip"));
    setup.visual.simulate_resize(size(px(rem * 20.), px(600.)));
    assert!(!has(&mut setup.visual, "Rename"));
}

#[gpui_kit::test]
fn rename_opens_the_batch_rename_for_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    select_names(&mut setup, &["notes.md", "file2.txt"]);
    click(&mut setup, "status-bar-rename");
    assert!(has(&mut setup.visual, "Rename items"));
}

#[gpui_kit::test]
fn x_ray_opens_the_dialog_for_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    select_names(&mut setup, &["notes.md"]);
    click(&mut setup, "status-bar-xray");
    assert!(has(&mut setup.visual, "File X-Ray: notes.md"));
}

#[gpui_kit::test]
fn zip_compresses_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut setup = setup(cx, index(IndexState::Off, vec![]), Ok(index(IndexState::On, vec![])));
    go(&mut setup, "C:\\a");
    select_names(&mut setup, &["notes.md", "file2.txt"]);
    click(&mut setup, "status-bar-zip");
    settle(&mut setup.visual, |_| !setup.disk.compressions().is_empty());
    let compressions = setup.disk.compressions();
    assert_eq!(compressions.len(), 1);
    let mut paths = compressions[0].0.paths.clone();
    paths.sort();
    assert_eq!(paths, ["C:\\a\\file2.txt", "C:\\a\\notes.md"]);
    assert_eq!(compressions[0].0.format, explorer::CompressFormat::Zip);
}

/// What a screen reader hears of a file being written sets its facts apart with the separator the language words, not
/// with a ": " and ", " written in the code.
#[test]
fn a_file_being_written_is_heard_as_the_facts_of_one_thing() {
    use super::activity::written_label;
    use glint_model::i18n::{Language, speaking};
    let said = |language| speaking(language, || written_label("a.txt", "12 KB", "just now"));
    assert_eq!(said(Language::En), "a.txt, 12 KB, just now");
    assert_eq!(said(Language::Pseudo), "[[a.txt, 12 KB ·], just now ·]");
}
