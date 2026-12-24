use super::model::HOUR;
use super::model::{
    DEFAULT_WINDOW_MS, Effects, Source, Tab, bar_percent, filter_entries, filter_live, horizon_to, relative_folder,
    windows,
};
use super::{make, open_with, title_for};
use crate::dialogs::action_run::CoreError;
use crate::kit::prelude::*;
use crate::testing::{self, has, role_of, settle, window};
use crate::{state, theme};
use glint_core::timeline::{Change, HotSubfolder, LiveFsEvent, TimelineEntry, TimelineReport};
use glint_model::format::{format_date, now_ms};
use glint_model::store::FontSize;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};

/// How wide an element is: a row is as wide as its list, so what is at its end stands under the row's before.
fn width_of(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> Pixels {
    testing::by_id(cx, id).bounds().size.width
}

fn entry(folder: &str, name: &str, size: u64, modified: i64) -> TimelineEntry {
    TimelineEntry {
        path: format!("{folder}\\{name}"),
        name: name.into(),
        folder: folder.into(),
        size,
        modified,
    }
}

fn report() -> TimelineReport {
    TimelineReport {
        root: "C:\\Work".into(),
        window_ms: HOUR,
        entries: vec![
            entry("C:\\Work\\src", "main.rs", 4096, 1_700_000_300_000),
            entry("C:\\Work", "notes.txt", 100, 1_700_000_200_000),
            entry("C:\\Work\\src", "lib.rs", 2048, 1_700_000_100_000),
        ],
        hot_folders: vec![
            HotSubfolder {
                path: "C:\\Work\\src".into(),
                name: "src".into(),
                bytes_changed: 6144,
                files_changed: 2,
            },
            HotSubfolder {
                path: "C:\\Work\\docs".into(),
                name: "docs".into(),
                bytes_changed: 1024,
                files_changed: 1,
            },
        ],
        live_events: vec![
            LiveFsEvent {
                path: "C:\\Work\\src\\main.rs".into(),
                name: "main.rs".into(),
                kind: Change::Modified,
                timestamp_ms: 1_700_000_300_000,
                size: Some(4096),
                dir: false,
            },
            LiveFsEvent {
                path: "C:\\Work\\old.txt".into(),
                name: "old.txt".into(),
                kind: Change::Deleted,
                timestamp_ms: 1_700_000_250_000,
                size: None,
                dir: false,
            },
        ],
        total_bytes_changed: 6244,
        total_files_changed: 3,
        last_change: Some(1_700_000_300_000),
        files_scanned: 250,
        stopped_early: false,
        from_index: false,
        elapsed_ms: 12.34,
    }
}

/// The status line while a scan of `C:\Work` is under way.
const SCANNING: &str = "Scanning modification timestamps across Work…";

#[derive(Default)]
struct Log {
    scans: AtomicUsize,
    stops: AtomicUsize,
    last_window: AtomicI64,
    revealed: Mutex<Vec<String>>,
    opened: Mutex<Vec<String>>,
    shown: Mutex<Vec<String>>,
}

fn fake(answer: Result<TimelineReport, CoreError>) -> (Source, Arc<Log>) {
    let log = Arc::new(Log::default());
    let (a, b) = (log.clone(), log.clone());
    let source = Source {
        scan: Arc::new(move |_, window_ms| {
            a.scans.fetch_add(1, Ordering::SeqCst);
            a.last_window.store(window_ms, Ordering::SeqCst);
            let answer = answer.clone();
            Box::pin(async move { answer })
        }),
        stop: Arc::new(move || {
            b.stops.fetch_add(1, Ordering::SeqCst);
        }),
    };
    (source, log)
}

/// [`fake`] whose scans answer only when the test lets them: one message on the returned sender lets one scan
/// answer. A scan that "is under way" is then a state the test holds for as long as it likes, rather than one
/// that an answer from core's threads may end before the test has looked.
fn gated(answer: Result<TimelineReport, CoreError>) -> (Source, Arc<Log>, async_channel::Sender<()>) {
    let (source, log) = fake(Ok(report()));
    let (release, released) = async_channel::unbounded::<()>();
    let ungated = source.scan.clone();
    let source = Source {
        scan: Arc::new(move |root, window_ms| {
            let (scan, released, answer) = (ungated(root, window_ms), released.clone(), answer.clone());
            Box::pin(async move {
                let _ = released.recv().await;
                let _ = scan.await;
                answer
            })
        }),
        ..source
    };
    (source, log, release)
}

fn effects(log: &Arc<Log>) -> Effects {
    let (a, b, c) = (log.clone(), log.clone(), log.clone());
    Effects {
        reveal: Rc::new(move |path, _| a.revealed.lock().unwrap().push(path.to_string())),
        navigate: Rc::new(move |path, _| b.opened.lock().unwrap().push(path.to_string())),
        show_in_file_explorer: Rc::new(move |path, _| c.shown.lock().unwrap().push(path.to_string())),
    }
}

fn open_dialog(visual: &mut VisualTestContext, root: &str, source: Source, effects: Effects) {
    let root = root.to_string();
    visual.update(|window, cx| open_with(window, cx, root, source, effects));
}

fn click(visual: &mut VisualTestContext, id: impl Into<ElementId> + Clone) {
    testing::click(visual, id);
}

#[test]
fn the_six_time_windows() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let all = windows();
    let shorts: Vec<_> = all.iter().map(|w| w.0.clone()).collect();
    assert_eq!(shorts, ["15m", "1h", "6h", "24h", "7d", "30d"]);
    assert_eq!(all[1].2, DEFAULT_WINDOW_MS);
    assert_eq!(all[5].2, 30 * 24 * 60 * 60 * 1000);
    assert_eq!(all[2].1, "Last 6 hours");
    // They stayed "15m" and "24h" in every language.
    let german = speaking(Language::De, windows).map(|(short, ..)| short);
    assert_eq!(german, ["15 Min.", "1 Std.", "6 Std.", "24 Std.", "7 Tage", "30 Tage"]);
}

/// The note over a list cut short counts the files in the forms the interface's language has for a count, such as
/// Arabic's for two.
#[test]
fn the_newest_note_counts_the_files_in_the_languages_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    assert_eq!(
        super::bodies::newest_note(400, 1200),
        "The newest 400 of 1,200 files touched"
    );
    let (said, two) = speaking(Language::Ar, || (super::bodies::newest_note(1, 2), plural(2, "file")));
    assert!(said.contains(&two), "{said}");
}

/// The empty live tab names the button that is there: the toolbar's is Refresh, not Rescan.
#[test]
fn the_empty_live_hint_names_the_refresh_button() {
    let _guard = testing::lock();
    assert!(super::bodies::live_empty_hint().contains("Refresh"));
}

#[test]
fn filters_match_names_and_paths_and_the_chosen_subfolder() {
    let r = report();
    assert_eq!(filter_entries(&r.entries, "", None), [0, 1, 2]);
    assert_eq!(filter_entries(&r.entries, "  LIB ", None), [2]);
    // The path counts too: "work\src" is in two paths.
    assert_eq!(filter_entries(&r.entries, "work\\src", None), [0, 2]);
    assert_eq!(filter_entries(&r.entries, "", Some("c:\\work\\SRC")), [0, 2]);
    assert_eq!(
        filter_entries(&r.entries, "notes", Some("C:\\Work\\src")),
        Vec::<usize>::new()
    );
    assert_eq!(filter_live(&r.live_events, "OLD"), [1]);
    assert_eq!(filter_live(&r.live_events, ""), [0, 1]);
}

#[test]
fn folders_are_shown_from_the_root_and_bars_have_a_minimum() {
    assert_eq!(relative_folder("C:\\Work", "C:\\Work\\src\\deep"), "src\\deep");
    assert_eq!(relative_folder("C:\\Work", "C:\\Work"), ".");
    assert_eq!(relative_folder("C:\\Work", "D:\\Elsewhere"), "D:\\Elsewhere");
    assert_eq!(bar_percent(6144, 6144), 100.0);
    assert_eq!(bar_percent(1024, 6144), 17.0);
    assert_eq!(bar_percent(1, 6144), 4.0);
    assert_eq!(bar_percent(5, 0), 100.0);
}

#[gpui_kit::test]
fn scans_the_last_hour_in_the_background_then_lists_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log) = fake(Ok(report()));
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
    // Straight after opening: a status line, not a blank dialog.
    assert_eq!(
        role_of(&mut visual, "Scanning modification timestamps across Work…"),
        Some(Role::Status)
    );
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    assert_eq!(log.scans.load(Ordering::SeqCst), 1);
    assert_eq!(log.last_window.load(Ordering::SeqCst), DEFAULT_WINDOW_MS);

    assert_eq!(role_of(&mut visual, "Recent changes in “Work”"), Some(Role::Group));
    assert_eq!(
        role_of(&mut visual, "3 files touched (6.1 KB), Looked at 250 files in 12 ms"),
        Some(Role::Group)
    );
    assert_eq!(role_of(&mut visual, "Changed files (3)"), Some(Role::RadioButton));
    assert_eq!(role_of(&mut visual, "Live (2)"), Some(Role::RadioButton));
    assert_eq!(role_of(&mut visual, "Last hour"), Some(Role::RadioButton));
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find_by_label("Last hour").checked(), Some(true));
        assert_eq!(window.find_by_label("Last 15 minutes").checked(), Some(false));
    });
    let folder = "Only changes in src, 6.0 KB, 2 files";
    assert_eq!(role_of(&mut visual, folder), Some(Role::Button));
    // Rows are named with their size, folder and date; the root's own files show ".".
    let main = "main.rs, 4.0 KB, src, ";
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::Group)
            .iter()
            .any(|g| g.label().is_some_and(|l| l.starts_with(main)))
    });
    assert!(found, "the main.rs row has a name");
    assert!(visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::Group)
            .iter()
            .any(|g| g.label().is_some_and(|l| l.starts_with("notes.txt, 100 B, ., ")))
    }));
}

#[gpui_kit::test]
fn another_time_window_scans_again_and_forgets_the_subfolder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log, release) = gated(Ok(report()));
    open_dialog(&mut visual, r"C:\Work", source, effects(&log));
    // The first scan under way, and then answered.
    assert_eq!(role_of(&mut visual, SCANNING), Some(Role::Status));
    release.try_send(()).unwrap();
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));

    // Choosing a busy folder filters to it and shows the chip that clears it.
    click(&mut visual, ("timeline-hot", 0usize));
    assert!(has(&mut visual, "2 files"));
    assert_eq!(
        role_of(&mut visual, "Clear subfolder filter: In: src"),
        Some(Role::Button)
    );
    // A week: scan again, the filter goes. The scan is held, so it is seen under way.
    click(&mut visual, "timeline-window-4");
    assert_eq!(role_of(&mut visual, SCANNING), Some(Role::Status));
    assert_eq!(log.scans.load(Ordering::SeqCst), 2);
    assert_eq!(log.last_window.load(Ordering::SeqCst), 7 * 24 * 60 * 60 * 1000);
    release.try_send(()).unwrap();
    settle(&mut visual, "the second scan's answer", |cx| !has(cx, SCANNING));
    assert!(has(&mut visual, "3 files"));
    assert!(!has(&mut visual, "Clear subfolder filter: In: src"));
    // Refresh asks again over the same window.
    click(&mut visual, "timeline-refresh");
    assert_eq!(log.scans.load(Ordering::SeqCst), 3);
    assert_eq!(log.last_window.load(Ordering::SeqCst), 7 * 24 * 60 * 60 * 1000);
    release.try_send(()).unwrap();
    settle(&mut visual, "the third scan's answer", |cx| !has(cx, SCANNING));
    assert!(has(&mut visual, "3 files"));
}

/// Bug: a new scan left the one under way running, so clicking through horizons piled up full walks whose
/// answers were then ignored.
#[gpui_kit::test]
fn a_new_scan_stops_the_one_under_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log, _release) = gated(Ok(report()));
    open_dialog(&mut visual, r"C:\Work", source, effects(&log));
    assert_eq!(role_of(&mut visual, SCANNING), Some(Role::Status));
    assert_eq!(log.stops.load(Ordering::SeqCst), 0);
    click(&mut visual, "timeline-window-4");
    assert_eq!(
        log.stops.load(Ordering::SeqCst),
        1,
        "the first scan is stopped for the second"
    );
    click(&mut visual, "timeline-window-5");
    assert_eq!(log.stops.load(Ordering::SeqCst), 2, "and the second for the third");
}

#[gpui_kit::test]
fn typing_filters_the_files_and_the_footer_counts_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let mut cut_short = report();
    cut_short.total_files_changed = 1200;
    let (source, log) = fake(Ok(cut_short));
    let view = visual.update(|window, cx| {
        let view = make(window, cx, r"C:\Work".into(), source, effects(&log));
        super::super::show(window, cx, title_for(r"C:\Work"), px(860.), view.clone());
        view
    });
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    let input = view.read_with(&visual, |dialog, _| dialog.query.clone());
    visual.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.input("LIB", cx);
    });
    visual.run_until_parked();
    assert!(has(&mut visual, "1 file"), "only lib.rs holds LIB");
    assert_eq!(view.read_with(&visual, |dialog, _| dialog.entries.clone()), [2]);
    // The live tab filters by the same box, and the footer counts changes.
    click(&mut visual, "timeline-tab-1");
    assert!(has(&mut visual, "0 changes"));
    assert!(
        has(&mut visual, "Nothing matches"),
        "there are changes, which the box hides"
    );
    click(&mut visual, "timeline-tab-0");
    visual.update(|window, cx| window.input("zzz", cx));
    visual.run_until_parked();
    assert!(has(&mut visual, "Nothing matches"));
    assert!(
        has(&mut visual, "The newest 3 of 1,200 files touched"),
        "the others weren't searched"
    );
    click(&mut visual, "timeline-tab-1");
    assert_eq!(view.read_with(&visual, |dialog, _| dialog.tab()), Tab::Live);
}

#[gpui_kit::test]
fn live_tab_lists_what_was_seen_and_deleted_files_cannot_be_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log) = fake(Ok(report()));
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    click(&mut visual, "timeline-tab-1");
    assert!(has(&mut visual, "2 changes"));
    assert_eq!(
        width_of(&mut visual, ("timeline-live", 0usize)),
        width_of(&mut visual, "timeline-live-list")
    );
    assert_eq!(
        role_of(&mut visual, "modified: main.rs, C:\\Work\\src\\main.rs"),
        Some(Role::Group)
    );
    assert_eq!(
        role_of(&mut visual, "deleted: old.txt, C:\\Work\\old.txt"),
        Some(Role::Group)
    );
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("timeline-live-reveal", 0usize)).is_some());
        assert!(
            window.try_find(("timeline-live-reveal", 1usize)).is_none(),
            "a deleted file has nowhere to open"
        );
    });
    click(&mut visual, ("timeline-live-reveal", 0usize));
    assert_eq!(
        *log.revealed.lock().unwrap(),
        vec!["C:\\Work\\src\\main.rs".to_string()]
    );
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the dialog closes first"));
}

#[gpui_kit::test]
fn row_buttons_reveal_in_glint_or_in_file_explorer_and_hot_folders_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log) = fake(Ok(report()));
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    assert_eq!(
        width_of(&mut visual, ("timeline-entry", 0usize)),
        width_of(&mut visual, "timeline-list")
    );
    // Windows' own Explorer: the dialog stays.
    click(&mut visual, ("timeline-entry-explorer", 1usize));
    assert_eq!(*log.shown.lock().unwrap(), vec!["C:\\Work\\notes.txt".to_string()]);
    visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
    // A folder in Glint: the dialog closes first.
    click(&mut visual, ("timeline-hot-open", 1usize));
    assert_eq!(*log.opened.lock().unwrap(), vec!["C:\\Work\\docs".to_string()]);
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
}

#[gpui_kit::test]
fn the_summary_shows_an_answer_from_the_index(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let mut indexed = report();
    indexed.from_index = true;
    let (source, log) = fake(Ok(indexed));
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    assert_eq!(
        role_of(
            &mut visual,
            "3 files touched (6.1 KB), Looked at 250 files in 12 ms · from the index"
        ),
        Some(Role::Group)
    );
}

/// What the banner says was looked at joins its parts as the language joins facts on one line: the pseudo-language
/// marks each joint, which a hard-coded " · " left out.
#[test]
fn what_was_looked_at_joins_its_parts_as_the_language_does() {
    use glint_model::i18n::{Language, speaking};
    let mut cut = report();
    (cut.from_index, cut.stopped_early) = (true, true);
    let pseudo = speaking(Language::Pseudo, || super::cards::looked(&cut));
    // Two joints open before the first part, whose own text is bracketed too.
    assert!(pseudo.starts_with("[[["), "{pseudo}");
}

/// What a screen reader hears for the banner sets what changed apart from what was looked at as it hears the facts of
/// one thing: the pseudo-language marks the joint, which a hard-coded full stop left out.
#[test]
fn the_banners_label_joins_what_changed_and_what_was_looked_at_as_the_language_does() {
    use glint_model::i18n::{Language, speaking};
    let report = report();
    let (label, touched, looked) = speaking(Language::Pseudo, || {
        let (touched, looked) = (super::cards::touched(&report), super::cards::looked(&report));
        (super::cards::banner_label(&touched, &looked), touched, looked)
    });
    let brackets = |text: &str| text.matches('[').count();
    assert_eq!(brackets(&label), brackets(&touched) + brackets(&looked) + 1, "{label}");
}

#[gpui_kit::test]
fn the_summary_shows_an_answer_cut_short(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let mut cut = report();
    (cut.from_index, cut.stopped_early) = (true, true);
    let (source, log) = fake(Ok(cut));
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
    settle(&mut visual, "the list", |cx| has(cx, "3 files"));
    assert_eq!(
        role_of(
            &mut visual,
            concat!(
                "3 files touched (6.1 KB), Looked at 250 files in 12 ms · from the index",
                " · stopped there: the folder has more"
            )
        ),
        Some(Role::Group)
    );
}

#[gpui_kit::test]
fn errors_are_said_in_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let (source, log) = fake(Err(CoreError::failed("Folder does not exist")));
    open_dialog(&mut visual, "C:\\Gone", source, effects(&log));
    settle(&mut visual, "the error", |cx| has(cx, "Couldn't scan folder timeline"));
    assert_eq!(role_of(&mut visual, "Couldn't scan folder timeline"), Some(Role::Alert));
    assert_eq!(role_of(&mut visual, "Folder does not exist"), Some(Role::Status));
}

#[test]
fn the_shortest_window_that_goes_back_to_a_change() {
    let _guard = testing::lock();
    let name = |ago| horizon_to(1_700_000_000_000 - ago, 1_700_000_000_000).map(|(name, _)| name.to_string());
    assert_eq!(name(HOUR - 1).as_deref(), Some("Last hour"));
    assert_eq!(name(HOUR).as_deref(), Some("Last 6 hours"));
    assert_eq!(name(29 * 24 * HOUR).as_deref(), Some("Last 30 days"));
    assert_eq!(name(31 * 24 * HOUR), None);
}

/// Opens the dialog on a folder in which nothing changed in the last hour, and before that at `last_change`.
fn open_on_nothing(visual: &mut VisualTestContext, last_change: Option<i64>) -> Arc<Log> {
    let nothing = TimelineReport {
        entries: Vec::new(),
        hot_folders: Vec::new(),
        total_bytes_changed: 0,
        total_files_changed: 0,
        last_change,
        ..report()
    };
    let (source, log) = fake(Ok(nothing));
    open_dialog(visual, "C:\\Work", source, effects(&log));
    settle(visual, "the empty line", |cx| {
        has(cx, "No files modified in this time window")
    });
    log
}

/// Where nothing changed in the time chosen, one needn't try the longer ones in turn.
#[gpui_kit::test]
fn an_empty_window_says_when_the_last_change_was_and_looks_back_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let at = now_ms() - 20 * HOUR;
    let log = open_on_nothing(&mut visual, Some(at));
    assert_eq!(
        role_of(&mut visual, "No files modified in this time window"),
        Some(Role::Status)
    );
    let when = format_date(at, Some(now_ms()), glint_model::i18n::Language::En);
    assert!(has(&mut visual, &format!("Last change: {when}")));
    // The line above doesn't count the nothing once more.
    let above = testing::by_id(&mut visual, "timeline-summary");
    assert_eq!(above.label(), Some("Looked at 250 files in 12 ms"));
    click(&mut visual, "timeline-look-back");
    assert_eq!(log.last_window.load(Ordering::SeqCst), 24 * HOUR);
    assert_eq!(log.scans.load(Ordering::SeqCst), 2);
}

/// Before the longest time offered there is nothing to press, and of a time nobody knows nothing is said.
#[gpui_kit::test]
fn a_change_long_ago_has_its_date_and_an_unknown_one_no_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    open_on_nothing(&mut visual, Some(1_700_000_000_000));
    assert!(testing::has_id(&mut visual, "timeline-last-change"));
    assert!(!testing::has_id(&mut visual, "timeline-look-back"));
    let mut visual = window(cx);
    open_on_nothing(&mut visual, None);
    assert!(!testing::has_id(&mut visual, "timeline-last-change"));
}

#[gpui_kit::test]
fn escape_closes_it_and_closing_stops_a_scan_still_running(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    let log = Arc::new(Log::default());
    let b = log.clone();
    let source = Source {
        scan: Arc::new(|_, _| Box::pin(std::future::pending())),
        stop: Arc::new(move || {
            b.stops.fetch_add(1, Ordering::SeqCst);
        }),
    };
    open_dialog(&mut visual, "C:\\Work", source, effects(&log));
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
    assert_eq!(
        log.stops.load(Ordering::SeqCst),
        1,
        "a scan under way is stopped when the dialog goes"
    );
}

/// Bug: a line with fewer folders in it had wider ones, and a longer bar for fewer bytes.
#[gpui_kit::test]
fn the_busiest_folders_are_all_of_one_width(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let hot = |n: u64| HotSubfolder {
        path: format!(r"C:\Work\{n}"),
        name: n.to_string(),
        bytes_changed: 1000 - n,
        files_changed: 1,
    };
    let mut visual = window(cx);
    for folders in 1..=7 {
        let (source, log) = fake(Ok(TimelineReport {
            hot_folders: (0..folders).map(hot).collect(),
            ..report()
        }));
        open_dialog(&mut visual, r"C:\Work", source, effects(&log));
        settle(&mut visual, "the list", |cx| has(cx, "3 files"));
        let medium = FontSize::Medium;
        for (width, letters, most) in [
            (1000., medium, 3),
            (640., medium, 2),
            (520., medium, 2),
            (520., FontSize::ExtraLarge, 1),
        ] {
            visual.update(|window, cx| {
                state::update(cx, |settings| settings.font_size = letters);
                window.set_rem_size(theme::rem_size(cx));
            });
            visual.simulate_resize(size(px(width), px(700.)));
            testing::frames(&mut visual);
            let shown = usize::try_from(folders.min(6)).expect("a few");
            let places: Vec<_> = (0..shown)
                .map(|n| testing::by_id(&mut visual, ("timeline-hot", n)).bounds())
                .collect();
            let first = places[0];
            for place in &places {
                let off = (place.size.width - first.size.width).abs();
                assert!(off <= px(1.), "{folders} folders in {width} px: {places:?}");
            }
            let beside = places.iter().filter(|place| place.top() == first.top()).count();
            assert!(beside <= most, "{folders} folders in {width} px: {places:?}");
        }
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();
    }
}

/// Bug: the folder that the list is narrowed to was named in a chip wider than the dialog, whose end was cut off.
#[gpui_kit::test]
fn the_chip_of_a_folder_with_a_long_name_stays_in_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let name = "long ".repeat(30).trim_end().to_owned();
    let folder = HotSubfolder {
        path: format!(r"C:\Work\{name}"),
        name,
        bytes_changed: 1000,
        files_changed: 1,
    };
    for rtl in [false, true] {
        let mut visual = window(cx);
        testing::set_rtl(rtl);
        visual.simulate_resize(size(px(640.), px(700.)));
        let (source, log) = fake(Ok(TimelineReport {
            hot_folders: vec![folder.clone()],
            ..report()
        }));
        open_dialog(&mut visual, r"C:\Work", source, effects(&log));
        settle(&mut visual, "the list", |cx| has(cx, "3 files"));
        testing::click(&mut visual, ("timeline-hot", 0_usize));
        let chip = testing::by_id(&mut visual, "timeline-clear-folder").bounds();
        let line = testing::by_id(&mut visual, "timeline-summary").bounds();
        assert!(
            chip.left() >= line.left() && chip.right() <= line.right(),
            "{chip:?} in {line:?}"
        );
        assert!(chip.size.width > px(100.), "{chip:?} still names it");
    }
    testing::set_rtl(false);
}

/// Bug: the button centered its words, so a busy folder's name stood somewhere in the middle of its bar.
#[gpui_kit::test]
fn a_busy_folders_name_begins_where_its_bar_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut visual = window(cx);
        testing::set_rtl(rtl);
        let (source, log) = fake(Ok(report()));
        open_dialog(&mut visual, r"C:\Work", source, effects(&log));
        settle(&mut visual, "the list", |cx| has(cx, "3 files"));
        let card = testing::by_id(&mut visual, ("timeline-hot", 1_usize)).bounds();
        let name = testing::by_id(&mut visual, ("timeline-hot-name", 1_usize)).bounds();
        let before = if rtl {
            card.right() - name.right()
        } else {
            name.left() - card.left()
        };
        assert!(before < px(16.), "{before:?} before the name, mirrored: {rtl}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn arabic_names_and_the_mirrored_layout_render_without_trouble(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let mut arabic = report();
    arabic.entries = vec![entry("C:\\ملفات\\مشروع", "تقرير.docx", 1024, 1_700_000_000_000)];
    arabic.total_files_changed = 1;
    let (source, log) = fake(Ok(arabic));
    open_dialog(&mut visual, "C:\\ملفات", source, effects(&log));
    settle(&mut visual, "the list", |cx| has(cx, "1 file"));
    assert_eq!(role_of(&mut visual, "Recent changes in “ملفات”"), Some(Role::Group));
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(Role::Group)
            .iter()
            .any(|g| g.label().is_some_and(|l| l.starts_with("تقرير.docx, 1.0 KB, مشروع, ")))
    });
    assert!(found, "the Arabic row is named as the file is, without isolates");
    testing::set_rtl(false);
}
