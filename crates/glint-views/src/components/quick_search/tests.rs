//! Headless tests of Quick Search: a fake source behind the view, the real window, real keys and clicks.
//! The window plumbing (showing, placing, hiding the Win32 window) is checked in the real app.

use super::search::Collector;
use super::source::{Fut, SourceError};
use super::*;
use crate::explorer::fake::path_with_unit;
use crate::platform::dragdrop::{DragEnd, DragError, DropEffect};
use crate::testing;
use glint_core::find::Engine;
use glint_model::entries::{RawEntry, with_details};
use glint_model::store::AppState;
use gpui_kit::accesskit::Live;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;

/// What the view asked of its source.
#[derive(Default)]
struct Log {
    asked: Vec<(Vec<String>, String, Options)>,
    cancelled: usize,
    opened: Vec<PathBuf>,
    jumped: Vec<String>,
    dragged: Vec<Vec<PathBuf>>,
}

/// How the fake's searches fail.
#[derive(Clone)]
enum Fail {
    /// After sending what matched, as fd failing beside the index does: its end follows.
    Partway(String),
    /// Before finding anything, as the index failing does: nothing follows.
    AtOnce(String),
    /// As core going away: it ends without a word.
    Unsaid,
}

/// A source with a few drives and a corpus of names, answering at once.
struct FakeSource {
    drives: Vec<String>,
    corpus: Vec<FileEntry>,
    /// Close matches, each with the query it is one of: they are found when no name in the corpus has that.
    close: Vec<(&'static str, FileEntry)>,
    /// Who answers.
    engine: Engine,
    /// The searches answer once this is closed.
    gate: Option<async_channel::Receiver<()>>,
    keyboards: fn() -> Vec<Vec<String>>,
    open_answer: Result<Option<PathBuf>, SourceError>,
    dialog: bool,
    jump_answer: Result<bool, SourceError>,
    refuse: Option<String>,
    /// How the searches asked from now on fail, if they do.
    fail: Rc<RefCell<Option<Fail>>>,
    /// A drag out fails to start.
    drag_fails: bool,
    log: Rc<RefCell<Log>>,
}

impl FakeSource {
    fn new() -> Self {
        Self {
            drives: vec!["C:\\".into(), "D:\\".into()],
            corpus: vec![
                file(r"C:\Users\me\Documents\report.pdf", 2048),
                file(r"C:\Users\me\Documents\annual report.docx", 4096),
                folder(r"D:\Work\Reports"),
                file(r"C:\Users\me\notes.txt", 12),
            ],
            close: Vec::new(),
            engine: Engine::Index,
            gate: None,
            keyboards: Vec::new,
            open_answer: Ok(None),
            dialog: false,
            jump_answer: Ok(true),
            refuse: None,
            fail: Rc::default(),
            drag_fails: false,
            log: Rc::default(),
        }
    }

    /// For a person with an English and an Arabic keyboard.
    fn with_two_keyboards() -> Self {
        Self {
            keyboards: testing::english_and_arabic,
            ..Self::new()
        }
    }
}

impl Source for FakeSource {
    fn drives(&self) -> Fut<Vec<String>> {
        let drives = self.drives.clone();
        Box::pin(async move { drives })
    }

    fn find(
        &self,
        roots: Vec<String>,
        query: String,
        options: Options,
    ) -> Fut<Result<async_channel::Receiver<Found>, SourceError>> {
        self.log.borrow_mut().asked.push((roots, query.clone(), options));
        if let Some(refused) = self.refuse.clone() {
            return Box::pin(async move { Err(SourceError::Refused(refused)) });
        }
        let words = words_of(&query);
        let mut matching: Vec<FileEntry> = self
            .corpus
            .iter()
            .filter(|e| words.iter().all(|w| e.lower.contains(w.as_str())))
            .cloned()
            .collect();
        let as_typed = matching.len();
        if as_typed == 0 {
            let close = self.close.iter().filter(|(of, _)| *of == query);
            matching.extend(close.map(|(_, entry)| entry.clone()));
        }
        let count = matching.len();
        let (sender, receiver) = async_channel::unbounded();
        sender.try_send(Found::Started { engine: self.engine }).ok();
        let fail = self.fail.borrow().clone();
        if let Some(Fail::AtOnce(reason)) = fail {
            sender.try_send(Found::Error(reason)).ok();
            return Box::pin(async move { Ok(receiver) });
        }
        if matches!(fail, Some(Fail::Unsaid)) {
            return Box::pin(async move { Ok(receiver) });
        }
        // As core: a search that found nothing sends no results, only its end.
        if !matching.is_empty() {
            sender
                .try_send(Found::Results(Collector::new(&query).add(matching)))
                .ok();
        }
        if let Some(Fail::Partway(reason)) = fail {
            sender.try_send(Found::Error(reason)).ok();
        }
        sender
            .try_send(Found::Finished {
                count,
                elapsed: 4.0,
                limited: false,
                fuzzy: count > as_typed,
            })
            .ok();
        let gate = self.gate.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            Ok(receiver)
        })
    }

    fn cancel(&self) {
        self.log.borrow_mut().cancelled += 1;
    }

    fn keyboards(&self) -> Vec<Vec<String>> {
        (self.keyboards)()
    }

    fn open(&self, path: PathBuf) -> Fut<Result<Option<PathBuf>, SourceError>> {
        self.log.borrow_mut().opened.push(path);
        let answer = self.open_answer.clone();
        Box::pin(async move { answer })
    }

    fn over_dialog(&self) -> bool {
        self.dialog
    }

    fn jump(&self, folder: String) -> Fut<Result<bool, SourceError>> {
        self.log.borrow_mut().jumped.push(folder);
        let answer = self.jump_answer.clone();
        Box::pin(async move { answer })
    }

    fn drag(&self, _: &App, paths: Vec<PathBuf>) -> Fut<Result<DragEnd, DragError>> {
        self.log.borrow_mut().dragged.push(paths);
        let fails = self.drag_fails;
        Box::pin(async move {
            if fails {
                Err(DragError::NoWindow)
            } else {
                Ok(DragEnd::Dropped(DropEffect::Copy))
            }
        })
    }
}

fn entry(path: &str, dir: bool, size: u64) -> FileEntry {
    let name = path.rsplit('\\').next().unwrap_or(path).to_string();
    with_details(
        RawEntry {
            name: name.into(),
            path: Some(path.into()),
            dir,
            size,
            ..Default::default()
        },
        "",
    )
}

fn file(path: &str, size: u64) -> FileEntry {
    entry(path, false, size)
}

fn folder(path: &str) -> FileEntry {
    entry(path, true, 0)
}

struct Rig {
    visual: VisualTestContext,
    view: Entity<QuickSearch>,
    log: Rc<RefCell<Log>>,
    events: Rc<RefCell<Vec<QuickSearchEvent>>>,
}

fn rig(cx: &mut TestAppContext, rtl: bool, source: FakeSource) -> Rig {
    cx.update(|cx| {
        testing::init(cx);
        init(cx);
    });
    // After init, which starts every test in English.
    testing::set_rtl(rtl);
    let log = source.log.clone();
    let source = Rc::new(source);
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| QuickSearch::with_source(source, window, cx))
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &QuickSearchEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let mut rig = Rig {
        visual,
        view,
        log,
        events,
    };
    // Summoned: the box has the keyboard.
    rig.visual.update(|window, cx| {
        window.activate_window();
        rig.view.update(cx, |quick, cx| quick.shown(window, cx));
    });
    rig.settle();
    rig
}

impl Rig {
    fn settle(&mut self) {
        for _ in 0..3 {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
        }
    }

    /// Time passes (the pause before a search, the "Copied path" note) and what was waiting for it runs.
    fn wait(&mut self, ms: u64) {
        self.visual.executor().advance_clock(Duration::from_millis(ms));
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        self.settle();
    }

    /// Types and waits for the search that follows.
    fn search(&mut self, text: &str) {
        self.type_text(text);
        self.wait(150);
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.settle();
    }

    fn role(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    /// The accessible description of the element with this name.
    fn description(&mut self, label: &str) -> Option<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label(label)
                .and_then(|element| element.description().map(str::to_string))
        })
    }

    /// The names of the results, top to bottom.
    fn rows(&mut self) -> Vec<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(Role::ListBoxOption)
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
    }

    /// What has been searched for since this was last asked.
    fn asked(&self) -> Vec<String> {
        let asked = std::mem::take(&mut self.log.borrow_mut().asked);
        asked.into_iter().map(|(_, query, _)| query).collect()
    }

    fn events(&self) -> Vec<QuickSearchEvent> {
        self.events.borrow().clone()
    }

    fn value(&mut self) -> String {
        let input = self.view.read_with(&self.visual, |quick, _| quick.input.clone());
        input.read_with(&self.visual, |input, _| input.value().to_string())
    }

    fn clipboard(&mut self) -> Option<String> {
        self.visual
            .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
    }
}

#[gpui_kit::test]
fn the_window_is_a_named_group_with_a_labelled_box_a_results_list_and_the_keys_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    assert_eq!(rig.role("Glint quick search"), Some(Role::Group));
    assert_eq!(rig.role("Results"), Some(Role::ListBox));
    assert!(rig.has("Search file names on every drive"), "the box is labelled");
    // Nothing typed and no used folders: it says what to type.
    assert_eq!(
        rig.role("Type part of a name. Filters work too: ext:pdf, size:>10mb, dm:7d"),
        Some(Role::Status)
    );
    // The keys the footer shows.
    for hint in [
        "Enter: open",
        "Alt+Enter: show in Glint",
        "Ctrl+C: copy path",
        "Esc: close",
    ] {
        assert_eq!(rig.role(hint), Some(Role::Group), "{hint}");
    }
    // English reads left to right: the search icon before the results' column.
    let (lead, results) = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("quick-search-lead").bounds(),
            window.find("quick-search-results").bounds(),
        )
    });
    assert!(lead.origin.x < results.origin.x + results.size.width / 2.);
}

#[gpui_kit::test]
fn typing_searches_after_a_pause_and_lists_the_best_names_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.type_text("report");
    // The pause hasn't passed: nothing was asked yet.
    assert_eq!(rig.log.borrow().asked, Vec::<(Vec<String>, String, Options)>::new());
    rig.wait(150);
    {
        let log = rig.log.borrow();
        assert_eq!(log.asked.len(), 1);
        let (roots, query, options) = &log.asked[0];
        assert_eq!(roots, &["C:\\".to_string(), "D:\\".to_string()], "every fixed drive");
        assert_eq!(query, "report");
        assert!(!options.hidden);
        assert_eq!(options.exclude, ["node_modules", ".git"], "the settings' exclusions");
    }
    // report.pdf is the name typed, "Reports" starts with it, "annual report" has it as a word.
    assert_eq!(rig.rows(), ["report.pdf", "Reports", "annual report.docx"]);
    assert_eq!(rig.role("report.pdf"), Some(Role::ListBoxOption));
    // The footer says who answered and how many.
    assert_eq!(rig.role("index · 3 found in 4.0 ms"), Some(Role::Status));
}

#[gpui_kit::test]
fn a_query_with_nothing_found_says_so_and_a_refused_one_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("zzzz");
    assert_eq!(rig.rows(), Vec::<String>::new());
    // The fake found nothing and said "0 found"; the status line is what is shown.
    assert_eq!(rig.role("index · 0 found in 4.0 ms"), Some(Role::Status));

    let mut refusing = FakeSource::new();
    refusing.refuse = Some("Unknown size: huge".into());
    let mut rig = self::rig(cx, false, refusing);
    rig.search("size:huge");
    assert_eq!(rig.role("The search failed"), Some(Role::Alert));
    assert_eq!(
        rig.description("The search failed").as_deref(),
        Some("Unknown size: huge")
    );
}

#[gpui_kit::test]
fn a_name_is_found_with_the_arabic_keyboard_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::with_two_keyboards());
    // The keys of "report", and then of " pdf". What was typed is looked for first.
    rig.search("قثحخقف");
    assert_eq!(rig.asked(), ["قثحخقف", "report"]);
    assert_eq!(rig.rows(), ["report.pdf", "Reports", "annual report.docx"]);
    assert_eq!(rig.role("Read as “report”"), Some(Role::Status));
    assert_eq!(rig.role("index · 3 found in 4.0 ms"), Some(Role::Status));
    // Its letters are the ones marked in the names.
    assert_eq!(rig.view.read_with(&rig.visual, |quick, _| quick.words()), ["report"]);
    rig.search(" حيب");
    assert_eq!(rig.asked(), ["قثحخقف حيب", "report pdf"]);
    assert_eq!(rig.rows(), ["report.pdf"]);
    assert_eq!(rig.role("Read as “report pdf”"), Some(Role::Status));
}

#[gpui_kit::test]
fn how_a_text_was_read_is_said_only_over_what_was_found_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let source = FakeSource::with_two_keyboards();
    let fail = source.fail.clone();
    let mut rig = rig(cx, false, source);
    let line = "Read as “report”";
    // Finds "report" by its Arabic keys, and leaves them selected to type over.
    let read = |rig: &mut Rig| {
        rig.press("ctrl-a");
        rig.search("قثحخقف");
        assert_eq!(rig.role(line), Some(Role::Status));
        rig.asked();
        rig.press("ctrl-a");
    };
    // The next text finds something as it is.
    read(&mut rig);
    rig.search("notes");
    assert_eq!(rig.asked(), ["notes"]);
    assert_eq!(rig.rows(), ["notes.txt"]);
    assert!(!rig.has(line));
    // It finds nothing, and neither does its other reading.
    read(&mut rig);
    rig.search("سسس");
    assert_eq!(rig.asked(), ["سسس", "sss"]);
    assert_eq!(rig.rows(), Vec::<String>::new());
    assert_eq!(rig.role("index · 0 found in 4.0 ms"), Some(Role::Status));
    assert!(!rig.has(line) && !rig.has("Read as “sss”"));
    // The box is emptied.
    read(&mut rig);
    rig.press("backspace");
    assert!(!rig.has(line));
    // The search fails, which it says, and nothing else is looked for.
    read(&mut rig);
    *fail.borrow_mut() = Some(Fail::AtOnce("The index stopped answering".into()));
    rig.search("سسس");
    assert_eq!(rig.asked(), ["سسس"]);
    assert_eq!(rig.role("The search failed"), Some(Role::Alert));
    assert!(!rig.has(line));
}

#[gpui_kit::test]
fn of_two_readings_the_one_that_fits_better_is_listed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::with_two_keyboards();
    let names = [
        "libtommath.dll",
        "light.jpg",
        "hibernate.txt",
        "high tide.jpg",
        "highway.jpg",
        "my ghost.png",
    ];
    source.corpus = names.map(|name| file(&format!(r"C:\Pictures\{name}"), 1)).to_vec();
    source.close = vec![("bost", file(r"C:\Pictures\boot.png", 1))];
    let mut rig = rig(cx, false, source);
    // The Arabic لا is one key, B, or two, G and H. One name is "light", and "libt" only starts one. As many as two
    // start with "high", and one with "hib". None has "bost" in it, though one is close.
    for (typed, readings, rows) in [
        ("مهلاف", ["libt", "light"], ["light.jpg"].as_slice()),
        ("اهلا", ["hib", "high"], &["highway.jpg", "high tide.jpg"]),
        ("لاخسف", ["bost", "ghost"], &["my ghost.png"]),
    ] {
        rig.press("ctrl-a");
        rig.search(typed);
        assert_eq!(rig.asked(), [typed, readings[0], readings[1]]);
        assert_eq!(rig.rows(), rows);
        assert_eq!(rig.role(&format!("Read as “{}”", readings[1])), Some(Role::Status));
    }
}

#[gpui_kit::test]
fn a_window_that_is_put_away_looks_for_no_other_reading(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::with_two_keyboards();
    let (closing, gate) = async_channel::bounded(1);
    source.gate = Some(gate);
    let mut rig = rig(cx, false, source);
    rig.search("قثحخقف");
    assert!(rig.has("Searching…"));
    rig.press("escape");
    // The search for what was typed ends now.
    drop(closing);
    rig.settle();
    assert_eq!(rig.asked(), ["قثحخقف"]);
    assert_eq!(rig.role("index · 0 found in 4.0 ms"), Some(Role::Status));
}

#[gpui_kit::test]
fn fd_looks_for_what_was_typed_and_nothing_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::with_two_keyboards();
    source.engine = Engine::Fd;
    let mut rig = rig(cx, false, source);
    rig.search("قثحخقف");
    assert_eq!(rig.asked(), ["قثحخقف"]);
    assert_eq!(rig.role("fd · 0 found in 4.0 ms"), Some(Role::Status));
}

#[gpui_kit::test]
fn a_search_that_fails_partway_says_so_under_what_it_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let source = FakeSource::new();
    let fail = source.fail.clone();
    *fail.borrow_mut() = Some(Fail::Partway("fd couldn't start".into()));
    let mut rig = rig(cx, false, source);
    rig.search("report");
    // What it found before failing stays listed, and the footer says it failed, not how many were found.
    assert_eq!(rig.rows(), ["report.pdf", "Reports", "annual report.docx"]);
    assert_eq!(rig.role("The search failed partway"), Some(Role::Alert));
    assert_eq!(
        rig.description("The search failed partway").as_deref(),
        Some("fd couldn't start")
    );
    assert!(
        !rig.has("index · 3 found in 4.0 ms"),
        "the end that followed doesn't cover the failure"
    );
    assert!(!rig.has("The search failed"), "the list isn't empty");

    // The next search that doesn't fail says how it went.
    *fail.borrow_mut() = None;
    rig.search(" pdf");
    assert_eq!(rig.rows(), ["report.pdf"]);
    assert_eq!(rig.role("index · 1 found in 4.0 ms"), Some(Role::Status));
    assert!(!rig.has("The search failed partway"));
}

#[gpui_kit::test]
fn a_search_that_fails_before_finding_anything_lists_nothing_of_the_last_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let source = FakeSource::new();
    let fail = source.fail.clone();
    let mut rig = rig(cx, false, source);
    rig.search("report");
    assert_eq!(rig.rows().len(), 3);
    *fail.borrow_mut() = Some(Fail::AtOnce("The index stopped answering".into()));
    rig.search(" pdf");
    assert_eq!(
        rig.rows(),
        Vec::<String>::new(),
        "the last search's results aren't this one's"
    );
    assert_eq!(rig.role("The search failed"), Some(Role::Alert));
    assert_eq!(
        rig.description("The search failed").as_deref(),
        Some("The index stopped answering")
    );
}

#[gpui_kit::test]
fn a_search_that_ends_without_a_word_lists_nothing_of_the_last_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let source = FakeSource::new();
    let fail = source.fail.clone();
    let mut rig = rig(cx, false, source);
    rig.search("report");
    fail.replace(Some(Fail::Unsaid));
    rig.press("ctrl-a");
    rig.search("notes");
    assert_eq!(rig.rows(), Vec::<String>::new());
    assert!(rig.has("Nothing found"));
}

#[gpui_kit::test]
fn a_search_that_finds_nothing_lists_nothing_of_the_last_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    assert_eq!(rig.rows().len(), 3);
    rig.search("zzz");
    assert_eq!(rig.rows(), Vec::<String>::new());
    assert_eq!(rig.role("index · 0 found in 4.0 ms"), Some(Role::Status));
}

#[gpui_kit::test]
fn clearing_the_box_ends_the_search_and_clears_the_results(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    assert_eq!(rig.rows().len(), 3);
    rig.press("ctrl-a");
    rig.press("backspace");
    assert_eq!(rig.value(), "");
    assert_eq!(rig.log.borrow().cancelled, 1, "the search in flight was ended");
    assert_eq!(rig.rows(), Vec::<String>::new());
    assert!(rig.has("Type part of a name. Filters work too: ext:pdf, size:>10mb, dm:7d"));
}

#[gpui_kit::test]
fn a_newer_query_replaces_an_older_one_that_was_still_waiting(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.type_text("rep");
    rig.wait(60);
    rig.type_text("o");
    rig.wait(60);
    assert!(rig.log.borrow().asked.is_empty(), "each key restarts the pause");
    rig.wait(100);
    let log = rig.log.borrow();
    assert_eq!(log.asked.len(), 1);
    assert_eq!(log.asked[0].1, "repo");
}

#[gpui_kit::test]
fn the_arrows_move_the_highlight_and_stop_at_the_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    let selected = |rig: &mut Rig| -> Option<usize> { rig.view.read_with(&rig.visual, |q, _| Some(q.active_row())) };
    assert_eq!(selected(&mut rig), Some(0));
    rig.press("down");
    rig.press("down");
    rig.press("down");
    assert_eq!(selected(&mut rig), Some(2), "Down stops at the last result");
    let told = testing::by_id(&mut rig.visual, ("quick-search-row", 2_usize));
    assert_eq!((told.selected(), told.live()), (Some(true), Some(Live::Polite)));
    rig.press("up");
    assert_eq!(selected(&mut rig), Some(1));
    rig.press("up");
    rig.press("up");
    assert_eq!(selected(&mut rig), Some(0), "Up stops at the first");
    // The keyboard stayed in the box all along.
    assert_eq!(rig.value(), "report");
}

#[gpui_kit::test]
fn enter_opens_a_file_with_its_app_and_puts_the_window_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.press("enter");
    assert_eq!(
        rig.log.borrow().opened,
        [PathBuf::from(r"C:\Users\me\Documents\report.pdf")]
    );
    assert_eq!(rig.events(), [QuickSearchEvent::Hide]);
}

/// The results of the text typed before are still listed then. Enter waits for those of the present one.
#[gpui_kit::test]
fn enter_right_after_typing_opens_what_was_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.press("ctrl-a");
    rig.type_text("notes");
    rig.press("enter");
    assert_eq!(rig.log.borrow().opened, Vec::<PathBuf>::new());
    rig.wait(150);
    assert_eq!(rig.log.borrow().opened, [PathBuf::from(r"C:\Users\me\notes.txt")]);
    assert_eq!(rig.events(), [QuickSearchEvent::Hide]);
}

/// Emptying the box takes the results away, so the same text typed again is not answered yet either.
#[gpui_kit::test]
fn enter_right_after_typing_the_same_text_again_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("notes");
    rig.press("ctrl-a");
    rig.press("backspace");
    rig.type_text("notes");
    rig.press("enter");
    rig.wait(150);
    assert_eq!(rig.log.borrow().opened, [PathBuf::from(r"C:\Users\me\notes.txt")]);
}

/// A close match, or a name for another reading of the keys, may not be what was meant: it is shown first.
#[gpui_kit::test]
fn enter_before_the_answer_opens_no_guess_unseen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::with_two_keyboards();
    let setup = r"C:\x\setup.exe";
    source.close = vec![("setpu", file(setup, 1))];
    let mut rig = rig(cx, false, source);
    for typed in ["setpu", "ىخفثس"] {
        rig.press("ctrl-a");
        rig.type_text(typed);
        rig.press("enter");
        rig.wait(150);
        assert_eq!(rig.rows().len(), 1, "{typed}");
        assert_eq!(rig.log.borrow().opened, Vec::<PathBuf>::new(), "{typed}");
    }
    rig.press("enter");
    assert_eq!(rig.log.borrow().opened, [PathBuf::from(r"C:\Users\me\notes.txt")]);
}

/// What fd comes to first needn't be the best: it is shown, and Enter opens it from then on.
#[gpui_kit::test]
fn enter_before_fd_has_answered_opens_nothing_unseen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.engine = Engine::Fd;
    let mut rig = rig(cx, false, source);
    rig.search("report");
    rig.press("ctrl-a");
    rig.type_text("notes");
    rig.press("enter");
    rig.wait(150);
    assert_eq!(rig.rows().len(), 1);
    assert_eq!(rig.log.borrow().opened, Vec::<PathBuf>::new());
    rig.press("enter");
    assert_eq!(rig.log.borrow().opened, [PathBuf::from(r"C:\Users\me\notes.txt")]);
}

#[gpui_kit::test]
fn a_shortcut_to_a_folder_opens_that_folder_in_glint_and_a_failure_shows_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.open_answer = Ok(Some(r"D:\Work".into()));
    let mut rig = rig(cx, false, source);
    rig.search("report");
    rig.press("enter");
    assert_eq!(
        rig.events().last(),
        Some(&QuickSearchEvent::Reveal {
            path: r"D:\Work".into(),
            dir: true
        })
    );

    let mut source = FakeSource::new();
    source.open_answer = Err(SourceError::Refused("It isn't there anymore.".into()));
    let mut rig = self::rig(cx, false, source);
    rig.search("report");
    rig.press("enter");
    assert_eq!(
        rig.events().last(),
        Some(&QuickSearchEvent::Reveal {
            path: r"C:\Users\me\Documents\report.pdf".into(),
            dir: false
        })
    );
}

#[gpui_kit::test]
fn a_result_whose_name_is_not_valid_unicode_is_opened_and_shown_at_its_exact_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let odd = path_with_unit(r"C:\Users\me\odd", 0xD800, ".txt");
    let odd_folder = path_with_unit(r"D:\Work\odd", 0xDC00, "");
    let mut source = FakeSource::new();
    source.corpus = vec![with_details(
        RawEntry {
            name: odd.file_name().unwrap_or_default().to_os_string(),
            path: Some(odd.clone()),
            ..Default::default()
        },
        "",
    )];
    // A shortcut to a folder that isn't valid Unicode either.
    source.open_answer = Ok(Some(odd_folder.clone()));
    let mut rig = rig(cx, false, source);
    rig.search("odd");
    rig.press("alt-enter");
    assert_eq!(
        rig.events(),
        [QuickSearchEvent::Reveal {
            path: odd.clone(),
            dir: false
        }]
    );
    rig.press("enter");
    assert_eq!(rig.log.borrow().opened, [odd]);
    assert_eq!(
        rig.events().last(),
        Some(&QuickSearchEvent::Reveal {
            path: odd_folder,
            dir: true
        })
    );
}

#[gpui_kit::test]
fn a_used_folder_whose_name_is_not_valid_unicode_opens_at_its_exact_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    let odd = path_with_unit(r"D:\Work\odd", 0xD800, "");
    let mut saved = AppState::default();
    saved.visits.insert(
        Location::from_path(odd.clone()).map_key().into_owned(),
        Visit {
            count: 3,
            last: glint_model::format::now_ms(),
        },
    );
    rig.visual.update(|window, cx| {
        persistence::init_with(cx, saved);
        rig.view.update(cx, |quick, cx| quick.shown(window, cx));
    });
    rig.settle();
    assert_eq!(rig.rows(), ["odd\u{FFFD}"]);
    rig.press("enter");
    assert_eq!(rig.events(), [QuickSearchEvent::Reveal { path: odd, dir: true }]);
}

#[gpui_kit::test]
fn alt_enter_and_enter_on_a_folder_show_it_in_glint(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.press("alt-enter");
    assert_eq!(
        rig.events(),
        [QuickSearchEvent::Reveal {
            path: r"C:\Users\me\Documents\report.pdf".into(),
            dir: false
        }]
    );
    assert!(rig.log.borrow().opened.is_empty(), "Alt+Enter doesn't open the file");
    // A folder opens in Glint on Enter.
    rig.press("down");
    rig.press("enter");
    assert_eq!(
        rig.events().last(),
        Some(&QuickSearchEvent::Reveal {
            path: r"D:\Work\Reports".into(),
            dir: true
        })
    );
}

#[gpui_kit::test]
fn summoned_over_a_file_dialog_a_folder_goes_to_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.dialog = true;
    let mut rig = rig(cx, false, source);
    // The footer says what Enter does with a folder now.
    assert!(rig.has("Search file names on every drive"));
    rig.search("reports");
    rig.press("enter");
    assert_eq!(rig.log.borrow().jumped, [r"D:\Work\Reports"]);
    assert_eq!(
        rig.events(),
        [QuickSearchEvent::Hide],
        "the dialog took it: nothing opens in Glint"
    );

    // The dialog has gone, or didn't take the folder: the folder opens in Glint instead.
    for answer in [Ok(false), Err(SourceError::Refused("the dialog is busy".into()))] {
        let mut source = FakeSource::new();
        source.dialog = true;
        source.jump_answer = answer.clone();
        let mut rig = self::rig(cx, false, source);
        rig.search("reports");
        rig.press("enter");
        assert_eq!(rig.log.borrow().jumped, [r"D:\Work\Reports"]);
        assert_eq!(
            rig.events(),
            [QuickSearchEvent::Reveal {
                path: r"D:\Work\Reports".into(),
                dir: true
            }],
            "{answer:?}"
        );
    }
    // Alt+Enter always means Glint, dialog or not.
    let mut source = FakeSource::new();
    source.dialog = true;
    let mut rig = self::rig(cx, false, source);
    rig.search("reports");
    rig.press("alt-enter");
    assert_eq!(rig.log.borrow().jumped, Vec::<String>::new());
}

#[gpui_kit::test]
fn escape_puts_the_window_away_and_so_does_losing_the_foreground(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.press("escape");
    assert_eq!(rig.events(), [QuickSearchEvent::Hide]);

    // Another window taking the foreground: the window was active, now it isn't.
    let mut rig = self::rig(cx, false, FakeSource::new());
    assert!(
        rig.view.read_with(&rig.visual, |quick, _| quick.was_active),
        "it was the active window"
    );
    rig.visual.deactivate_window();
    rig.settle();
    assert_eq!(rig.events(), [QuickSearchEvent::Hide]);
    assert!(!rig.view.read_with(&rig.visual, |quick, _| quick.was_active));
}

#[gpui_kit::test]
fn before_anything_is_typed_the_folders_used_most_are_offered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    let mut saved = AppState::default();
    let last = glint_model::format::now_ms();
    for (path, count) in [(r"D:\Work", 3), (r"C:\Users\me\Projects", 9)] {
        saved.visits.insert(path.to_string(), Visit { count, last });
    }
    // The visits are read each time the window is summoned.
    rig.visual.update(|window, cx| {
        persistence::init_with(cx, saved);
        rig.view.update(cx, |quick, cx| quick.shown(window, cx));
    });
    rig.settle();
    assert!(rig.has("Folders you use most"));
    assert_eq!(rig.rows(), ["Projects", "Work"]);
    assert_eq!(rig.role("Projects"), Some(Role::ListBoxOption));
    // Enter opens the highlighted folder in Glint.
    rig.press("down");
    rig.press("enter");
    assert_eq!(
        rig.events(),
        [QuickSearchEvent::Reveal {
            path: r"D:\Work".into(),
            dir: true
        }]
    );
    // Typing replaces them with results, and the heading goes.
    rig.search("notes");
    assert_eq!(rig.rows(), ["notes.txt"]);
    assert!(!rig.has("Folders you use most"));
}

#[gpui_kit::test]
fn plain_words_offer_filters_that_tab_or_a_click_takes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.type_text("invoice pdfs");
    let chips = glint_model::plain::plain_query("invoice pdfs")
        .map(|p| crate::i18n::list(&p.chips))
        .unwrap_or_default();
    assert_ne!(chips, "");
    assert_eq!(rig.role(&format!("Use these filters: {chips}")), Some(Role::Button));
    rig.press("tab");
    assert_eq!(rig.value(), "invoice ext:pdf");
    // Taken: the filters are what is searched now, and nothing more is offered.
    rig.wait(150);
    assert_eq!(
        rig.log.borrow().asked.last().map(|a| a.1.clone()),
        Some("invoice ext:pdf".to_string())
    );
    assert!(!rig.has(&format!("Use these filters: {chips}")));
}

#[gpui_kit::test]
fn ctrl_c_copies_the_highlighted_path_unless_the_box_has_a_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.press("ctrl-c");
    assert_eq!(rig.clipboard().as_deref(), Some(r"C:\Users\me\Documents\report.pdf"));
    assert_eq!(rig.role("Copied path"), Some(Role::Status));
    // The note goes after a moment.
    rig.wait(1500);
    assert!(!rig.has("Copied path"));

    // With the typed text selected, Ctrl+C copies that, as a text box does.
    rig.press("ctrl-a");
    rig.press("ctrl-c");
    assert_eq!(rig.clipboard().as_deref(), Some("report"));
    assert!(!rig.has("Copied path"));
}

#[gpui_kit::test]
fn ctrl_c_with_the_clipboard_held_copies_nothing_and_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    let _held = testing::held_clipboard(&mut rig.visual, "before");
    rig.press("ctrl-c");
    assert_eq!(rig.clipboard().as_deref(), Some("before"));
    assert!(!rig.has("Copied path"));
    assert!(testing::take_down_not_copied(&mut rig.visual));
}

#[gpui_kit::test]
fn a_click_opens_a_result_and_an_alt_click_shows_it_in_glint(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("quick-search-row", 2usize), cx);
    });
    rig.settle();
    assert_eq!(
        rig.log.borrow().opened,
        [PathBuf::from(r"C:\Users\me\Documents\annual report.docx")]
    );
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(
            ("quick-search-row", 0usize),
            Modifiers {
                alt: true,
                ..Default::default()
            },
            cx,
        );
    });
    rig.settle();
    assert_eq!(
        rig.events().last(),
        Some(&QuickSearchEvent::Reveal {
            path: r"C:\Users\me\Documents\report.pdf".into(),
            dir: false
        })
    );
}

#[gpui_kit::test]
fn hovering_a_result_highlights_it_and_dragging_one_out_starts_a_drag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover(("quick-search-row", 1usize), cx);
    });
    rig.settle();
    assert_eq!(rig.view.read_with(&rig.visual, |q, _| q.active_row()), 1);
    // Pressed on the first result and moved well past the threshold.
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.drag_to(("quick-search-row", 0usize), ("quick-search-row", 2usize), cx);
    });
    rig.settle();
    assert_eq!(
        rig.log.borrow().dragged,
        [vec![PathBuf::from(r"C:\Users\me\Documents\report.pdf")]]
    );
    // A press and release in place is a click, not a drag.
    assert_eq!(rig.log.borrow().dragged.len(), 1);
}

#[gpui_kit::test]
fn a_drag_out_that_fails_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.drag_fails = true;
    let mut rig = rig(cx, false, source);
    rig.search("report");
    let notices = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    assert_eq!(notices(&mut rig.visual), 0);
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.drag_to(("quick-search-row", 0usize), ("quick-search-row", 2usize), cx);
    });
    rig.settle();
    assert_eq!(rig.log.borrow().dragged.len(), 1);
    assert_eq!(notices(&mut rig.visual), 1);
}

#[gpui_kit::test]
fn arabic_names_are_found_marked_and_named_as_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.corpus = vec![
        file("C:\\مستندات\\تقرير الربع 1.pdf", 5000),
        folder("D:\\عمل\\تقارير"),
        file(r"C:\Users\me\Documents\report.pdf", 1),
    ];
    let mut rig = rig(cx, true, source);
    rig.search("تقرير");
    // The names are exposed as they are, without the layout-only isolates.
    assert_eq!(rig.rows(), ["تقرير الربع 1.pdf"]);
    assert_eq!(rig.role("تقرير الربع 1.pdf"), Some(Role::ListBoxOption));
    // The window mirrors: the search icon is at the start edge, which is the right in Arabic.
    let (lead, input) = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("quick-search-lead").bounds(),
            window.find("quick-search-results").bounds(),
        )
    });
    assert!(lead.origin.x > input.origin.x, "the icon is on the right in Arabic");
    // Enter on the Arabic file opens it by its path.
    rig.press("enter");
    assert_eq!(
        rig.log.borrow().opened,
        [PathBuf::from("C:\\مستندات\\تقرير الربع 1.pdf")]
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn summoned_over_a_file_dialog_the_footer_says_what_enter_does_with_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut over_dialog = FakeSource::new();
    over_dialog.dialog = true;
    let mut rig = rig(cx, false, over_dialog);
    assert!(rig.has("Enter: open (a folder: in the dialog)"));
    assert!(!rig.has("Enter: open"));
}

#[gpui_kit::test]
fn summoning_again_selects_the_last_query_to_type_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, FakeSource::new());
    rig.search("report");
    assert_eq!(rig.rows().len(), 3);
    // Put away and brought up again: the results are still there, the text is selected.
    rig.visual
        .update(|window, cx| rig.view.update(cx, |quick, cx| quick.shown(window, cx)));
    rig.settle();
    assert_eq!(rig.rows().len(), 3);
    rig.search("notes");
    assert_eq!(rig.value(), "notes", "typing replaced the selected query");
    assert_eq!(rig.rows(), ["notes.txt"]);
}

/// It said what it had found the last time, hours later too.
#[gpui_kit::test]
fn summoning_again_looks_the_last_query_up_again_where_the_index_answers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (engine, asked, rows) in [
        (Engine::Index, ["notes"].as_slice(), ["notes.pdf"]),
        // fd would read every drive for it.
        (Engine::Fd, &[], ["notes.txt"]),
    ] {
        let source = |corpus| FakeSource {
            corpus,
            engine,
            ..FakeSource::new()
        };
        let mut rig = rig(cx, false, source(vec![file(r"C:\notes.txt", 12)]));
        rig.search("notes");
        assert_eq!(rig.rows(), ["notes.txt"]);
        rig.press("escape");
        rig.visual.deactivate_window();
        // While it is away, one file goes and another comes.
        let later = source(vec![file(r"C:\notes.pdf", 12)]);
        rig.log = later.log.clone();
        rig.visual.update(|window, cx| {
            rig.view.update(cx, |quick, cx| {
                quick.source = Rc::new(later);
                quick.shown(window, cx);
            });
            window.activate_window();
        });
        rig.settle();
        assert_eq!(
            rig.rows(),
            ["notes.txt"],
            "what it showed stays until there is an answer"
        );
        rig.wait(150);
        assert_eq!(rig.asked(), asked);
        assert_eq!(rig.rows(), rows);
        assert_eq!(rig.value(), "notes");
    }
}

#[gpui_kit::test]
fn a_long_list_draws_only_the_rows_in_view_and_the_arrows_scroll_to_the_highlight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut source = FakeSource::new();
    source.corpus = (0..150)
        .map(|n| file(&format!(r"C:\many\note-{n:03}.txt"), 10))
        .collect();
    let mut rig = rig(cx, false, source);
    rig.search("note");
    // At most the best hundred are kept, and far fewer than that are drawn.
    let drawn = rig.rows();
    assert!(!drawn.is_empty() && drawn.len() < 30, "{} rows drawn", drawn.len());
    assert_eq!(drawn[0], "note-000.txt");
    for _ in 0..60 {
        rig.press("down");
    }
    assert!(
        rig.rows().contains(&"note-060.txt".to_string()),
        "the list scrolled to the highlight"
    );
    assert!(!rig.rows().contains(&"note-000.txt".to_string()));
    let total = rig.view.read_with(&rig.visual, |quick, _| quick.found.len());
    assert_eq!(total, 100);
    // Summoned again, it searches again and highlights the first row, which Enter opens: that one is in view.
    rig.press("escape");
    rig.visual.deactivate_window();
    rig.visual.update(|window, cx| {
        rig.view.update(cx, |quick, cx| quick.shown(window, cx));
        window.activate_window();
    });
    rig.wait(150);
    assert_eq!(rig.view.read_with(&rig.visual, |quick, _| quick.active_row()), 0);
    assert_eq!(rig.rows()[0], "note-000.txt");
}

#[test]
fn a_search_follows_the_keys_once_the_index_has_answered() {
    use std::time::Duration;
    // Files walked: the typing rests first, whatever was typed.
    assert_eq!(pause_for("report", false), DEBOUNCE);
    assert_eq!(pause_for("r", false), DEBOUNCE);
    // The index: the first letters wait (their results would be thrown away), the rest don't.
    assert_eq!(pause_for("r", true), Duration::from_millis(100));
    assert_eq!(pause_for("re", true), Duration::from_millis(60));
    assert_eq!(pause_for("rep", true), Duration::from_millis(20));
    // Counted in letters, not bytes.
    assert_eq!(pause_for("تق", true), Duration::from_millis(60));
}
