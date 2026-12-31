use super::list::{Item, flatten, kind_label};
use super::model::{Filter, History, Problem, Source};
use super::words::{day_heading, describe, local_day, old_folder};
use super::words::{long_date, windows_text};
use super::{DAY, DEBOUNCE, MAX, open_with};
use crate::components::status_bar::index::{self, Index, IndexError, IndexState};
use crate::kit::prelude::*;
use crate::platform::local_time::local_system_time;
use crate::testing::{self, has, notices, role_of, window};
use glint_core::index::HistoryKind as Kind;
use glint_core::index::{HistoryAnswer, HistoryEvent};
use glint_model::format::{format_date, now_ms};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// A source whose answer the test can change, which records what it was asked and counts the times instant search
/// was turned on.
#[derive(Clone)]
struct Fake {
    answer: Arc<Mutex<Result<HistoryAnswer, Problem>>>,
    asked: Arc<Mutex<Vec<(String, i64, u32)>>>,
    enables: Arc<AtomicUsize>,
}

impl Fake {
    fn new(answer: Result<HistoryAnswer, Problem>) -> Self {
        Self {
            answer: Arc::new(Mutex::new(answer)),
            asked: Arc::new(Mutex::new(Vec::new())),
            enables: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn set_answer(&self, answer: Result<HistoryAnswer, Problem>) {
        *self.answer.lock().unwrap() = answer;
    }

    fn asked(&self) -> Vec<(String, i64, u32)> {
        self.asked.lock().unwrap().clone()
    }

    fn source(&self) -> Source {
        let (answer, asked) = (self.answer.clone(), self.asked.clone());
        Source {
            answer: Arc::new(move |query: String, since: i64, max: u32| {
                asked.lock().unwrap().push((query, since, max));
                let answer = answer.lock().unwrap().clone();
                Box::pin(async move { answer })
            }),
        }
    }

    /// The views' instant search, off until turned on, which turning on answers with `turned`. Once it is on, the
    /// service says so when asked, as a real one does.
    fn index(&self, turned: Result<(), IndexError>) -> index::Source {
        let enables = self.enables.clone();
        let state = Arc::new(Mutex::new(IndexState::Off));
        let (read, set) = (state.clone(), state);
        let index = |state| Index {
            state,
            version: None,
            volumes: Vec::new(),
            error: None,
        };
        index::Source {
            status: Arc::new(move || {
                let now = *read.lock().unwrap();
                Box::pin(async move { Ok(index(now)) })
            }),
            enable: Arc::new(move || {
                enables.fetch_add(1, Ordering::SeqCst);
                if turned.is_ok() {
                    *set.lock().unwrap() = IndexState::On;
                }
                let turned = turned.clone().map(|()| index(IndexState::On));
                Box::pin(async move { turned })
            }),
        }
    }
}

fn event(kind: Kind, path: &str) -> HistoryEvent {
    HistoryEvent {
        time: now_ms() - 60_000,
        kind,
        dir: false,
        path: path.into(),
        to: None,
        was: None,
        now: None,
        items: 0,
        burst: false,
    }
}

fn answer(events: Vec<HistoryEvent>) -> HistoryAnswer {
    HistoryAnswer {
        events,
        limited: false,
        oldest: 0,
        elapsed: 3.0,
    }
}

/// Lets the model's work (on core's runtime, another thread) come back to the foreground until `done`.
fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the history", done);
}

/// The line under the list says how many changes in its language's form for the number, and joins its parts as the
/// language does: the pseudo-language brackets the count, "kept since" and each joint.
#[test]
fn the_summary_counts_in_the_languages_form_and_joins_its_parts_as_it_does() {
    use glint_model::i18n::{Language, speaking};
    let mut kept = answer(Vec::new());
    kept.oldest = 1_700_000_000_000;
    let english = speaking(Language::En, || super::HistoryDialog::summary(&kept, 1)).to_string();
    // The date is as Windows' region writes it, which isn't English on every PC.
    let since = format_date(kept.oldest, Some(0), Language::En);
    assert!(
        english.starts_with(&format!("1 change · kept since {since} · ")),
        "{english}"
    );
    kept.oldest = now_ms();
    let today = speaking(Language::En, || super::HistoryDialog::summary(&kept, 1)).to_string();
    assert!(!today.contains("Today"), "{today}");
    let pseudo = speaking(Language::Pseudo, || super::HistoryDialog::summary(&kept, 4)).to_string();
    assert!(pseudo.contains("[4 "), "{pseudo}");
    assert_eq!(pseudo.matches('[').count(), 4, "{pseudo}");
}

#[test]
fn how_each_change_is_described() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let renamed = HistoryEvent {
        to: Some("C:\\docs\\final.docx".into()),
        ..event(Kind::Renamed, "C:\\docs\\report.docx")
    };
    assert_eq!(
        describe(&renamed),
        ("report.docx → final.docx".to_string(), "C:\\docs".to_string())
    );
    let moved = HistoryEvent {
        to: Some("D:\\backup\\a.txt".into()),
        ..event(Kind::Moved, "C:\\docs\\a.txt")
    };
    assert_eq!(
        describe(&moved),
        ("a.txt".to_string(), "C:\\docs → D:\\backup".to_string())
    );
    let folder = HistoryEvent {
        dir: true,
        items: 3,
        ..event(Kind::Recycled, "C:\\old")
    };
    assert_eq!(
        describe(&folder),
        (
            "old and 3 items in it".to_string(),
            "To the Recycle Bin from C:\\".to_string()
        )
    );
    let restored = HistoryEvent {
        to: Some("C:\\docs\\a.txt".into()),
        ..event(Kind::Restored, "C:\\$Recycle.Bin\\a.txt")
    };
    assert_eq!(
        describe(&restored),
        ("a.txt".to_string(), "Back in C:\\docs".to_string())
    );
    let emptied = HistoryEvent {
        was: Some("C:\\docs\\gone.txt".into()),
        ..event(Kind::Emptied, "C:\\$Recycle.Bin\\x")
    };
    assert_eq!(
        describe(&emptied),
        (
            "gone.txt".to_string(),
            "Deleted from the Recycle Bin; it was in C:\\docs".to_string()
        )
    );
    let burst = HistoryEvent {
        burst: true,
        items: 1,
        ..event(Kind::Deleted, "C:\\cache")
    };
    assert_eq!(
        describe(&burst),
        ("1 more item".to_string(), "Deleted in C:\\cache".to_string())
    );
    assert_eq!(old_folder(&emptied), Some("C:\\docs".to_string()));
    assert_eq!(old_folder(&event(Kind::Emptied, "C:\\x")), None);
}

/// The arrow between what a renamed or moved item was and what it is now is the catalog's, so a language that reads
/// right to left can point it the other way.
#[test]
fn the_arrow_of_a_rename_or_a_move_is_the_languages() {
    use glint_model::i18n::{Language, speaking};
    let renamed = HistoryEvent {
        to: Some("C:\\docs\\final.docx".into()),
        ..event(Kind::Renamed, "C:\\docs\\report.docx")
    };
    let moved = HistoryEvent {
        to: Some("D:\\backup\\a.txt".into()),
        ..event(Kind::Moved, "C:\\docs\\a.txt")
    };
    let (renamed, moved) = speaking(Language::Pseudo, || (describe(&renamed).0, describe(&moved).1));
    assert_eq!(renamed, "[report.docx → final.docx ·]");
    assert_eq!(moved, "[C:\\docs → D:\\backup ·]");
}

/// Each side of the arrow is an isolate of its own, so an Arabic name keeps its order beside an English one.
#[test]
fn the_names_around_a_rename_arrow_are_isolated() {
    let renamed = HistoryEvent {
        to: Some("C:\\docs\\final.docx".into()),
        ..event(Kind::Renamed, "C:\\docs\\تقرير.docx")
    };
    assert_eq!(describe(&renamed).0, "\u{2068}تقرير.docx\u{2069} → final.docx");
    let moved = HistoryEvent {
        to: Some("D:\\نسخة\\a.txt".into()),
        ..event(Kind::Moved, "C:\\docs\\a.txt")
    };
    assert_eq!(describe(&moved).1, "C:\\docs → \u{2068}D:\\نسخة\u{2069}");
}

/// What went with a deleted folder is counted in the forms the interface's language has for a count, such as Arabic's
/// for two, and so is what else went in a burst.
#[test]
fn what_went_with_a_folder_is_counted_in_the_languages_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let folder = HistoryEvent {
        dir: true,
        items: 2,
        ..event(Kind::Recycled, "C:\\old")
    };
    let burst = HistoryEvent {
        burst: true,
        items: 2,
        ..event(Kind::Deleted, "C:\\cache")
    };
    let (named, more, two, more_two) = speaking(Language::Ar, || {
        (
            describe(&folder).0,
            describe(&burst).0,
            plural(2, "item"),
            plural(2, "more item"),
        )
    });
    assert!(named.contains("old") && named.contains(&two), "{named}");
    assert_eq!(more, more_two);
}

/// A day list's shape: "D" for a heading, "C" for a change.
fn shape(items: &[Item]) -> String {
    items
        .iter()
        .map(|item| match item {
            Item::Day(_) => 'D',
            Item::Change(_) => 'C',
        })
        .collect()
}

/// Local noon of the day `ms` falls on.
fn local_noon(ms: i64) -> i64 {
    let t = local_system_time(ms).expect("a time Windows can convert");
    let since_midnight = (i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond)) * 1000
        + i64::from(t.wMilliseconds);
    ms - since_midnight + DAY / 2
}

#[test]
fn local_days_headings_and_times_read_as_windows_writes_them() {
    use windows::Win32::Foundation::SYSTEMTIME;
    let _guard = testing::lock();
    testing::set_rtl(false);
    // Local midday today, yesterday and last week: judged by local days, whatever this PC's zone.
    let today = local_noon(now_ms());
    assert_eq!(day_heading(today, today), "Today");
    assert_eq!(day_heading(today - DAY, today), "Yesterday");
    assert_eq!(local_day(today) - local_day(today - 2 * DAY), 2);
    let older = day_heading(today - 5 * DAY, today).to_string();
    assert!(older != "Today" && older != "Yesterday" && older.chars().any(|c| c.is_ascii_digit()));
    assert_eq!(older, long_date(today - 5 * DAY), "the date alone, in the long form");
    // Windows' pictures for a named locale: the time alone, and the long date.
    let st = SYSTEMTIME {
        wYear: 2026,
        wMonth: 10,
        wDay: 3,
        wDayOfWeek: 6,
        wHour: 16,
        wMinute: 15,
        ..SYSTEMTIME::default()
    };
    assert_eq!(windows_text(&st, Some("en-US"), false).as_deref(), Some("4:15 PM"));
    let long = windows_text(&st, Some("en-US"), true).unwrap_or_default();
    assert!(
        long.contains("October") && long.contains("2026") && !long.contains("4:15"),
        "{long}"
    );
}

#[test]
fn days_keep_the_order_and_drop_what_the_filter_hides() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let day = |n: i64| n * DAY + 1_000;
    let events = vec![
        HistoryEvent {
            time: day(10) + 500,
            ..event(Kind::Deleted, "C:\\a")
        },
        HistoryEvent {
            time: day(10),
            ..event(Kind::Renamed, "C:\\b")
        },
        HistoryEvent {
            time: day(9),
            ..event(Kind::Deleted, "C:\\c")
        },
    ];
    let now = day(10);
    let everything = flatten(&events, Filter::Everything, now);
    assert_eq!(shape(&everything), "DCCDC");
    assert_eq!(everything[0], Item::Day("Today".into()));
    assert_eq!(everything[1], Item::Change(0));
    assert_eq!(everything[2], Item::Change(1));
    assert_eq!(everything[3], Item::Day("Yesterday".into()));
    assert_eq!(everything[4], Item::Change(2));
    assert_eq!(
        shape(&flatten(&events, Filter::Deleted, now)),
        "DCDC",
        "two days still have a deletion"
    );
    let moved = flatten(&events, Filter::MovedAndRenamed, now);
    assert_eq!(shape(&moved), "DC");
    assert_eq!(moved[1], Item::Change(1));
    assert_eq!(flatten(&events, Filter::RecycleBin, now), Vec::new());
}

#[gpui_kit::test]
fn the_day_list_is_built_once_per_answer_and_filter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let renamed = HistoryEvent {
        to: Some("C:\\b2.txt".into()),
        ..event(Kind::Renamed, "C:\\b.txt")
    };
    let fake = Fake::new(Ok(answer(vec![event(Kind::Deleted, "C:\\a.txt"), renamed])));
    let view = visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Deleted: a.txt, C:\\"));
    assert!(has(&mut visual, "Renamed: b.txt → b2.txt, C:\\"));
    let first = view.read_with(&visual, |v, _| Rc::as_ptr(&v.shown.items));
    // Redrawing with the same answer and filter (as typing or the spinner does) reuses the list.
    visual.update(|_, cx| view.update(cx, |_, cx| cx.notify()));
    visual.run_until_parked();
    assert!(has(&mut visual, "Deleted: a.txt, C:\\"));
    assert_eq!(view.read_with(&visual, |v, _| Rc::as_ptr(&v.shown.items)), first);
    // A new filter builds a new one: only the deletion is kept.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("history-filter-1", cx);
    });
    visual.run_until_parked();
    assert!(has(&mut visual, "Deleted: a.txt, C:\\"));
    assert!(!has(&mut visual, "Renamed: b.txt → b2.txt, C:\\"));
    assert_ne!(view.read_with(&visual, |v, _| Rc::as_ptr(&v.shown.items)), first);
}

#[gpui_kit::test]
fn a_long_answer_draws_only_the_rows_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    // The service sends up to 5,000 changes; the dialog must not lay out all of them.
    // All on one day (local noon of today, back 50 minutes at most), so the heading count is fixed.
    let noon = local_noon(now_ms());
    let events: Vec<HistoryEvent> = (0..3000i64)
        .map(|i| HistoryEvent {
            time: noon - i * 1_000,
            ..event(Kind::Deleted, &format!("C:\\dir\\file{i}.txt"))
        })
        .collect();
    let fake = Fake::new(Ok(answer(events)));
    let view = visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Deleted: file0.txt, C:\\dir"));
    assert_eq!(
        view.read_with(&visual, |v, _| v.shown.items.len()),
        3001,
        "one heading and 3,000 changes are in the list"
    );
    let drawn = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_all_by_role(Role::Group).len()
    });
    assert!(drawn < 100, "{drawn} groups drawn for 3,000 changes");
    assert!(
        !has(&mut visual, "Deleted: file2999.txt, C:\\dir"),
        "the last change is far below the fold"
    );
}

#[gpui_kit::test]
fn the_dialog_asks_the_service_then_lists_what_it_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Ok(answer(vec![
        HistoryEvent {
            to: Some("C:\\docs\\final.txt".into()),
            ..event(Kind::Renamed, "C:\\docs\\report.txt")
        },
        event(Kind::Deleted, "C:\\docs\\old.txt"),
    ])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), "report"));
    // The request is out at once, and the old answer's place is the spinner.
    visual.run_until_parked();
    settle(&mut visual, |cx| has(cx, "Renamed: report.txt → final.txt, C:\\docs"));
    let asked = fake.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "report");
    assert_eq!(asked[0].2, MAX);
    assert!(
        (now_ms() - 7 * DAY - asked[0].1).abs() < 60_000,
        "the default span is a week"
    );
    assert_eq!(role_of(&mut visual, "Deleted: old.txt, C:\\docs"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Moved and deleted"), Some(Role::Group));
}

#[gpui_kit::test]
fn a_span_button_asks_the_service_again_over_that_span(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let moved = HistoryEvent {
        to: Some("D:\\a.txt".into()),
        ..event(Kind::Moved, "C:\\a.txt")
    };
    let fake = Fake::new(Ok(answer(vec![moved])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Moved: a.txt, C:\\ → D:\\"));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("history-span-2", cx);
    });
    settle(&mut visual, |_| fake.asked().len() == 2);
    assert!((now_ms() - 30 * DAY - fake.asked()[1].1).abs() < 60_000, "30 days");
}

#[gpui_kit::test]
fn typing_waits_for_a_pause_and_then_searches_for_what_was_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Ok(answer(Vec::new())));
    let source = fake.source();
    let history = visual.update(|_, cx| cx.new(|_| History::new(source, String::new())));
    visual.update(|_, cx| history.update(cx, History::load));
    settle(&mut visual, |cx| history.read_with(cx, |h, _| !h.loading()));
    visual.update(|_, cx| history.update(cx, |history, cx| history.set_typed("pdf".into(), cx)));
    visual.run_until_parked();
    assert_eq!(
        fake.asked().len(),
        1,
        "nothing is asked while the typing is still going"
    );
    cx.executor().advance_clock(DEBOUNCE + Duration::from_millis(50));
    settle(&mut visual, |_| fake.asked().len() == 2);
    assert_eq!(fake.asked()[1].0, "pdf");
    visual.update(|_, cx| assert_eq!(history.read(cx).query(), "pdf"));
}

#[gpui_kit::test]
fn an_index_that_is_off_offers_to_turn_it_on_and_then_reads_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Err(Problem::Off));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| {
        has(cx, "This comes from instant search, which isn't on")
    });
    assert_eq!(
        role_of(&mut visual, "This comes from instant search, which isn't on"),
        Some(Role::Alert)
    );
    assert_eq!(role_of(&mut visual, "Turn on instant search"), Some(Role::Button));
    // The button turns it on, and the history is read again: with the service answering now.
    visual.update(|_, cx| index::init_with(cx, fake.index(Ok(()))));
    fake.set_answer(Ok(answer(vec![event(Kind::Deleted, "C:\\gone.txt")])));
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("history-enable", cx);
    });
    settle(&mut visual, |cx| has(cx, "Deleted: gone.txt, C:\\"));
    assert_eq!(fake.enables.load(Ordering::SeqCst), 1);
    assert_eq!(fake.asked().len(), 2, "read again once it's on");
    // The model every view reads now has it on.
    let on = visual.update(|_, cx| index::shared_model(cx).read(cx).info().map(|info| info.state));
    assert_eq!(on, Some(IndexState::On));
}

/// A portable copy can't turn on or update an installed Glint's service: it says whose it is instead.
#[gpui_kit::test]
fn a_portable_copy_offers_no_instant_search_for_the_history(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let mut visual = window(cx);
    for (problem, title) in [
        (Problem::Off, "This comes from instant search, which isn't on"),
        (
            Problem::TooOld,
            "The instant search service running is from before this history",
        ),
    ] {
        let fake = Fake::new(Err(problem));
        visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
        settle(&mut visual, |cx| has(cx, title));
        let (why, button) = visual.update(|window, cx| {
            window.render_frame(cx);
            let notice = window.find("history-problem");
            (
                notice.description().map(str::to_owned),
                window.try_find("history-enable").is_some(),
            )
        });
        assert_eq!(why.as_deref(), Some(glint_core::index::ONLY_ASKS));
        assert!(!button, "{title}");
        visual.update(WindowExt::close_dialog);
        visual.run_until_parked();
    }
}

/// A declined approval prompt says nothing, and the history isn't read again.
#[gpui_kit::test]
fn a_declined_prompt_to_turn_it_on_says_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Err(Problem::Off));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| {
        has(cx, "This comes from instant search, which isn't on")
    });
    visual.update(|_, cx| index::init_with(cx, fake.index(Err(IndexError::Cancelled))));
    let before = notices(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("history-enable", cx);
    });
    settle(&mut visual, |_| fake.enables.load(Ordering::SeqCst) == 1);
    testing::settle_notifications(&mut visual);
    assert_eq!(notices(&mut visual), before);
    assert_eq!(fake.asked().len(), 1);
}

#[gpui_kit::test]
fn a_kind_with_no_changes_among_those_there_says_that_nothing_matches(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Ok(answer(vec![event(Kind::Deleted, "C:\\docs\\old.txt")])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Deleted: old.txt, C:\\docs"));
    testing::click(&mut visual, "history-filter-3");
    assert_eq!(role_of(&mut visual, "Nothing matches"), Some(Role::Status));
}

#[gpui_kit::test]
fn an_empty_answer_names_the_query(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Ok(answer(Vec::new())));
    visual.update(|window, cx| open_with(window, cx, fake.source(), "nothing"));
    let line = "Nothing with “nothing” in it in this time";
    settle(&mut visual, |cx| has(cx, line));
    assert_eq!(role_of(&mut visual, line), Some(Role::Status));
}

/// Bug: "Nothing with “\\server\team” in it in this time", as if nobody had moved or deleted anything on the share.
#[gpui_kit::test]
fn a_network_folders_history_is_said_to_be_unknown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let line = "What is moved or deleted on a network drive isn't known here";
    // Turning instant search on changes nothing there, so that isn't offered.
    for answered in [Ok(answer(Vec::new())), Err(Problem::Off)] {
        let mut visual = window(cx);
        let fake = Fake::new(answered);
        visual.update(|window, cx| open_with(window, cx, fake.source(), r"\\server\team"));
        settle(&mut visual, |cx| has(cx, line));
        assert_eq!(role_of(&mut visual, line), Some(Role::Status));
        assert!(!testing::has_id(&mut visual, "history-enable"));
    }
}

#[gpui_kit::test]
fn reveal_is_offered_for_what_is_still_there_and_never_for_the_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let moved = HistoryEvent {
        to: Some("D:\\new\\a.txt".into()),
        now: Some("D:\\new\\a.txt".into()),
        ..event(Kind::Moved, "C:\\a.txt")
    };
    let binned = HistoryEvent {
        now: Some("C:\\$Recycle.Bin\\S-1\\$R1.txt".into()),
        ..event(Kind::Recycled, "C:\\b.txt")
    };
    let fake = Fake::new(Ok(answer(vec![moved, binned])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Show it where it is now: D:\\new\\a.txt"));
    assert_eq!(
        role_of(&mut visual, "Show it where it is now: D:\\new\\a.txt"),
        Some(Role::Button)
    );
    // The copy in the Recycle Bin has nowhere to be shown, so it offers the folder it was in, and never the bin.
    assert_eq!(
        role_of(&mut visual, "Open the folder it was in: C:\\"),
        Some(Role::Button)
    );
    assert!(!has(
        &mut visual,
        "Show it where it is now: C:\\$Recycle.Bin\\S-1\\$R1.txt"
    ));
    assert!(!has(&mut visual, "now in C:\\$Recycle.Bin\\S-1"));
}

#[gpui_kit::test]
fn the_button_of_a_change_comes_with_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let changes = ["C:\\docs\\a.txt", "C:\\docs\\b.txt"].map(|path| event(Kind::Deleted, path));
    let fake = Fake::new(Ok(answer(changes.to_vec())));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Deleted: b.txt, C:\\docs"));
    for row in 0..2_usize {
        testing::assert_comes_with_tab(&mut visual, &format!("the button of change {row}"), |cx| {
            testing::by_id(cx, ("history-open", row))
        });
    }
}

/// A row that has moved on since sets where it was apart from where it is now by the separator the language words,
/// not by a " · " written in the code.
#[test]
fn where_an_item_is_now_is_set_apart_by_the_languages_separator() {
    use glint_model::i18n::{Language, speaking};
    let said = |language| {
        speaking(language, || {
            super::rows::place_line("C:\\old", Some("D:\\later\\a.txt"))
        })
    };
    assert_eq!(said(Language::En), "C:\\old · now in D:\\later");
    assert_eq!(
        speaking(Language::En, || super::rows::place_line("C:\\old", None)),
        "C:\\old"
    );
    let apart = speaking(Language::Pseudo, || {
        crate::i18n::join(
            &["C:\\old", &crate::t!("now in {folder}", folder = "D:\\later")],
            crate::i18n::Separator::Dot,
        )
    });
    assert_eq!(said(Language::Pseudo), apart);
}

/// A row's name, its kind and then its facts, is worded by the catalog, which the pseudo-language brackets.
#[gpui_kit::test]
fn a_rows_name_is_worded_by_the_catalog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut visual = window(cx);
    let fake = Fake::new(Ok(answer(vec![event(Kind::Deleted, "C:\\a.txt")])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), ""));
    settle(&mut visual, |cx| has(cx, "Deleted: a.txt, C:\\"));
    glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        let facts = crate::i18n::join(&["a.txt", "C:\\"], crate::i18n::Separator::Comma);
        let said = crate::kit::label_and_value(&kind_label(Kind::Deleted), &facts);
        assert!(said.starts_with("[[") && said.ends_with(" ·]"), "{said}");
        assert_eq!(role_of(&mut visual, &said), Some(Role::Group));
    });
}

#[gpui_kit::test]
fn arabic_names_and_the_mirrored_dialog_render_without_trouble(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = window(cx);
    testing::set_rtl(true);
    let arabic = HistoryEvent {
        to: Some("C:\\مستندات\\التقرير النهائي.docx".into()),
        ..event(Kind::Renamed, "C:\\مستندات\\تقرير.docx")
    };
    let fake = Fake::new(Ok(answer(vec![arabic.clone()])));
    visual.update(|window, cx| open_with(window, cx, fake.source(), "تقرير"));
    let (name, place) = describe(&arabic);
    let facts = crate::i18n::join(&[name.as_str(), place.as_str()], crate::i18n::Separator::Comma);
    let label = crate::kit::label_and_value(&kind_label(Kind::Renamed), &facts);
    settle(&mut visual, |cx| has(cx, &label));
    assert_eq!(role_of(&mut visual, &label), Some(Role::Group));
    // The dialog's own name is the catalog's Arabic.
    assert_eq!(role_of(&mut visual, "Moved and deleted"), Some(Role::Group));
    testing::set_rtl(false);
}
