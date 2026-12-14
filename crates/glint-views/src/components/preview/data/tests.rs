use super::rows::{key_text, row_label};
use super::source::{AnswerError, JqAnswer, parse_answer};
use super::table_viewer::TableLoad;
use super::*;
use crate::components::preview::table::shown_rows;
use crate::components::preview::tests::{Env, setup as preview_setup};
use crate::components::settings::{Backend, tests::Fake};
use crate::testing::{self, entry_of, frames, has};
use glint_core::data_lens::{ColumnKind, TableColumn, TablePreview};
use glint_model::format::format_count;
use glint_model::json_tree::{preview, size_of};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::fmt::Write as _;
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

/// A source answering queries with `values` (a failure made afresh for each query, and for each table read),
/// remembering the filters it was asked for and how often it was stopped.
fn fake(
    answer: Result<Vec<JsonValue>, fn() -> QueryError>,
    table: Result<TablePreview, fn() -> glint_core::data_lens::Error>,
) -> (DataSource, AskedLog, Arc<AtomicUsize>) {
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
                    elapsed: 1.25,
                }),
                Err(failure) => Err(failure()),
            };
            Box::pin(async move { answer })
        }),
        stop: Arc::new(move || {
            stops.fetch_add(1, Ordering::SeqCst);
        }),
        table: Arc::new(move |_| {
            let table = match &table {
                Ok(table) => Ok(table.clone()),
                Err(failure) => Err(failure()),
            };
            Box::pin(async move { table })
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

/// A table read that failed.
///
/// # Errors
///
/// Always: the file isn't a table.
fn no_table() -> Result<TablePreview, fn() -> glint_core::data_lens::Error> {
    Err(|| glint_core::data_lens::Error::NoObjects)
}

fn table_of(columns: &[(&str, ColumnKind)], rows: &[&[&str]]) -> TablePreview {
    TablePreview {
        format: "CSV".into(),
        delimiter: ",".into(),
        columns: columns
            .iter()
            .map(|(name, kind)| TableColumn {
                name: (*name).into(),
                kind: *kind,
            })
            .collect(),
        rows: rows
            .iter()
            .map(|r| r.iter().map(|c| (*c).to_string()).collect())
            .collect(),
        total_rows_sampled: rows.len(),
        truncated: false,
        elapsed_ms: 0.5,
    }
}

fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::settle(cx, "the data", done);
}

fn open_tree(
    cx: &mut TestAppContext,
    path: &str,
    format: DataFormat,
    source: DataSource,
) -> (Entity<DataTree>, VisualTestContext) {
    cx.update(testing::init);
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

fn queried(truncated: bool, error: Option<&str>, elapsed: f64, values: &[u8]) -> glint_core::jq::Queried {
    glint_core::jq::Queried {
        truncated,
        error: error.map(str::to_string),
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

#[test]
fn rows_are_filtered_by_any_cell_and_sorted_by_value_or_by_language() {
    let table = table_of(
        &[("name", ColumnKind::Text), ("size", ColumnKind::Number)],
        &[
            &["b10", "100"],
            &["a2", "9"],
            &["B1", "1000"],
            &["ملف", ""],
            &["a10", "x"],
        ],
    );
    assert_eq!(shown_rows(&table, "", None), [0, 1, 2, 3, 4]);
    assert_eq!(shown_rows(&table, "  B1 ", None), [0, 2], "b10 has b1 in it too");
    assert_eq!(shown_rows(&table, "1000", None), [2]);
    assert_eq!(shown_rows(&table, "ملف", None), [3]);
    assert_eq!(shown_rows(&table, "zzz", None), Vec::<usize>::new());
    // Text: case ignored, digits as numbers (a2 before a10).
    let by_name = shown_rows(&table, "", Some((0, false)));
    let names: Vec<_> = by_name.iter().map(|&i| table.rows[i][0].as_str()).collect();
    assert_eq!(&names[..4], ["a2", "a10", "B1", "b10"]);
    // Numbers by value (9 before 100), an empty cell counting as zero.
    let by_size = shown_rows(&table, "", Some((1, false)));
    assert_eq!(by_size[0], 3, "the empty cell is 0");
    assert_eq!(&by_size[1..3], &[1, 0]);
    assert_eq!(
        shown_rows(&table, "", Some((1, true)))[0],
        4,
        "text after numbers when descending"
    );
}

/// In a column of numbers, every number comes before any text. Text that starts with a digit ("5x") can be there past
/// the first hundred rows, which are all core reads to call a column one of numbers, and the order stays total.
#[test]
fn a_column_of_numbers_with_text_in_it_sorts_its_numbers_first() {
    let table = table_of(&[("size", ColumnKind::Number)], &[&["5x"], &["999"], &["1e3"]]);
    assert_eq!(shown_rows(&table, "", Some((0, false))), [1, 2, 0]);
    assert_eq!(shown_rows(&table, "", Some((0, true))), [0, 2, 1]);
    let cells: Vec<String> = (0..400)
        .map(|i| match i % 3 {
            0 => format!("{}x", i % 10),
            1 => format!("{}", 900 + i),
            _ => format!("{}e3", i % 7),
        })
        .collect();
    let rows: Vec<Vec<&str>> = cells.iter().map(|cell| vec![cell.as_str()]).collect();
    let rows: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let big = table_of(&[("size", ColumnKind::Number)], &rows);
    let sorted: Vec<&str> = shown_rows(&big, "", Some((0, false)))
        .into_iter()
        .map(|i| cells[i].as_str())
        .collect();
    let numbers = sorted.iter().take_while(|cell| cell.parse::<f64>().is_ok()).count();
    assert_eq!(numbers, 400 - 134, "every number before any text");
    let values: Vec<f64> = sorted[..numbers].iter().filter_map(|cell| cell.parse().ok()).collect();
    assert!(values.is_sorted(), "the numbers by value");
    assert!(
        sorted[numbers..].is_sorted_by(|a, b| glint_model::collate::compare_base_numeric(a, b).is_le()),
        "then the text in the language's order"
    );
}

#[gpui_kit::test]
fn the_tree_shows_the_values_and_opens_and_closes_by_click_and_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, asked, _) = fake(Ok(sample()), no_table());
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
    assert_eq!(
        view.read_with(&visual, |v, _| v.selected.clone()).as_deref(),
        Some("0:.tags[0]")
    );
    visual.update(|window, cx| window.press("left", cx));
    visual.run_until_parked();
    assert_eq!(
        view.read_with(&visual, |v, _| v.selected.clone()).as_deref(),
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
    let (source, _, _) = fake(Ok(sample()), no_table());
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
    let (source, _, _) = fake(Ok(docs), no_table());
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
    let (source, _, _) = fake(Ok(big), no_table());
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
fn arabic_keys_and_strings_show_and_a_bad_file_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(true);
    let values = vec![object(vec![("الاسم", text("مرحبا بالعالم")), ("name", text("x"))])];
    let (source, _, _) = fake(Ok(values), no_table());
    let (view, mut visual) = open_tree(cx, "C:\\بيانات\\ملف.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert_eq!(
        rows_of(&view, &visual),
        ["{2}", "\"الاسم\": \"مرحبا بالعالم\"", "name: \"x\""]
    );
    assert!(has(&mut visual, &t!("jq filter")));
    testing::set_rtl(false);

    // A file that can't be read: the reason, and no tree.
    let (source, _, _) = fake(
        Err(|| {
            QueryError::Jq(glint_core::jq::Error::Unreadable {
                format: "JSON".into(),
                error: "expected value at line 1 column 2".into(),
            })
        }),
        no_table(),
    );
    let (view, mut visual) = open_tree(cx, "C:\\data\\bad.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(
        &mut visual,
        "This file can't be read as JSON: expected value at line 1 column 2"
    ));
    assert_eq!(rows_of(&view, &visual), Vec::<String>::new());

    // A file too big for the tree, said the way glint-core says it.
    let (source, _, _) = fake(Err(|| QueryError::Jq(glint_core::jq::Error::TooBig)), no_table());
    let (view, mut visual) = open_tree(cx, "C:\\data\\huge.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(&mut visual, "This file is over 64 MB, too big for the tree."));
}

/// A tree that goes, as the pane moves to another file or Quick Look closes, stops its query under way.
#[gpui_kit::test]
fn a_tree_that_goes_stops_its_query(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, stopped) = fake(Ok(sample()), no_table());
    let (source, _release) = held(source);
    let (view, mut visual) = open_tree(cx, "C:\\data\\project.json", DataFormat::Json, source);
    assert!(view.read_with(&visual, |v, _| v.running));
    assert_eq!(stopped.load(Ordering::SeqCst), 0);
    drop(view);
    visual.update(|window, _| window.remove_window());
    visual.run_until_parked();
    assert_eq!(stopped.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn a_filter_runs_again_and_stop_and_stopped_are_handled(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, asked, stopped) = fake(Ok(sample()), no_table());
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
    let (source, _, _) = fake(Err(|| QueryError::Jq(glint_core::jq::Error::Stopped)), no_table());
    let (view, mut visual) = open_tree(cx, "C:\\data\\slow.json", DataFormat::Json, source);
    ready_tree(&view, &mut visual);
    assert!(has(&mut visual, "Stopped."));
}

#[gpui_kit::test]
fn a_filter_without_jaq_offers_to_install_it_and_runs_again_once_it_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let missing = || {
        QueryError::Jq(glint_core::jq::Error::Jaq(glint_core::tools::Error::NotInstalled(
            "jaq",
        )))
    };
    let (mut source, asked, _) = fake(Err(missing), no_table());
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

#[gpui_kit::test]
fn the_table_shows_its_rows_and_filters_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let table = table_of(
        &[
            ("name", ColumnKind::Text),
            ("size", ColumnKind::Number),
            ("done", ColumnKind::Boolean),
        ],
        &[
            &["alpha", "10", "true"],
            &["beta", "2", "false"],
            &["غاما", "300", "true"],
        ],
    );
    let (source, _, _) = fake(Ok(vec![]), Ok(table));
    cx.update(testing::init);
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TableViewer::with_source(&entry_of("C:\\data\\sheet.csv"), &source, window, cx))
    });
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.load, TableLoad::Ready { .. }))
    });
    frames(&mut visual);
    assert!(has(&mut visual, "CSV"));
    assert!(has(&mut visual, "3 columns · 3 rows"));
    assert_eq!(view.read_with(&visual, |v, cx| v.shown_cells(cx).len()), 3);
    assert!(has(&mut visual, "غاما"), "Arabic cells show");
    // Filtering by any cell narrows the rows and the counts.
    visual.update(|window, cx| {
        let filter = view.read(cx).filter.clone();
        filter.update(cx, |f, cx| f.focus(window, cx));
        window.input("bet", cx);
    });
    frames(&mut visual);
    assert_eq!(
        view.read_with(&visual, TableViewer::shown_cells),
        vec![vec!["beta".to_string(), "2".to_string(), "false".to_string()]]
    );
    assert!(has(&mut visual, "3 columns · 1 of 3 rows"));
    // Raw text on offer: the button flips and the file's text takes the grid's place.
    assert!(has(&mut visual, "Raw") || has(&mut visual, "table-raw"));
    visual.update(|window, cx| window.click("table-raw", cx));
    frames(&mut visual);
    assert!(view.read_with(&visual, |v, _| v.showing_raw && v.raw.is_some()));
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
    // The worker that reads a file is Glint itself, which no test runs in: the values are a fake's.
    tree.update(&mut env.visual, |tree, cx| {
        tree.source = fake(Ok(sample()), no_table()).0;
        tree.query(cx);
    });
    env.until("the values are there", |env| {
        tree.read_with(&env.visual, |tree, _| !tree.running && !tree.rows.is_empty())
    });
    env.focus(&tree);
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

#[gpui_kit::test]
fn in_quick_look_escape_clears_the_jq_filter_and_the_next_one_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("a.json", br#"{"name": "glint"}"#)]);
    env.select("a.json");
    env.look();
    let tree = env.looked_as::<DataTree>();
    let typed = tree.read_with(&env.visual, |tree, _| tree.typed.clone());
    env.focus(&typed);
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

#[gpui_kit::test]
fn in_quick_look_a_tables_filter_is_typed_in_and_the_page_keys_still_page_the_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    let mut csv = String::from("name,city\n");
    for row in 0..200 {
        writeln!(csv, "row {row},city {row}").expect("a string takes any text");
    }
    env.open_files("data", &[("a.csv", csv.as_bytes())]);
    env.select("a.csv");
    env.look();
    let table = env.looked_as::<TableViewer>();
    let filter = table.read_with(&env.visual, |table, _| table.filter.clone());
    let first_row = |env: &Env| {
        table.read_with(&env.visual, |table, cx| match &table.load {
            TableLoad::Ready { grid, .. } => grid.read(cx).visible_range().rows().start,
            TableLoad::Waiting(_) | TableLoad::Failed(_) => panic!("the table is shown"),
        })
    };
    env.focus(&filter);
    env.press("pagedown");
    env.settle();
    assert!(first_row(&env) > 0, "Page Down in the filter box pages the rows");
    env.type_in("row 199");
    env.settle();
    let cells = |env: &Env| table.read_with(&env.visual, TableViewer::shown_cells);
    assert_eq!(cells(&env), [["row 199", "city 199"]]);
    env.press("escape");
    env.settle();
    assert_eq!(
        cells(&env).len(),
        200,
        "Escape clears the filter, and every row is back"
    );
    assert_eq!(env.looked_at().as_deref(), Some("a.csv"));
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

#[gpui_kit::test]
fn the_table_header_trades_the_filter_for_the_text_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let (source, _, _) = fake(Ok(vec![]), Ok(table_of(&[("name", ColumnKind::Text)], &[&["alpha"]])));
    cx.update(testing::init);
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TableViewer::with_source(&entry_of("C:\\data\\sheet.csv"), &source, window, cx))
    });
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.load, TableLoad::Ready { .. }))
    });
    frames(&mut visual);
    assert!(has(&mut visual, "Filter rows…"));
    assert!(has(&mut visual, "Raw"));
    // With the file's text in the grid's place, the filter box goes and the button offers the table again.
    visual.update(|window, cx| window.click("table-raw", cx));
    frames(&mut visual);
    assert!(!has(&mut visual, "Filter rows…"));
    assert!(!has(&mut visual, "Raw"));
    assert!(has(&mut visual, "Table"));
    // And back.
    visual.update(|window, cx| window.click("table-raw", cx));
    frames(&mut visual);
    assert!(has(&mut visual, "Filter rows…"));
    assert!(has(&mut visual, "Raw"));
}

#[gpui_kit::test]
fn a_long_table_only_draws_its_visible_rows_and_says_it_is_a_sample(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let rows: Vec<Vec<String>> = (0..20_000).map(|i| vec![format!("row {i}"), i.to_string()]).collect();
    let mut table = table_of(&[("name", ColumnKind::Text), ("n", ColumnKind::Number)], &[]);
    table.total_rows_sampled = rows.len();
    table.rows = rows;
    table.truncated = true;
    let (source, _, _) = fake(Ok(vec![]), Ok(table));
    cx.update(testing::init);
    let (mut visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| TableViewer::with_source(&entry_of("C:\\data\\big.csv"), &source, window, cx))
    });
    settle(&mut visual, |cx| {
        view.read_with(cx, |v, _| matches!(v.load, TableLoad::Ready { .. }))
    });
    frames(&mut visual);
    assert!(has(
        &mut visual,
        &format!("2 columns · at least {} rows", format_count(20_000))
    ));
    assert!(has(
        &mut visual,
        &format!(
            "Showing the first {} rows sampled from the file header.",
            format_count(20_000)
        )
    ));
    // Far fewer rows are in the tree of elements than the file has.
    let drawn = visual.update(|window, _| window.find_all_by_role(Role::Row).len());
    assert!(drawn < 200, "{drawn} rows drawn");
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
        IconName::Table2,
        IconName::FileCode,
        IconName::Search,
        IconName::Hash,
        IconName::ToggleLeft,
        IconName::Type,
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
    assert_eq!(draw::values_said(1, false, "read", "3"), "1 value · read in 3 ms");
    assert_eq!(
        draw::values_said(1204, true, "jaq", "12"),
        "1,204 values (stopped there: there were more) · jaq in 12 ms"
    );
    let (said, two) = speaking(Language::Ar, || {
        (draw::values_said(2, false, "jaq", "3"), plural(2, "value"))
    });
    assert!(said.contains(&two), "{said}");
    let (pseudo, values) = speaking(Language::Pseudo, || {
        (draw::values_said(3, false, "jaq", "3"), plural(3, "value"))
    });
    assert!(pseudo.starts_with(&format!("[{values} · ")), "{pseudo}");
}
