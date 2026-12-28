//! Headless tests of searching inside files as part of a search: a fake disk behind the same `Source` the app uses,
//! and the test saying what core's content search says (`Explorer::inside_heard`), when it says it.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::{Location, Moves};
use gpui_kit::{AppContext as _, Entity, Task, TestAppContext};
use std::path::Path;
use std::time::Duration;

struct Rig {
    explorer: Entity<Explorer>,
    disk: FakeDisk,
}

/// `C:\proj` with a few files, one of them named like what the tests look for.
fn rig(cx: &mut TestAppContext) -> Rig {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "proj")]);
    disk.folder(
        "C:\\proj",
        vec![
            folder("C:\\proj", "src"),
            file("C:\\proj", "needle-notes.txt", 10, 1),
            file("C:\\proj", "readme.md", 20, 2),
            file("C:\\proj", "report.pdf", 30, 3),
        ],
    );
    disk.folder(
        "C:\\proj\\src",
        vec![
            file("C:\\proj\\src", "main.rs", 40, 4),
            file("C:\\proj\\src", "lib.rs", 50, 5),
        ],
    );
    // The tests say what the content search finds.
    disk.live_inside();
    let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
    Rig { explorer, disk }
}

impl ExplorerRig for Rig {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoAsserts for Rig {}

impl Rig {
    /// Searches the active tab; the names are in when this returns, the contents still being searched.
    fn find(&self, cx: &mut TestAppContext, query: &str, wider: &Wider) {
        let task = self.start(cx, query, wider);
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
    }

    /// Starts a search and lets what is ready happen, without waiting for the names.
    fn start(&self, cx: &mut TestAppContext, query: &str, wider: &Wider) -> Task<()> {
        // As the app does it: the words are in the box (where they filter what is shown by name), then Enter.
        let task = self.explorer.update(cx, |e, cx| {
            e.set_filter(query, None, cx);
            e.run_find(query, wider, cx)
        });
        cx.run_until_parked();
        task
    }

    /// The id core's content search was started with, last.
    fn inside_id(&self) -> String {
        self.disk
            .inside_searches()
            .last()
            .map(|request| request.id.clone())
            .expect("a search inside files was started")
    }

    /// What the content search says, applied.
    fn say(&self, cx: &mut TestAppContext, said: glint_core::TextSaid) {
        let event = inside_event(&self.inside_id(), said);
        self.explorer.update(cx, |e, cx| e.inside_heard(&event, cx));
        for _ in 0..4 {
            cx.run_until_parked();
        }
        assert!(self.explorer.read_with(cx, |e, _| e.inside_idle()));
    }

    fn run_of(&self, cx: &TestAppContext) -> FindRun {
        self.explorer
            .read_with(cx, |e, _| e.active_tab().and_then(|t| t.find.clone()))
            .expect("a search is shown")
    }

    /// The list's lines, as words: a header as "# name", a row by its name, a line under a row as " n: text" (or " +n"
    /// for the count of the ones not shown).
    fn lines(&self, cx: &TestAppContext) -> Vec<String> {
        self.explorer.read_with(cx, |e, _| {
            let rows = &e.active_tab().expect("a tab").rows;
            (0..rows.line_count())
                .map(|line| match rows.line(line) {
                    Line::Row(i) => rows.get(i).map(|entry| entry.name.clone()).unwrap_or_default(),
                    Line::Header(_, header) => format!("# {} ({})", header.label, header.count),
                    Line::Hit(at) if at.more > 0 => format!("  +{}", at.more),
                    Line::Hit(at) => match rows.hit(at) {
                        Some((_, hit)) => format!(
                            "  {}: {}",
                            hit.line.unwrap_or(0),
                            hit.parts.iter().map(|p| p.text.as_str()).collect::<String>()
                        ),
                        None => "  ?".to_string(),
                    },
                    Line::Blank => String::new(),
                })
                .collect()
        })
    }
}

#[gpui_kit::test]
fn a_search_looks_inside_the_files_too_and_lists_them_with_their_lines(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    // The name search is done; ripgrep was asked for the same word in the same folder, and still runs.
    let asked = r.disk.inside_searches();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0].query.as_str(), asked[0].path.as_str()),
        ("needle", "C:\\proj")
    );
    assert!(asked[0].text && asked[0].documents.is_empty(), "Documents is off");
    let run = r.run_of(cx);
    assert!(!run.running && run.inside.running);
    assert_eq!(r.lines(cx), ["needle-notes.txt"]);

    // Two files hold it: one four times, and the one the name search listed, once.
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\proj\\src\\main.rs", "    let needle = 1;\n", 3, 8, 14),
            inside_match("C:\\proj\\src\\main.rs", "needle();\n", 9, 0, 6),
            inside_match("C:\\proj\\src\\main.rs", "// needle\n", 12, 3, 9),
            inside_match("C:\\proj\\src\\main.rs", "end of needle\n", 20, 7, 13),
            inside_match("C:\\proj\\needle-notes.txt", "a needle in here\n", 1, 2, 8),
        ]),
    );
    assert_eq!(
        r.lines(cx),
        [
            "# Names (1)",
            "needle-notes.txt",
            "  1: a needle in here",
            "# Inside files (1)",
            "main.rs",
            "  3: let needle = 1;",
            "  9: needle();",
            "  12: // needle",
            "  +1",
        ]
    );
    let run = r.run_of(cx);
    assert_eq!((run.inside.matches, run.inside.files()), (5, 2));
    assert_eq!(
        run.entries.len(),
        2,
        "the file found by its contents is a result like any other"
    );
    assert!(run.inside.only.contains("C:\\proj\\src\\main.rs") && run.inside.only.len() == 1);
    assert!(run.inside.running);

    r.say(cx, glint_core::TextSaid::Finished);
    let run = r.run_of(cx);
    assert!(!run.inside.running && run.inside.error.is_none() && !run.inside.limited);
}

/// The search isn't run again for a new name, of the file or of a folder above it.
#[gpui_kit::test]
fn a_renamed_file_keeps_its_lines(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    let main = "C:\\proj\\src\\main.rs";
    let lines = (1..=5).map(|line| inside_match(main, "needle\n", line, 0, 6));
    r.say(cx, glint_core::TextSaid::Matches(lines.collect()));
    r.say(cx, glint_core::TextSaid::Finished);
    r.run(cx, |e, cx| e.expand_hits(e.active_tab_id(), main, cx));
    let shown = r.lines(cx);
    assert!(
        shown.contains(&"main.rs".into()) && shown.contains(&"  5: needle".into()),
        "{shown:?}"
    );
    let named = |name: &str| {
        shown
            .iter()
            .map(|line| line.replace("main.rs", name))
            .collect::<Vec<_>>()
    };

    r.run(cx, |e, cx| e.begin_rename(Some(Path::new(main)), cx));
    assert!(r.task(cx, |e, cx| e.commit_rename("start.rs", cx)));
    assert_eq!(r.lines(cx), named("start.rs"));
    assert_eq!(r.selected(cx), ["start.rs"]);
    let moves = Moves::from_iter([("C:\\proj\\src", "C:\\proj\\old")]);
    r.run(cx, |e, cx| e.take_along(&moves, cx));
    assert_eq!(r.lines(cx), named("start.rs"));
}

/// Each batch changes the search's hit map in place: the map is not copied whole for every batch, which made a big
/// search's cost grow with the square of what it found.
#[gpui_kit::test]
fn a_batch_changes_the_hits_in_place_rather_than_copying_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\src\\main.rs", "one needle\n", 1, 0, 6)]),
    );
    let first = std::sync::Arc::as_ptr(&r.run_of(cx).inside.hits);
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\src\\lib.rs", "two needle\n", 1, 0, 6)]),
    );
    let second = r.run_of(cx).inside.hits;
    assert_eq!(
        first,
        std::sync::Arc::as_ptr(&second),
        "the same map was changed, not a copy of it"
    );
    assert_eq!(second.len(), 2, "both batches are in it");
}

/// `n` files named with the numbers from `from`, the last first, each with a line that matches.
fn numbered(from: usize, n: usize) -> glint_core::TextSaid {
    glint_core::TextSaid::Matches(
        (from..from + n)
            .rev()
            .map(|i| inside_match(&format!("C:\\proj\\many\\f{i:05}.txt"), "needle\n", 1, 0, 6))
            .collect(),
    )
}

/// More files than are put in order on the spot: the list keeps its order at every batch, and what is found while its
/// rows are being made waits for them. Their lines are then added to the one map, which the rows being made hold too:
/// taken in at once, they were added to a copy of it.
#[gpui_kit::test(iterations = 10)]
fn a_long_list_stays_in_order_while_more_is_found_inside_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(cx, numbered(0, 6_000));
    let map = std::sync::Arc::as_ptr(&r.run_of(cx).inside.hits);
    let drawn = rows_drawn(&r.explorer, cx);
    let hear = |cx: &mut TestAppContext, said| {
        let event = inside_event(&r.inside_id(), said);
        r.explorer.update(cx, |e, cx| e.inside_heard(&event, cx));
    };
    let found = |cx: &TestAppContext| r.run_of(cx).entries.len();
    let listed = |cx: &TestAppContext| r.read(cx, |e| e.active_tab().map_or(0, |tab| tab.rows.len()));
    hear(cx, numbered(6_000, 6_000));
    // One task at a time: the search has this batch, whose rows can't be in order yet, as the next one comes.
    while found(cx) < 12_001 {
        assert!(cx.executor().tick(), "the batch is taken in");
    }
    hear(cx, numbered(12_000, 6_000));
    let mut steps = Vec::new();
    while cx.executor().tick() {
        let now = (found(cx), listed(cx));
        if steps.last() != Some(&now) {
            steps.push(now);
        }
    }
    assert_eq!(
        steps,
        [(12_001, 6_001), (12_001, 12_001), (18_001, 12_001), (18_001, 18_001)],
        "what is found, and what of it the list shows"
    );
    // The file found by its name is first, then the others in their own order.
    assert!(drawn.borrow().iter().all(|names| names[1..].is_sorted()));
    let hits = r.run_of(cx).inside.hits;
    assert_eq!(hits.len(), 18_000);
    assert_eq!(
        map,
        std::sync::Arc::as_ptr(&hits),
        "no batch copied what was found before it"
    );
}

/// A file that both halves of a search find at the same moment has one row, whichever is first with it.
#[gpui_kit::test(iterations = 40)]
fn a_file_found_by_its_name_and_by_its_contents_at_once_is_listed_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    let live = r.disk.live_find("needle");
    let finding = r
        .explorer
        .update(cx, |e, cx| e.run_find("needle", &Wider::default(), cx));
    let notes = file("C:\\proj", "needle-notes.txt", 10, 1);
    live.try_send(Found::Entries(vec![notes])).expect("open");
    cx.run_until_parked();
    let both = inside_event(
        &r.inside_id(),
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\proj\\src\\needle.rs", "a needle\n", 1, 2, 8),
            inside_match("C:\\proj\\src\\main.rs", "a needle\n", 1, 2, 8),
        ]),
    );
    r.explorer.update(cx, |e, cx| e.inside_heard(&both, cx));
    let named = ["needle.rs", "needle.toml"].map(|name| file("C:\\proj\\src", name, 10, 1));
    live.try_send(Found::Entries(named.to_vec())).expect("open");
    drop(live);
    cx.foreground_executor().block_test(finding);
    cx.run_until_parked();
    assert_eq!(
        r.lines(cx),
        [
            "# Names (3)",
            "needle-notes.txt",
            "needle.rs",
            "  1: a needle",
            "needle.toml",
            "# Inside files (1)",
            "main.rs",
            "  1: a needle",
        ]
    );
}

/// A search run again shows the older one's results until it has found a name. What it had found inside files by then
/// went with them, where the older search had found it too: the lines were counted, and no row had them.
#[gpui_kit::test]
fn a_file_found_inside_again_before_any_name_keeps_its_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    let in_main = inside_match("C:\\proj\\src\\main.rs", "let needle = 1;\n", 3, 4, 10);
    let found = [
        "# Names (1)",
        "needle-notes.txt",
        "# Inside files (1)",
        "main.rs",
        "  3: let needle = 1;",
    ];
    r.find(cx, "needle", &Wider::default());
    r.say(cx, glint_core::TextSaid::Matches(vec![in_main.clone()]));
    r.say(cx, glint_core::TextSaid::Finished);
    assert_eq!(r.lines(cx), found);

    // The file was written to since.
    r.disk
        .folder("C:\\proj\\src", vec![file("C:\\proj\\src", "main.rs", 400, 9)]);
    let names = r.disk.live_find("needle");
    let finding = r.start(cx, "needle", &Wider::default());
    r.say(cx, glint_core::TextSaid::Matches(vec![in_main]));
    assert_eq!(r.lines(cx), found, "beside the name the older search found");
    let notes = file("C:\\proj", "needle-notes.txt", 10, 1);
    names.try_send(Found::Entries(vec![notes])).expect("open");
    cx.run_until_parked();
    assert_eq!(r.lines(cx), found, "beside the name this one found");
    drop(names);
    cx.foreground_executor().block_test(finding);
    cx.run_until_parked();
    assert_eq!(r.lines(cx), found, "with every name found");
    let run = r.run_of(cx);
    assert_eq!((run.inside.files(), run.entries.len()), (1, 2));
    let main = run.entries.iter().find(|entry| entry.name == "main.rs");
    assert_eq!(main.map(|entry| entry.size), Some(400), "as the file is now");
}

/// The same for a file that the search run again finds by its name too, after its contents or while those are being
/// added: it is listed once, under "Names", with its lines.
#[gpui_kit::test]
fn a_file_found_inside_again_and_by_its_name_is_listed_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    let said = glint_core::TextSaid::Matches(vec![
        inside_match("C:\\proj\\src\\main.rs", "let needle = 1;\n", 3, 4, 10),
        inside_match("C:\\proj\\needle-notes.txt", "a needle in here\n", 1, 2, 8),
    ]);
    let found = [
        "# Names (1)",
        "needle-notes.txt",
        "  1: a needle in here",
        "# Inside files (1)",
        "main.rs",
        "  3: let needle = 1;",
    ];
    r.find(cx, "needle", &Wider::default());
    r.say(cx, said.clone());
    assert_eq!(r.lines(cx), found);

    for at_once in [false, true] {
        let names = r.disk.live_find("needle");
        let finding = r.start(cx, "needle", &Wider::default());
        let inside = inside_event(&r.inside_id(), said.clone());
        r.explorer.update(cx, |e, cx| e.inside_heard(&inside, cx));
        if !at_once {
            cx.run_until_parked();
            assert_eq!(r.run_of(cx).inside.matches, 2, "the contents are first");
        }
        let notes = file("C:\\proj", "needle-notes.txt", 10, 1);
        names.try_send(Found::Entries(vec![notes])).expect("open");
        drop(names);
        cx.foreground_executor().block_test(finding);
        cx.run_until_parked();
        assert_eq!(r.lines(cx), found, "at once: {at_once}");
        let run = r.run_of(cx);
        assert_eq!((run.entries.len(), run.inside.only.len()), (2, 1));
    }
}

/// Words that are in files and in no file's name: the end of the search for names took the older results away, and the
/// files found inside again by then with them.
#[gpui_kit::test]
fn a_file_found_inside_again_keeps_its_row_when_no_name_is_found(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    let said = glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\readme.md", "the budget\n", 2, 4, 10)]);
    let found = ["# Inside files (1)", "readme.md", "  2: the budget"];
    r.find(cx, "budget", &Wider::default());
    r.say(cx, said.clone());
    assert_eq!(r.lines(cx), found);

    let names = r.disk.live_find("budget");
    let finding = r.start(cx, "budget", &Wider::default());
    r.say(cx, said);
    assert_eq!(r.lines(cx), found, "while names are looked for");
    drop(names);
    cx.foreground_executor().block_test(finding);
    cx.run_until_parked();
    assert_eq!(r.lines(cx), found, "with none found");
}

/// The older results can be those of other words, with a file in them that is named like those. This search finds it by
/// its contents, and lists it as such.
#[gpui_kit::test]
fn a_file_an_older_search_found_by_its_name_is_listed_for_what_is_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "readme", &Wider::default());
    assert_eq!(r.lines(cx), ["readme.md"]);

    let names = r.disk.live_find("needle");
    let finding = r.start(cx, "needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\readme.md", "the needle\n", 2, 4, 10)]),
    );
    assert_eq!(r.lines(cx), ["# Inside files (1)", "readme.md", "  2: the needle"]);
    let notes = file("C:\\proj", "needle-notes.txt", 10, 1);
    names.try_send(Found::Entries(vec![notes])).expect("open");
    drop(names);
    cx.foreground_executor().block_test(finding);
    cx.run_until_parked();
    assert_eq!(
        r.lines(cx),
        [
            "# Names (1)",
            "needle-notes.txt",
            "# Inside files (1)",
            "readme.md",
            "  2: the needle",
        ]
    );
}

/// How long a content search took is read on the executor's clock, as the name search's is: a test's time, which
/// moves only when the test moves it. A search that ends before it moves still ran, and took no time. It was read on
/// the wall clock, and zero meant it never ran.
#[gpui_kit::test]
fn a_content_search_is_timed_by_the_executors_clock(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    assert_eq!(r.run_of(cx).inside.took, None, "it runs");
    cx.executor().advance_clock(Duration::from_millis(250));
    r.say(cx, glint_core::TextSaid::Finished);
    assert_eq!(r.run_of(cx).inside.took, Some(Duration::from_millis(250)));

    r.find(cx, "needle", &Wider::default());
    r.say(cx, glint_core::TextSaid::Finished);
    assert_eq!(r.run_of(cx).inside.took, Some(Duration::ZERO), "it ended at once");
    // Core's own count, when it gives one, is what it took.
    r.find(cx, "needle", &Wider::default());
    r.say(cx, glint_core::TextSaid::Took(Duration::from_millis(500)));
    r.say(cx, glint_core::TextSaid::Finished);
    assert_eq!(r.run_of(cx).inside.took, Some(Duration::from_millis(500)));
}

#[gpui_kit::test]
fn a_files_lines_are_all_listed_once_asked_for_and_a_new_search_starts_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(
            (1..=6)
                .map(|n| inside_match("C:\\proj\\src\\main.rs", "needle\n", n, 0, 6))
                .collect(),
        ),
    );
    let tab = r.explorer.read_with(cx, |e, _| e.active_tab_id());
    // The file named for it comes first, as a result of the name search; its lines are the second part.
    let inside = |cx: &TestAppContext| r.lines(cx).split_off(2);
    assert_eq!(
        inside(cx),
        [
            "# Inside files (1)",
            "main.rs",
            "  1: needle",
            "  2: needle",
            "  3: needle",
            "  +3"
        ]
    );
    // A file that isn't one of the search's changes nothing.
    r.explorer
        .update(cx, |e, cx| e.expand_hits(tab, "C:\\proj\\readme.md", cx));
    assert_eq!(inside(cx).len(), 6);
    r.explorer
        .update(cx, |e, cx| e.expand_hits(tab, "C:\\proj\\src\\main.rs", cx));
    assert_eq!(
        inside(cx),
        [
            "# Inside files (1)",
            "main.rs",
            "  1: needle",
            "  2: needle",
            "  3: needle",
            "  4: needle",
            "  5: needle",
            "  6: needle",
        ]
    );
    // Asked again, it is the same; the lines still coming in are listed as they come.
    r.explorer
        .update(cx, |e, cx| e.expand_hits(tab, "C:\\proj\\src\\main.rs", cx));
    assert_eq!(inside(cx).len(), 8);
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\src\\main.rs", "needle\n", 7, 0, 6)]),
    );
    assert_eq!(inside(cx).len(), 9);
    // Another search lists three lines and a count again.
    r.find(cx, "needle ", &Wider::default());
    assert!(r.run_of(cx).inside.expanded.is_empty());
}

#[gpui_kit::test]
fn the_filters_of_the_search_narrow_the_files_found_by_their_contents(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "ext:rs needle", &Wider::default());
    // Only the word is looked for inside the files.
    assert_eq!(r.disk.inside_searches()[0].query, "needle");
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\proj\\src\\main.rs", "needle\n", 1, 0, 6),
            inside_match("C:\\proj\\readme.md", "needle\n", 2, 0, 6),
        ]),
    );
    assert_eq!(r.lines(cx), ["# Inside files (1)", "main.rs", "  1: needle"]);
    assert_eq!(r.run_of(cx).inside.matches, 1, "the Markdown file's line isn't counted");
}

/// Bug: a filter typed behind the words of a search that had ended left the files that were found by their contents.
#[gpui_kit::test]
fn a_filter_typed_over_the_results_narrows_the_files_found_by_their_contents(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\proj\\src\\main.rs", "needle\n", 1, 0, 6),
            inside_match("C:\\proj\\readme.md", "needle\n", 2, 0, 6),
        ]),
    );
    let listed = |cx: &mut TestAppContext, text: &str| -> Vec<bool> {
        r.run(cx, |e, cx| e.set_filter(text, None, cx));
        let names = r.names(cx);
        let has = |name: &str| names.iter().any(|listed| listed == name);
        vec![has("main.rs"), has("readme.md")]
    };
    assert_eq!(listed(cx, "needle"), [true, true]);
    assert_eq!(listed(cx, "needle ext:rs"), [true, false]);
    // Their names needn't have other words either.
    assert_eq!(listed(cx, "needle other"), [true, true]);
}

/// A file the filters refused stays refused for the rest of the search: core sends one file's lines in several
/// batches, and the file is read only for the first.
#[gpui_kit::test]
fn a_refused_files_later_lines_are_not_counted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "ext:rs needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\proj\\src\\main.rs", "needle\n", 1, 0, 6),
            inside_match("C:\\proj\\readme.md", "needle\n", 2, 0, 6),
        ]),
    );
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\readme.md", "needle again\n", 9, 0, 6)]),
    );
    let run = r.run_of(cx);
    assert_eq!((run.inside.matches, run.inside.files()), (1, 1));
    assert_eq!(r.lines(cx), ["# Inside files (1)", "main.rs", "  1: needle"]);
}

/// Core stops at its limit by every line it sends, those of files that the filters refuse too. Without a limit it reads to
/// the end, however many lines there are.
#[gpui_kit::test]
fn a_search_cut_short_says_so_and_one_read_to_the_end_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    cx.update(|cx| crate::state::update(cx, |s| s.max_results = Some(2)));
    r.go(cx, "C:\\proj");
    let lines = || {
        let line = |at| inside_match("C:\\proj\\readme.md", "needle\n", at, 0, 6);
        glint_core::TextSaid::Matches(vec![line(1), line(2)])
    };
    r.find(cx, "ext:rs needle", &Wider::default());
    r.say(cx, lines());
    r.say(cx, glint_core::TextSaid::Finished);
    let inside = r.run_of(cx).inside;
    assert_eq!((inside.matches, inside.limited), (0, true));

    r.find(cx, "needle", &Wider::default().without_limit());
    r.say(cx, lines());
    r.say(cx, glint_core::TextSaid::Finished);
    let inside = r.run_of(cx).inside;
    assert_eq!((inside.matches, inside.limited), (2, false));
}

#[gpui_kit::test]
fn a_search_with_nothing_to_look_for_inside_files_asks_no_content_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    for query in ["*.rs", "ext:pdf", "src\\main", "folder: notes"] {
        r.find(cx, query, &Wider::default());
        assert!(r.disk.inside_searches().is_empty(), "{query}");
        assert!(r.run_of(cx).inside.words.is_empty(), "{query}");
    }
}

/// With the box's switch on, the words are an expression, with the `*` and `\` that a name's words can't have.
#[gpui_kit::test]
fn a_regular_expression_is_looked_for_inside_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let mut saved = glint_model::store::AppState::default();
    saved.options.matching.regex = true;
    cx.update(|cx| crate::persistence::init_with(cx, saved));
    r.go(cx, "C:\\proj");
    r.find(cx, r"ext:rs error.*\d+", &Wider::default());
    let asked = r.disk.inside_searches().pop().expect("the files are searched");
    assert_eq!(asked.query, r"error.*\d+");
    assert!(asked.matching.regex);
}

/// A search says what the files' contents weren't searched in. What the search by name left out too isn't said twice, and
/// the documents' reader takes no notice of .gitignore files and of the kinds of files that are excluded.
#[gpui_kit::test]
fn a_search_says_what_it_didnt_look_inside(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    let mut saved = glint_model::store::AppState::default();
    saved.settings.find_exclusions = vec!["node_modules".into()];
    saved.settings.exclusions = ["node_modules", "packages", "*.dll", "*.pdf"].map(String::from).into();
    cx.update(|cx| crate::persistence::init_with(cx, saved.clone()));
    r.go(cx, "C:\\proj");
    let [packages, libraries, pdfs] = ["packages", "*.dll", "*.pdf"].map(|name| NotSearched::Named(name.into()));
    r.find(cx, "needle", &Wider::default());
    let ignored = NotSearched::GitIgnored;
    assert_eq!(
        *r.run_of(cx).inside.left_out(),
        [ignored.clone(), packages.clone(), libraries.clone(), pdfs]
    );
    r.find(cx, "needle", &Wider::default().skipping_nothing());
    assert_eq!(*r.run_of(cx).inside.left_out(), []);

    saved.options.documents = true;
    cx.update(|cx| crate::persistence::init_with(cx, saved));
    r.find(cx, "needle", &Wider::default());
    assert_eq!(*r.run_of(cx).inside.left_out(), [ignored, packages.clone(), libraries]);
    r.find(cx, "needle ext:pdf", &Wider::default());
    assert_eq!(*r.run_of(cx).inside.left_out(), [packages], "no text file is wanted");
}

/// The files found by their contents couldn't be narrowed by a tag, so none are looked for.
#[gpui_kit::test]
fn a_search_by_a_tag_asks_no_content_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle tag:work", &Wider::default());
    assert_eq!(r.disk.inside_searches().len(), 0);
    assert!(!r.run_of(cx).inside.looked());
}

#[gpui_kit::test]
fn a_whole_drive_is_searched_inside_only_when_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\");
    r.find(cx, "needle", &Wider::default());
    assert!(
        r.disk.inside_searches().is_empty(),
        "a drive's every file isn't read unasked"
    );
    let run = r.run_of(cx);
    assert!(run.inside.offered && !run.inside.running);

    // "Inside files too".
    r.find(cx, "needle", &Wider::in_scope(Location::from_path("C:\\")).inside_too());
    assert_eq!(r.disk.inside_searches().len(), 1);
    let run = r.run_of(cx);
    assert!(run.inside.running && !run.inside.offered);
}

#[gpui_kit::test]
fn a_newer_search_and_leaving_the_results_end_the_content_search(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    let first = r.inside_id();
    let stops = r.disk.inside_cancels();
    r.find(cx, "report", &Wider::default());
    assert!(
        r.disk.inside_cancels() > stops,
        "the older content search was told to stop"
    );
    assert_ne!(r.inside_id(), first);
    // What the older search still says is nobody's.
    let stale = inside_event(
        &first,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\readme.md", "needle\n", 1, 0, 6)]),
    );
    r.explorer.update(cx, |e, cx| e.inside_heard(&stale, cx));
    cx.run_until_parked();
    assert_eq!(r.run_of(cx).inside.matches, 0);

    // Stop keeps what was found and the names.
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match("C:\\proj\\readme.md", "the report\n", 4, 4, 10)]),
    );
    let tab = r.explorer.read_with(cx, |e, _| e.active_tab_id());
    r.explorer.update(cx, |e, cx| e.stop_inside(tab, cx));
    cx.run_until_parked();
    let run = r.run_of(cx);
    assert!(!run.inside.running);
    assert_eq!(run.inside.matches, 1);
    assert_eq!(
        r.lines(cx),
        [
            "# Names (1)",
            "report.pdf",
            "# Inside files (1)",
            "readme.md",
            "  4: the report"
        ]
    );

    // One that found nothing yet didn't look into every file, so nobody is told that no line matches.
    r.find(cx, "report", &Wider::default());
    r.explorer.update(cx, |e, cx| e.stop_inside(tab, cx));
    let run = r.run_of(cx);
    assert!(!run.inside.running && !run.inside.looked());

    // Back to the folder: nothing of the search is left.
    r.explorer.update(cx, Explorer::clear_find);
    cx.run_until_parked();
    assert!(
        r.explorer
            .read_with(cx, |e, _| e.active_tab().is_some_and(|t| t.find.is_none()))
    );
}

#[gpui_kit::test]
fn a_content_search_that_fails_says_why_and_keeps_the_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(cx, glint_core::TextSaid::Error("regex parse error".into()));
    let run = r.run_of(cx);
    assert!(!run.inside.running);
    assert!(
        matches!(&run.inside.error, Some(InsideFailure::Said(said)) if said == "regex parse error"),
        "{:?}",
        run.inside.error
    );
    assert_eq!(r.lines(cx), ["needle-notes.txt"]);

    // One that can't start at all says so the same way.
    r.disk.refuse_next_inside("ripgrep is missing");
    r.find(cx, "needle", &Wider::default());
    let run = r.run_of(cx);
    assert!(!run.inside.running);
    assert!(
        matches!(&run.inside.error, Some(InsideFailure::Start(error)) if error.to_string() == "ripgrep is missing"),
        "{:?}",
        run.inside.error
    );
}

/// Why a search inside files couldn't start is said in the interface's language where it is shown. `NotReady` was
/// English whatever the language.
#[test]
fn why_a_search_inside_files_couldnt_start_is_said_in_the_interfaces_language() {
    use glint_model::i18n::{Language, speaking};
    let said = speaking(Language::Pseudo, || {
        [InsideError::NoWindow, InsideError::NotReady].map(|error| error.to_string())
    });
    for text in said {
        assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
    }
}

#[gpui_kit::test]
fn a_search_as_it_is_typed_looks_at_names_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    // The name index has the drive, so names are searched as they are typed.
    r.disk.set_search_index(Some(SearchIndex {
        on: true,
        ready: vec!["C:".into()],
        ..Default::default()
    }));
    r.go(cx, "C:\\proj");
    let refreshed = r.explorer.update(cx, Explorer::refresh_search_index);
    cx.foreground_executor().block_test(refreshed);
    let typed = r.explorer.update(cx, |e, cx| {
        e.set_filter("needle", None, cx);
        e.find_as_typed("needle", cx)
    });
    cx.foreground_executor().block_test(typed);
    cx.run_until_parked();
    assert!(r.run_of(cx).entries.len() == 1, "the names came");
    assert!(r.disk.inside_searches().is_empty(), "ripgrep waits for Enter");
}

#[gpui_kit::test]
fn the_rows_keep_a_grouping_and_put_the_lines_under_their_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    r.find(cx, "needle", &Wider::default());
    r.say(
        cx,
        glint_core::TextSaid::Matches(vec![inside_match(
            "C:\\proj\\src\\lib.rs",
            "pub fn needle() {}\n",
            7,
            7,
            13,
        )]),
    );
    r.say(cx, glint_core::TextSaid::Finished);
    r.run(cx, |e, cx| e.set_group(glint_model::groups::GroupBy::Type, cx));
    let lines = r.lines(cx);
    // Grouped by type, there are no "Names" and "Inside files" parts; the line still follows its file.
    assert!(
        lines
            .iter()
            .all(|line| !line.starts_with("# Names") && !line.starts_with("# Inside files"))
    );
    let at = lines
        .iter()
        .position(|line| line == "lib.rs")
        .expect("the file found inside is a row");
    assert_eq!(lines[at + 1], "  7: pub fn needle() {}");
}

/// Times a batch's merge on a search that has already found `hits` lines: the hit map is changed in place,
/// not copied whole for every batch. Run in release:
/// `cargo test --release -p glint-explorer --locked -- --ignored --nocapture bench_batch_merge`
#[gpui_kit::test]
#[ignore = "a timing benchmark: run in release with --ignored --nocapture"]
fn bench_batch_merge_at_two_sizes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let r = rig(cx);
    r.go(cx, "C:\\proj");
    for size in [10_000usize, 100_000] {
        r.find(cx, "needle", &Wider::default());
        let fill: Vec<_> = (0..size)
            .map(|i| inside_match(&format!("C:\\proj\\fill{i}.rs"), "needle\n", 1, 0, 6))
            .collect();
        r.say(cx, glint_core::TextSaid::Matches(fill));
        let mut times: Vec<Duration> = Vec::new();
        for batch in 0..5 {
            let more: Vec<_> = (0..10)
                .map(|i| inside_match(&format!("C:\\proj\\more{batch}-{i}.rs"), "needle\n", 1, 0, 6))
                .collect();
            let started = std::time::Instant::now();
            r.say(cx, glint_core::TextSaid::Matches(more));
            times.push(started.elapsed());
        }
        times.sort();
        println!(
            "bench hits={size} runs=5 min={:?} median={:?} max={:?} all={times:?}",
            times[0], times[2], times[4]
        );
    }
}
