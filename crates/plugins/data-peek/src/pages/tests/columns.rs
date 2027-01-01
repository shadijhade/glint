//! Tests the preview "Columns".

use super::*;
use std::fmt::Write as _;

const PEOPLE: &[u8] = b"name,city,age,joined
Ada,Oslo,36,2024-05-01
Bob,Rome,41,2025-01-15
Cem,Oslo,,2025-01-15
Dora,Oslo,29,2026-02-28
";

const FREQUENT: &str = "Most frequent values of";

/// What the bars on a page stand for, and how often that is there.
fn bars_in(page: &Page) -> Json {
    let bars = page.blocks().iter().find_map(|block| block["bars"].as_array().cloned());
    bars.into_iter().flatten().map(|bar| json!([bar[0], bar[1]])).collect()
}

#[test]
fn each_column_has_its_type_its_empty_places_its_limits_and_its_mean() {
    let page = preview("columns", "people.csv", PEOPLE);
    let facts = json!([
        ["name", "text", 0, 4, "Ada", "Dora", null],
        ["city", "text", 0, 2, "Oslo", "Rome", null],
        ["age", "integer", 1, 3, 29, 41, 35.3333],
        ["joined", "date", 0, 3, "2024-05-01", "2026-02-28", null],
    ]);
    assert_eq!(rows_in(&page), facts);
    assert!(page.says("All 4 rows are counted."));
}

#[test]
fn the_most_frequent_values_are_those_of_the_column_that_has_the_fewest_until_another_is_chosen() {
    let page = preview("columns", "people.csv", PEOPLE);
    assert_eq!(choices_in(&page, FREQUENT), ["name", "city", "age", "joined"]);
    assert_eq!(
        (page.held(FREQUENT), bars_in(&page)),
        (json!("1"), json!([["Oslo", 3]]))
    );
    page.fill(FREQUENT, "3");
    assert_eq!(bars_in(&page), json!([["2025-01-15", 2]]));
    // A double click on the facts about a column does the same.
    page.list("facts about people").open(0);
    assert_eq!(page.held(FREQUENT), json!("0"));
    assert!(page.says("No value is in it more than once"));
}

#[test]
fn another_table_can_be_chosen_and_a_view_that_cant_be_read_says_why() {
    let page = preview("columns", "shop.db", SHOP);
    assert_eq!(
        choices_in(&page, "Table"),
        ["settings", "customers", "orders", "totals (view)", "faulty (view)"]
    );
    assert!(page.says("All 4 rows are counted."));
    page.fill("Table", "2");
    let rows = rows_in(&page);
    assert_eq!(rows[3], json!(["total", "REAL", 0, 5, 0.75, 1200.5, 262.7]));
    // The mean of numbers that only name something says nothing.
    assert_eq!(rows[0], json!(["id", "INTEGER", 0, 5, "10", "14", null]));
    page.fill("Table", "4");
    assert!(page.says("The view “faulty” can't be read. There is no function “soundex”"));
    page.fill("Table", "0");
    assert!(page.says("There are no rows in it."));
    assert_eq!(page.buttons(), [""; 0]);
}

/// 100,500 rows as JSON lines. A long text stands before the last ones, and these have a column that no other row has.
fn long() -> Vec<u8> {
    let mut lines = String::new();
    for n in 0..100_500 {
        let _ = match n {
            100_000 => writeln!(lines, r#"{{"n":{n},"text":"{}"}}"#, "x".repeat(5 << 20)),
            n if n < 100_000 => writeln!(lines, r#"{{"n":{n}}}"#),
            n => writeln!(lines, r#"{{"n":{n},"late":true}}"#),
        };
    }
    lines.into_bytes()
}

#[test]
fn of_a_long_table_the_first_100_000_rows_are_counted_and_all_once_the_person_wants_that() {
    let page = preview("columns", "a.jsonl", &long());
    assert!(page.says("The first 100,000 rows are counted."));
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(1));
    // It can be stopped, and what is known by then stays.
    page.window.glint.stops_at(1.0);
    let call = page.starts("Count all rows");
    assert!(page.window.glint.answered.borrow().contains_key(&call));
    assert!(!page.texts().iter().any(|text| text.starts_with("All")));
    assert_eq!(page.buttons(), ["Count all rows"]);
    page.press("Count all rows");
    assert!(page.says("All 100,500 rows are counted."));
    let rows = rows_in(&page);
    assert_eq!(rows[0], json!(["n", "integer", 0, 100_500, 0, 100_499, 50_249.5]));
    assert_eq!(rows[2], json!(["late", "boolean", 100_001, 1, true, true, null]));
    assert_eq!(page.buttons(), [""; 0]);
}

#[test]
fn the_first_100_of_too_many_columns_have_their_facts() {
    let page = preview("columns", "a.parquet", WIDE);
    let facts: Vec<Json> = (0..100)
        .map(|n| json!([format!("c{n}"), "int32", 0, 3, n, n + 5, n + 2]))
        .collect();
    assert_eq!(rows_in(&page), json!(facts));
    assert!(page.says("These are the first 100 of 130 columns"));
    assert!(page.says("All 3 rows are counted."));
}

#[test]
fn what_cant_be_read_says_why_beside_what_was_counted() {
    let page = preview("columns", "a.parquet", BROKEN_COLUMN);
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(16));
    assert!(page.says("These are the first 16 of 40 columns"));
    assert!(page.says("The file is broken, or a part of it is missing"));
    let mut broken = SHOP.to_vec();
    broken[3 * 512..4 * 512].fill(0xff);
    let page = preview("columns", "shop.db", &broken);
    page.fill("Table", "2");
    assert!(page.says("The file is broken, or a part of it is missing"));
    assert_eq!(page.buttons(), [""; 0]);
}
