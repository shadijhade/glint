use super::rows::{key_text, row_label};
use super::source::{AnswerError, JqAnswer, parse_answer};
use super::*;
use crate::components::preview::frame::EntryView;
use crate::components::preview::probe::Probed;
use crate::components::preview::tests::{Env, setup as preview_setup};
use crate::components::preview::text::TextPreview;
use crate::components::settings::{Backend, tests::Fake};
use crate::testing::around::{Around, turn_wheel};
use crate::testing::{self, entry_of, frames, has};
use glint_model::format::format_count;
use glint_model::json_tree::{preview, size_of};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

fn object(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn text(s: &str) -> JsonValue {
    JsonValue::String(s.to_string())
}

fn sample() -> Vec<JsonValue> {
    vec![object(vec![
        ("name", text("glint")),
        (
            "tags",
            JsonValue::Array(vec![text("fast"), JsonValue::Number(2.), JsonValue::Null]),
        ),
        ("empty", JsonValue::Array(vec![])),
        ("ok", JsonValue::Bool(true)),
    ])]
}

/// The paths and filters a fake source was asked for, in order.
type AskedLog = Arc<Mutex<Vec<(String, String)>>>;

/// A source answering queries with `values` (a failure made afresh for each query), remembering the filters it was asked
/// for and how often it was stopped.
fn fake(answer: Result<Vec<JsonValue>, fn() -> QueryError>) -> (DataSource, AskedLog, Arc<AtomicUsize>) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let stopped = Arc::new(AtomicUsize::new(0));
    let (log, stops) = (asked.clone(), stopped.clone());
    let source = DataSource {
        query: Arc::new(move |path, _, filter| {
            if let Ok(mut log) = log.lock() {
                log.push((path, filter));
            }
            let answer = match &answer {
                Ok(values) => Ok(JqAnswer {
                    values: values.clone(),
                    truncated: false,
                    error: None,
                    line: None,
                    elapsed: 1.25,
                }),
                Err(failure) => Err(failure()),
            };
            Box::pin(async move { answer })
        }),
        stop: Arc::new(move || {
            stops.fetch_add(1, Ordering::SeqCst);
        }),
        copy: Arc::new(|path| {
            Box::pin(async move { Ok(format!("C:\\temp\\copy-of-{}", glint_model::paths::base_name(&path))) })
        }),
        tools: Arc::new(|_| None),
    };
    (source, asked, stopped)
}

/// `source` with every query held until the returned sender is closed: a query under way is then a state the test
/// looks at for as long as it likes, however soon core's threads would answer.
fn held(source: DataSource) -> (DataSource, async_channel::Sender<()>) {
    let (release, released) = async_channel::bounded::<()>(1);
    let query = source.query.clone();
    let held = DataSource {
        query: Arc::new(move |path, format, filter| {
            let (asked, released) = (query(path, format, filter), released.clone());
            Box::pin(async move {
                // Nothing is ever sent: the wait ends when the channel closes.
                released.recv().await.unwrap_or(());
                asked.await
            })
        }),
        ..source
    };
    (held, release)
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the data", done);
}

/// The id of the row selected, if it is among the rows.
fn selected(view: &Entity<DataTree>, visual: &VisualTestContext) -> Option<String> {
    view.read_with(visual, |tree, _| {
        Some(tree.rows.get(tree.selected_index()?)?.id.clone())
    })
}

fn open_tree(
    cx: &mut TestAppContext,
    path: &str,
    format: DataFormat,
    source: DataSource,
) -> (Entity<DataTree>, VisualTestContext) {
    cx.update(testing::init);
    let files = std::rc::Rc::new(crate::components::preview::tests::Fake::default());
    cx.update(|cx| crate::components::preview::sources::init_with(cx, files.sources()));
    let entry = entry_of(path);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| DataTree::with_source(&entry, format, source, window, cx))
    });
    (view, visual)
}

fn ready_tree(view: &Entity<DataTree>, visual: &mut VisualTestContext) {
    settle(visual, |cx| {
        view.read_with(cx, |v, _| !matches!(v.answer, Answer::Waiting(_)))
    });
    frames(visual);
}

fn rows_of(view: &Entity<DataTree>, visual: &VisualTestContext) -> Vec<String> {
    view.read_with(visual, |v, _| v.row_texts())
}

fn queried(truncated: bool, error: Option<&str>, elapsed: f64, values: &[u8]) -> jq::Queried {
    jq::Queried {
        truncated,
        error: error.map(str::to_string),
        line: None,
        elapsed,
        values: values.to_vec(),
    }
}

#[test]
fn an_answers_values_keep_their_numbers_as_written() {
    let values = b"[{\"big\":123456789012345678901234567890,\"price\":1.50},[1,2],\"x\"]";
    let answer = parse_answer(queried(true, None, 12.5, values)).expect("a good answer");
    assert!(answer.truncated);
    assert_eq!(answer.error, None);
    assert_eq!(answer.elapsed, 12.5);
    assert_eq!(answer.values.len(), 3);
    let JsonValue::Object(pairs) = &answer.values[0] else {
        panic!("an object")
    };
    assert_eq!(
        pairs[0].1,
        JsonValue::Big(glint_model::json_tree::JsonNumber::new(
            "123456789012345678901234567890"
        ))
    );
    assert_eq!(
        pairs[1].1,
        JsonValue::Big(glint_model::json_tree::JsonNumber::new("1.50"))
    );
    // An error with the values before it.
    let with_error = parse_answer(queried(false, Some("cannot index"), 1.0, b"[1]")).expect("an answer");
    assert_eq!(with_error.error.as_deref(), Some("cannot index"));
    assert_eq!(with_error.values.len(), 1);
    assert_eq!(
        parse_answer(queried(false, Some(""), 1.0, b"[]"))
            .expect("an answer")
            .error,
        None
    );
    assert!(matches!(
        parse_answer(queried(false, None, 1.0, b"not json")),
        Err(AnswerError::NotJson(_))
    ));
}

#[test]
fn keys_are_quoted_unless_they_are_plain_words() {
    assert_eq!(key_text("name"), "name");
    assert_eq!(key_text("_id"), "_id");
    assert_eq!(key_text("$ref"), "$ref");
    assert_eq!(key_text("two-words"), "two-words");
    assert_eq!(key_text("two words"), "\"two words\"");
    assert_eq!(key_text("1st"), "\"1st\"");
    assert_eq!(key_text(""), "\"\"");
    assert_eq!(key_text("الاسم"), "\"الاسم\"");
    assert_eq!(key_text("a\"b"), "\"a\\\"b\"");
}

#[test]
fn rows_know_where_their_values_are() {
    let values = sample();
    let mut open = HashMap::new();
    open.insert("0:.".to_string(), PAGE);
    open.insert("0:.tags".to_string(), PAGE);
    let rows = build_rows(&values, &open);
    let labels: Vec<_> = rows.iter().map(|r| row_label(r, false)).collect();
    assert_eq!(
        labels,
        [
            "{4}",
            "name: \"glint\"",
            "tags: [3]",
            "0: \"fast\"",
            "1: 2",
            "2: null",
            "empty: []",
            "ok: true"
        ]
    );
    // Every row finds its own value again from its steps, at any depth.
    for row in &rows {
        let value = value_at(&values, row.root, &row.steps).expect("the value is there");
        match &row.body {
            Body::Leaf { text, .. } => assert_eq!(&preview(value, 400), text),
            Body::Container { size, .. } => assert_eq!(size_of(value), *size),
            Body::More { .. } => unreachable!("nothing is cut"),
        }
    }
    assert_eq!(rows[5].steps, [1, 2]);
    assert_eq!(rows[7].steps, [3]);
    // Copy gives the value as indented JSON, two spaces a level.
    assert_eq!(
        pretty_json(&values[0]),
        "{\n  \"name\": \"glint\",\n  \"tags\": [\n    \"fast\",\n    2,\n    null\n  ],\n  \"empty\": [],\n  \"ok\": true\n}"
    );
    assert_eq!(pretty_json(&JsonValue::Object(vec![])), "{}");
    assert_eq!(
        pretty_json(&JsonValue::Big(glint_model::json_tree::JsonNumber::new("1.50"))),
        "1.50"
    );
}

#[test]
fn a_big_container_shows_a_page_and_a_row_for_the_rest() {
    let values = vec![JsonValue::Array(
        (0..1200).map(|i| JsonValue::Number(f64::from(i))).collect(),
    )];
    let mut open = HashMap::new();
    open.insert("0:.".to_string(), PAGE);
    let rows = build_rows(&values, &open);
    assert_eq!(rows.len(), 1 + PAGE + 1);
    assert_eq!(rows.last().map(|r| r.body.clone()), Some(Body::More { count: 700 }));
    // Another page: the row for the rest is smaller.
    open.insert("0:.".to_string(), 2 * PAGE);
    let rows = build_rows(&values, &open);
    assert_eq!(rows.last().map(|r| r.body.clone()), Some(Body::More { count: 200 }));
}

#[test]
fn alt_click_opens_what_is_under_a_container_within_its_budget() {
    let values = sample();
    let mut open = HashMap::new();
    let mut budget = OPEN_ALL;
    walk_open(&values[0], "0:.", ".", "0:", &mut open, &mut budget);
    let mut ids: Vec<_> = open.keys().cloned().collect();
    ids.sort();
    assert_eq!(ids, ["0:.", "0:.empty", "0:.tags"]);
    // A budget of two opens the value and its first container only.
    let mut open = HashMap::new();
    let mut budget = 2;
    walk_open(&values[0], "0:.", ".", "0:", &mut open, &mut budget);
    assert_eq!(open.len(), 2);
}

#[gpui_kit::test]
fn the_tree_shows_the_values_and_opens_and_closes_by_click_and_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, asked, _) = fake(Ok(sample()));
    let (source, release) = held(source);
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    // Under way: nothing to show yet.
    assert!(view.read_with(&visual, |v, _| matches!(v.answer, Answer::Waiting(_))));
    release.close();
    ready_tree(&view, &mut visual);
    assert_eq!(
        asked.lock().map(|a| a.clone()).unwrap_or_default(),
        [("C:\\data\\project.json".to_string(), ".".to_string())]
    );
    // The value is open, and so is the small array inside it.
    assert_eq!(
        rows_of(&view, &visual),
        [
            "{4}",
            "name: \"glint\"",
            "tags: [3]",
            "0: \"fast\"",
            "1: 2",
            "2: null",
            "empty: [0]",
            "ok: true"
        ]
    );
    assert!(has(&mut visual, "name: \"glint\""));
    assert!(has(&mut visual, "Values"));
    assert!(has(&mut visual, "1 value · read in 1.2 ms") || has(&mut visual, "1 value · read in 1.3 ms"));
    // Clicking a container closes it, and clicking again opens it.
    visual.update(|window, cx| window.click(("json-row", 2usize), cx));
    visual.run_until_parked();
    assert_eq!(rows_of(&view, &visual)[2], "tags: [\"fast\", 2, null]");
    assert_eq!(rows_of(&view, &visual).len(), 5);
    visual.update(|window, cx| window.click(("json-row", 2usize), cx));
    visual.run_until_parked();
    assert_eq!(rows_of(&view, &visual).len(), 8);
    // The selected row's path is in the footer, and Filter runs it.
    assert!(has(&mut visual, ".tags"));
    // Keys: down to the next row, left closes the open array under the cursor, right opens it and steps in.
    visual.update(|window, cx| {
        let focus = view.read(cx).focus.clone();
        window.focus(&focus, cx);
        window.press("left", cx);
    });
    visual.run_until_parked();
    assert_eq!(rows_of(&view, &visual).len(), 5, "left closes an open container");
    visual.update(|window, cx| window.press("right", cx));
    visual.run_until_parked();
    assert_eq!(rows_of(&view, &visual).len(), 8, "right opens a closed one");
    visual.update(|window, cx| window.press("right", cx));
    visual.run_until_parked();
    assert_eq!(selected(&view, &visual).as_deref(), Some("0:.tags[0]"));
    visual.update(|window, cx| window.press("left", cx));
    visual.run_until_parked();
    assert_eq!(
        selected(&view, &visual).as_deref(),
        Some("0:.tags"),
        "left on a leaf goes to its parent"
    );
    // Ctrl+C copies the value as JSON.
    visual.update(|window, cx| window.press("ctrl-c", cx));
    visual.run_until_parked();
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("[\n  \"fast\",\n  2,\n  null\n]"));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut visual, "before");
    visual.update(|window, cx| window.press("ctrl-c", cx));
    visual.run_until_parked();
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut visual));
}

/// The selected value is made JSON when it is copied, not each time the footer is drawn, as a document's root can be
/// many megabytes of it.
#[gpui_kit::test]
fn the_selected_value_is_made_json_only_when_it_is_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(Ok(sample()));
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    let made = || rows::PRETTY_PRINTED.with(std::cell::Cell::get);
    let before = made();
    visual.update(|window, cx| window.click(("json-row", 1usize), cx));
    visual.run_until_parked();
    for _ in 0..3 {
        visual.update(TestWindowExt::render_frame);
    }
    assert!(has(&mut visual, ".name"), "the footer is drawn for the selected value");
    assert_eq!(made(), before, "drawing the footer made the value JSON");
    visual.update(|window, cx| window.click("json-copy-value", cx));
    visual.run_until_parked();
    assert_eq!(made(), before + 1);
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("\"glint\""));
}

#[gpui_kit::test]
fn several_values_are_numbered_and_big_ones_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    // A YAML file with two documents.
    let docs = vec![
        object(vec![("name", text("glint"))]),
        object(vec![("name", text("second"))]),
    ];
    let (source, _, _) = fake(Ok(docs));
    let (view, mut visual) = open_tree(cx, "C:\\data\\two.yaml", DataFormat::Yaml, source);
    ready_tree(&view, &mut visual);
    assert_eq!(
        rows_of(&view, &visual),
        ["#1 {1}", "name: \"glint\"", "#2 {1}", "name: \"second\""]
    );
    assert!(has(&mut visual, "2 values · read in 1.2 ms") || has(&mut visual, "2 values · read in 1.3 ms"));

    // A big array: the first 500, a row for the 700 more, and clicking it shows the next 500.
    let big = vec![JsonValue::Array(
        (0..1200).map(|i| JsonValue::Number(f64::from(i))).collect(),
    )];
    let (source, _, _) = fake(Ok(big));
    let (view, mut visual) = open_tree(cx, "C:\\data\\big.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert_eq!(rows_of(&view, &visual).len(), 502);
    let more = format!("{} more… (show {})", format_count(700), format_count(500));
    assert_eq!(
        view.read_with(&visual, |v, _| v.row_texts().last().cloned()),
        Some(more)
    );
    view.update_in(&mut visual, |v, _, cx| v.more("0:.\u{0}more", cx));
    assert_eq!(rows_of(&view, &visual).len(), 1 + 1000 + 1);
}

#[gpui_kit::test]
fn the_wheel_scrolls_a_long_tree_and_goes_on_to_the_pane_at_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let long = vec![JsonValue::Array(
        (0..300).map(|i| JsonValue::Number(f64::from(i))).collect(),
    )];
    let (source, _, _) = fake(Ok(long));
    let entry = entry_of("C:\\data\\long.json");
    let (mut visual, tree, pane) = Around::open(cx, |window, cx| {
        cx.new(|cx| DataTree::with_source(&entry, DataFormat::Json, source, window, cx))
    });
    ready_tree(&tree, &mut visual);
    let top =
        |visual: &VisualTestContext| tree.read_with(visual, |tree, _| tree.scroll.0.borrow().base_handle.offset().y);
    let left = |visual: &mut VisualTestContext, notches| {
        turn_wheel(visual, &pane, "json-values", notches, Modifiers::default())
    };
    assert!(left(&mut visual, 1.), "it is at its start");
    assert!(!left(&mut visual, -1.));
    assert!(top(&visual) < px(0.), "the tree moved");
    tree.update(&mut visual, |tree, cx| {
        tree.scroll.scroll_to_bottom();
        cx.notify();
    });
    frames(&mut visual);
    let end = top(&visual);
    assert!(left(&mut visual, -1.), "it is at its end");
    assert_eq!(top(&visual), end);
}

#[gpui_kit::test]
fn arabic_keys_and_strings_show_and_a_bad_file_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let values = vec![object(vec![("الاسم", text("مرحبا بالعالم")), ("name", text("x"))])];
    let (source, _, _) = fake(Ok(values));
    let (view, mut visual) = open_tree(cx, "C:\\بيانات\\ملف.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert_eq!(
        rows_of(&view, &visual),
        ["{2}", "\"الاسم\": \"مرحبا بالعالم\"", "name: \"x\""]
    );
    assert!(has(&mut visual, &t!("jq filter")));
    testing::set_rtl(false);

    // A file that can't be read: the reason, and no tree.
    let (source, _, _) = fake(Err(|| {
        QueryError::Jq(jq::Error::Unreadable {
            format: "JSON".into(),
            line: Some(2),
            error: "value expected".into(),
        })
    }));
    let (view, mut visual) = open_tree(cx, "C:\\data\\bad.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(
        &mut visual,
        "This file can't be read as JSON: line 2: value expected"
    ));
    assert_eq!(rows_of(&view, &visual), Vec::<String>::new());

    // A file too big for the tree, said the way glint-core says it.
    let (source, _, _) = fake(Err(|| QueryError::Jq(jq::Error::TooBig)));
    let (view, mut visual) = open_tree(cx, "C:\\data\\huge.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(&mut visual, "This file is over 64 MB, too big for the tree."));
}

/// A tree that goes, as the pane moves to another file or Quick Look closes, stops its query under way.
#[gpui_kit::test]
fn a_tree_that_goes_stops_its_query(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, stopped) = fake(Ok(sample()));
    let (source, _release) = held(source);
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    assert!(view.read_with(&visual, |v, _| v.running));
    assert_eq!(stopped.load(Ordering::SeqCst), 0);
    drop(view);
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
}

/// The row selected stays so wherever the rows around it move it, and while its container is closed none is.
#[gpui_kit::test]
fn the_selected_row_is_kept_as_rows_open_and_close_around_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, _, _) = fake(Ok(sample()));
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    let toggle = |visual: &mut VisualTestContext, id: &str| view.update(visual, |tree, cx| tree.toggle(id, cx));
    let at = |visual: &VisualTestContext| view.read_with(visual, |tree, _| tree.selected_index());
    view.update(&mut visual, |tree, cx| tree.select(7, cx));
    assert_eq!(selected(&view, &visual).as_deref(), Some("0:.ok"));
    toggle(&mut visual, "0:.tags");
    assert_eq!(selected(&view, &visual).as_deref(), Some("0:.ok"));
    assert_eq!(at(&visual), Some(4), "three rows above it went");
    toggle(&mut visual, "0:.");
    assert_eq!(at(&visual), None);
    assert!(!has(&mut visual, ".ok"), "the footer is how the query went again");
    toggle(&mut visual, "0:.");
    assert_eq!(selected(&view, &visual).as_deref(), Some("0:.ok"));
}

#[gpui_kit::test]
fn a_filter_runs_again_and_stop_and_stopped_are_handled(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, asked, stopped) = fake(Ok(sample()));
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    visual.update(|window, cx| view.update(cx, |v, cx| v.run(" .tags[] ", window, cx)));
    settle(&mut visual, |_| asked.lock().map_or(0, |a| a.len()) == 2);
    assert_eq!(
        asked.lock().ok().and_then(|a| a.last().cloned()),
        Some(("C:\\data\\project.json".to_string(), ".tags[]".to_string()))
    );
    ready_tree(&view, &mut visual);
    assert!(has(&mut visual, "1 value · jaq in 1.2 ms") || has(&mut visual, "1 value · jaq in 1.3 ms"));
    // An empty filter is the file as it is.
    visual.update(|window, cx| view.update(cx, |v, cx| v.run("", window, cx)));
    settle(&mut visual, |_| asked.lock().map_or(0, |a| a.len()) == 3);
    assert_eq!(
        asked.lock().ok().and_then(|a| a.last().map(|l| l.1.clone())).as_deref(),
        Some(".")
    );
    // Stop asks glint-core to stop the query.
    view.update(&mut visual, |v, _| v.stop());
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
    // A stopped query says so.
    let (source, _, _) = fake(Err(|| QueryError::Jq(jq::Error::Stopped)));
    let (view, mut visual) = open_tree(cx, "C:\\data\\slow.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(&mut visual, "Stopped."));
    // Nor does it run again for a file that was saved meanwhile.
    let (source, asked, _) = fake(Err(|| QueryError::Jq(jq::Error::Stopped)));
    let (source, release) = held(source);
    let (view, mut visual) = open_tree(cx, "C:\\data\\slow.json", DataFormat::Json, source);
    view.update_in(&mut visual, |tree, window, cx| {
        let entry = tree.entry.clone();
        assert!(tree.renew(&entry, window, cx));
        tree.stop();
    });
    release.close();
    ready_tree(&view, &mut visual);
    assert!(view.read_with(&visual, |tree, _| !tree.running));
    assert_eq!(asked.lock().map_or(0, |asked| asked.len()), 1);
}

#[gpui_kit::test]
fn a_filter_without_jaq_offers_to_install_it_and_runs_again_once_it_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let missing = || QueryError::Jq(jq::Error::Jaq(glint_core::tools::Error::NotInstalled("jaq")));
    let (mut source, asked, _) = fake(Err(missing));
    let (backend, made) = (Arc::new(Fake::new()), Arc::new(AtomicUsize::new(0)));
    let (tools, count) = (backend.clone(), made.clone());
    source.tools = Arc::new(move |cx| {
        count.fetch_add(1, Ordering::SeqCst);
        let tools: Arc<dyn Backend> = tools.clone();
        Some(cx.new(|cx| Tools::new(tools, cx)))
    });
    let (view, mut visual) = open_tree(cx, "C:\\data\\a.json", DataFormat::Json, source);
    let run = |visual: &mut VisualTestContext, filter: &str| {
        visual.update(|window, cx| view.update(cx, |v, cx| v.run(filter, window, cx)));
    };
    let filters = || -> Vec<String> {
        let asked = asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.iter().map(|(_, filter)| filter.clone()).collect()
    };
    ready_tree(&view, &mut visual);
    // The file as it is doesn't need jaq, so nothing looks for it.
    assert_eq!(
        (made.load(Ordering::SeqCst), has(&mut visual, "Install jaq")),
        (0, false)
    );
    // A filter needs it. The card goes without one and comes back with one, after a single look for the tools.
    run(&mut visual, ".name");
    settle(&mut visual, |cx| has(cx, "Install jaq"));
    run(&mut visual, "");
    settle(&mut visual, |cx| !has(cx, "Install jaq"));
    run(&mut visual, ".name");
    settle(&mut visual, |cx| has(cx, "Install jaq"));
    assert_eq!(made.load(Ordering::SeqCst), 1);
    let [error, card] = visual.update(|window, cx| {
        window.render_frame(cx);
        ["json-error", "settings-needed-jaq"].map(|id| window.find(id).bounds())
    });
    assert!(error.bottom() <= card.top(), "the error, then the card that fixes it");
    settle(&mut visual, |_| filters() == [".", ".name", ".", ".name"]);
    // Installing it takes the card away and runs the filter again.
    visual.update(|window, cx| window.click("settings-button-needed-jaq-install", cx));
    settle(&mut visual, |cx| !has(cx, "Install jaq"));
    settle(&mut visual, |_| filters() == [".", ".name", ".", ".name", ".name"]);
    assert_eq!(backend.calls(), ["tool_install jaq"]);
}

/// Has `tree` read through `source`, and waits for the answer. The worker that reads a file is Glint itself, which no
/// test runs in.
fn read_through(env: &mut Env, tree: &Entity<DataTree>, source: DataSource) {
    tree.update_in(&mut env.visual, |tree, window, cx| {
        tree.source = source;
        tree.query(window, cx);
    });
    env.until("the answer is there", |env| {
        tree.read_with(&env.visual, |tree, cx| !tree.running && tree.is_ready(cx))
    });
}

/// A source whose queries give what `answer` makes, afresh for each.
fn answering(answer: impl Fn() -> Result<JqAnswer, QueryError> + Send + Sync + 'static) -> DataSource {
    DataSource {
        query: Arc::new(move |_, _, _| {
            let answer = answer();
            Box::pin(async move { answer })
        }),
        ..fake(Ok(sample())).0
    }
}

#[gpui_kit::test]
fn a_json_with_comments_in_it_shows_its_text_under_the_reason(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("tsconfig.json", b"// strict\n{}")]);
    let path = env.path("tsconfig.json");
    let text = testing::read_of("// strict\n{}");
    env.fake.texts.borrow_mut().insert(path, Ok(text));
    env.select("tsconfig.json");
    let tree = env.body_as::<DataTree>().expect("JSON is a tree");
    let mended = Arc::new(AtomicUsize::new(0));
    let is_mended = mended.clone();
    let source = answering(move || {
        let fails = is_mended.load(Ordering::SeqCst) == 0;
        Ok(JqAnswer {
            values: if fails { Vec::new() } else { sample() },
            truncated: false,
            error: fails.then(|| "This file can't be read as JSON: line 1: value expected".to_owned()),
            line: None,
            elapsed: 1.25,
        })
    });
    read_through(&mut env, &tree, source);
    assert!(env.has("This file can't be read as JSON: line 1: value expected"));
    assert!(!env.has_id("json-status"), "nothing is said of values");
    // Its words are found as in any text.
    let view = env.entry_view().expect("the file is previewed");
    view.update_in(&mut env.visual, EntryView::find);
    env.type_in("strict");
    env.settle();
    let found = view.read_with(&env.visual, EntryView::find_status);
    assert_eq!(found.map(|found| found.text.to_string()).as_deref(), Some("1 of 1"));
    // They are still looked for after a filter, which has no text to show.
    let filter = |env: &mut Env, filter: &str| {
        tree.update_in(&mut env.visual, |tree, window, cx| tree.run(filter, window, cx));
        env.until("the filter ran", |env| {
            tree.read_with(&env.visual, |tree, cx| !tree.running && tree.is_ready(cx))
        });
    };
    filter(&mut env, ".strict");
    assert!(!env.has_id("preview-find") && env.has_id("json-status"));
    filter(&mut env, "");
    assert!(env.has_id("preview-find"));
    env.until("the words are found again", |env| {
        let found = view.read_with(&env.visual, EntryView::find_status);
        found.is_some_and(|found| found.text == "1 of 1")
    });
    // The comment is taken out.
    mended.store(1, Ordering::SeqCst);
    env.click("json-run");
    env.until("the tree is there", |env| env.has("name: \"glint\""));
    assert!(!env.has_id("json-error"));
    assert!(tree.read_with(&env.visual, |tree, _| tree.text().is_none()));
}

/// The line marked as wrong in the text that is shown in `tree`'s place.
fn wrong_in(tree: &Entity<DataTree>, env: &Env) -> Option<String> {
    let probe = tree.read_with(&env.visual, |tree, _| tree.text().cloned())?;
    let text = probe.read_with(&env.visual, |probe, _| match probe.state() {
        Probed::Text(previewer) => previewer.view().downcast::<TextPreview>().ok(),
        _ => None,
    })?;
    text.read_with(&env.visual, TextPreview::marked_wrong)
}

#[gpui_kit::test]
fn in_the_text_of_a_file_that_is_wrong_the_line_that_is_so_is_marked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_folder("data", |_| Vec::new());
    let lines: Vec<_> = (1..=3000).map(|n| format!("line {n}")).collect();
    let text = lines.join("\n");
    env.save("a.json", &text);
    env.select("a.json");
    let tree = env.body_as::<DataTree>().expect("JSON is a tree");
    let wrong = Arc::new(AtomicUsize::new(120));
    let line = wrong.clone();
    let source = answering(move || {
        // 0: no line is.
        let line = Some(line.load(Ordering::SeqCst)).filter(|line| *line > 0);
        Ok(JqAnswer {
            values: if line.is_some() { Vec::new() } else { sample() },
            truncated: false,
            error: line.map(|_| "This file can't be read as JSON".to_owned()),
            line,
            elapsed: 1.25,
        })
    });
    let marks = |env: &mut Env, line: &str| env.until(line, |env| wrong_in(&tree, env).as_deref() == Some(line));
    read_through(&mut env, &tree, source);
    marks(&mut env, "line 120");
    // Another program mended that line and wrote one more above it. Now a line is wrong that wasn't read before.
    wrong.store(2501, Ordering::SeqCst);
    env.save("a.json", &format!("first\n{text}"));
    marks(&mut env, "line 2500");
    wrong.store(0, Ordering::SeqCst);
    env.save("a.json", &text);
    env.until("the tree", |env| {
        tree.read_with(&env.visual, |tree, _| tree.text().is_none())
    });
    wrong.store(9, Ordering::SeqCst);
    env.save("a.json", &format!("first\n{text}"));
    marks(&mut env, "line 8");
}

/// A program that writes a file anew empties it first.
#[gpui_kit::test]
fn a_file_with_nothing_in_it_says_so_and_is_a_tree_again_once_it_is_written(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_folder("data", |_| Vec::new());
    env.save("a.toml", "a = 1");
    env.select("a.toml");
    let tree = env.body_as::<DataTree>().expect("TOML is a tree");
    let is_emptied = Arc::new(AtomicUsize::new(0));
    let emptied = is_emptied.clone();
    let source = answering(move || {
        let is_emptied = emptied.load(Ordering::SeqCst) == 1;
        Ok(JqAnswer {
            values: if is_emptied { vec![object(Vec::new())] } else { sample() },
            truncated: false,
            error: None,
            line: None,
            elapsed: 1.25,
        })
    });
    read_through(&mut env, &tree, source);
    env.click(("json-row", 2_usize));
    let looked_at = rows_of(&tree, &env.visual);
    assert_eq!(looked_at.len(), 5);
    is_emptied.store(1, Ordering::SeqCst);
    env.save("a.toml", "");
    env.until("it says so", |env| env.has("This file is empty."));
    assert!(!env.has_id("json-status"), "nothing is said of values");
    is_emptied.store(0, Ordering::SeqCst);
    env.save("a.toml", "a = 2");
    env.until("the tree is there", |env| env.has("name: \"glint\""));
    assert_eq!(env.body_as::<DataTree>().as_ref(), Some(&tree), "it is the same view");
    assert_eq!(rows_of(&tree, &env.visual), looked_at);
}

#[gpui_kit::test]
fn a_file_saved_while_it_is_looked_at_keeps_the_filter_and_what_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_folder("data", |_| Vec::new());
    env.save("a.json", "{}");
    env.select("a.json");
    let tree = env.body_as::<DataTree>().expect("JSON is a tree");
    let saved = Arc::new(AtomicUsize::new(0));
    let is_saved = saved.clone();
    let source = answering(move || {
        let mut values = sample();
        if let (1, JsonValue::Object(pairs)) = (is_saved.load(Ordering::SeqCst), &mut values[0]) {
            pairs[0].1 = text("hub");
        }
        Ok(JqAnswer {
            values,
            truncated: false,
            error: None,
            line: None,
            elapsed: 1.25,
        })
    });
    read_through(&mut env, &tree, source);
    let typed = tree.read_with(&env.visual, |tree, _| tree.typed.clone());
    env.focus(&typed);
    env.type_in(". | .");
    env.press("enter");
    env.until("it is filtered", |env| {
        tree.read_with(&env.visual, |tree, _| !tree.running)
    });
    // The list in it begins open.
    assert_eq!(rows_of(&tree, &env.visual).len(), 8);
    env.click(("json-row", 2_usize));
    let looked_at = rows_of(&tree, &env.visual);
    assert_eq!(looked_at.len(), 5);

    saved.store(1, Ordering::SeqCst);
    env.save("a.json", "{ }");
    env.until("it is read again", |env| {
        rows_of(&tree, &env.visual)
            .get(1)
            .is_some_and(|row| row == "name: \"hub\"")
    });
    assert_eq!(env.body_as::<DataTree>().as_ref(), Some(&tree), "it is the same view");
    assert_eq!(rows_of(&tree, &env.visual)[2..], looked_at[2..]);
    assert_eq!(selected(&tree, &env.visual).as_deref(), Some("0:.tags"));
    let (box_says, filter) = tree.read_with(&env.visual, |tree, cx| {
        (tree.typed.read(cx).value(), tree.filter.clone())
    });
    assert_eq!((box_says.as_ref(), filter.as_str()), (". | .", ". | ."));
}

#[gpui_kit::test]
fn a_file_another_app_has_locked_says_so_and_is_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let source = answering(move || {
        if count.fetch_add(1, Ordering::SeqCst) == 0 {
            let locked = std::io::Error::from_raw_os_error(32);
            return Err(QueryError::Jq(jq::Error::Io(locked)));
        }
        Ok(JqAnswer {
            values: sample(),
            truncated: false,
            error: None,
            line: None,
            elapsed: 1.25,
        })
    });
    let (view, mut visual) = open_tree(cx, "C:\\data\\locked.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    let said = testing::by_id(&mut visual, "preview-trouble");
    assert_eq!(
        said.label(),
        Some("Can't show this file · Another app is using this file, so it can't be read right now.")
    );
    assert!(!testing::has_id(&mut visual, "json-error"));
    visual.update(|window, cx| window.click("preview-try-again", cx));
    settle(&mut visual, |cx| has(cx, "name: \"glint\""));
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

/// Windows words a program it won't start as it does a file it won't open.
#[test]
fn a_reader_that_does_not_start_is_no_trouble_of_the_file() {
    let denied = || std::io::Error::from_raw_os_error(5);
    assert!(QueryError::Jq(jq::Error::Io(denied())).trouble().is_some());
    assert!(QueryError::Jq(jq::Error::Process(denied())).trouble().is_none());
}

/// While the tree has the keyboard its keys are its own: Quick Look doesn't go to another file, page or close on them.
/// Escape gives the keyboard back to Quick Look, whose keys then do what they always did.
#[gpui_kit::test]
fn in_quick_look_the_tree_keeps_its_keys_until_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("a.json", b"{}"), ("b.json", b"1")]);
    env.select("a.json");
    env.look();
    let tree = env.looked_as::<DataTree>();
    read_through(&mut env, &tree, fake(Ok(sample())).0);
    env.tab_to(&tree);
    for _ in 0..3 {
        env.press("down");
    }
    let selected = |env: &Env| tree.read_with(&env.visual, |tree, _| tree.selected_index());
    assert_eq!(
        selected(&env),
        Some(2),
        "the arrows move in the tree, to the list of tags"
    );
    let rows = |env: &Env| tree.read_with(&env.visual, |tree, _| tree.rows.len());
    let before = rows(&env);
    // Letting go of the Space that opened Quick Look would close it by now.
    env.executor.advance_clock(std::time::Duration::from_secs(1));
    env.press("space");
    assert_ne!(rows(&env), before, "Space opens or closes the row");
    env.press("pageup");
    assert_eq!(selected(&env), Some(0), "Page Up moves the row chosen");
    // Space does nothing to a value: nothing else takes it either.
    env.press("end");
    env.press("space");
    assert_eq!(
        env.looked_at().as_deref(),
        Some("a.json"),
        "the same file, and still open"
    );

    env.press("escape");
    assert_eq!(
        env.looked_at().as_deref(),
        Some("a.json"),
        "the first Escape leaves the tree"
    );
    env.press("down");
    env.settle();
    assert_eq!(
        env.looked_at().as_deref(),
        Some("b.json"),
        "the arrows are Quick Look's again"
    );
    env.press("escape");
    assert_eq!(env.looked_at(), None, "and Escape closes it");
}

/// A value stays chosen in the tree after Escape, and its foot still says that Ctrl+C copies it.
#[gpui_kit::test]
fn in_quick_look_ctrl_c_copies_the_value_chosen_and_the_file_without_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("a.json", b"{}")]);
    env.select("a.json");
    env.look();
    let tree = env.looked_as::<DataTree>();
    read_through(&mut env, &tree, fake(Ok(sample())).0);
    env.tab_to(&tree);
    env.press("ctrl-c");
    env.settle();
    let copied = env.disk.clipboard().expect("the file is on the clipboard");
    assert_eq!(copied.paths, [std::path::PathBuf::from(env.path("a.json"))]);
    env.press("down");
    env.press("down");
    env.press("escape");
    env.press("ctrl-c");
    assert_eq!(testing::clipboard_text(&mut env.visual).as_deref(), Some("\"glint\""));
}

#[gpui_kit::test]
fn in_quick_look_escape_clears_the_jq_filter_and_the_next_one_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("a.json", br#"{"name": "glint"}"#)]);
    env.select("a.json");
    env.look();
    let tree = env.looked_as::<DataTree>();
    read_through(&mut env, &tree, fake(Ok(sample())).0);
    let typed = tree.read_with(&env.visual, |tree, _| tree.typed.clone());
    env.press("ctrl-f");
    env.type_in(". | a");
    let text = |env: &Env| typed.read_with(&env.visual, |typed, _| typed.value().to_string());
    assert_eq!(text(&env), ". | a", "a space is a space");
    env.press("left");
    env.type_in("b");
    assert_eq!(text(&env), ". | ba", "the arrows move in the text");
    env.press("escape");
    assert_eq!(text(&env), "", "the first Escape clears the box");
    assert_eq!(env.looked_at().as_deref(), Some("a.json"));
    env.press("escape");
    assert_eq!(env.looked_at(), None, "the next one closes Quick Look");
}

#[test]
fn every_icon_the_data_views_draw_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::ChevronDown,
        IconName::ChevronRight,
        IconName::ClipboardCopy,
        IconName::Funnel,
        IconName::Square,
        IconName::Braces,
        IconName::Download,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// The footer counts the values in the forms the interface's language has for a count, such as Arabic's for two, and
/// sets its facts apart with the language's separator.
#[test]
fn the_footer_counts_the_values_in_the_languages_own_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    assert_eq!(draw::values_said(1, false, "read", 3.), "1 value · read in 3.0 ms");
    assert_eq!(
        draw::values_said(1204, true, "jaq", 1234.5),
        "1,204 values (stopped there: there were more) · jaq in 1.23 s"
    );
    let (said, two) = speaking(Language::Ar, || {
        (draw::values_said(2, false, "jaq", 3.), plural(2, "value"))
    });
    assert!(said.contains(&two), "{said}");
    let (pseudo, values) = speaking(Language::Pseudo, || {
        (draw::values_said(3, false, "jaq", 3.), plural(3, "value"))
    });
    assert!(pseudo.starts_with(&format!("[{values} · ")), "{pseudo}");
}
