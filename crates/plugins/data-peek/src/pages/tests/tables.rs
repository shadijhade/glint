//! Tests the preview "Tables".

use super::*;

#[test]
fn a_database_shows_its_first_table_that_has_rows_and_which_others_there_are() {
    let page = preview("tables", "shop.db", SHOP);
    assert_eq!(page.held("Table"), json!("1"));
    assert_eq!(
        choices_in(&page, "Table"),
        [
            "settings (0 rows)",
            "customers (4 rows)",
            "orders (5 rows)",
            "totals (view)",
            "faulty (view)"
        ]
    );
    let customers = json!([
        ["1", "Ada", "Oslo"],
        ["2", "Bob", "Rome"],
        ["3", "Cem", "Oslo"],
        ["4", "Dora", null]
    ]);
    assert_eq!(rows_below(&page, &["id", "name", "city"]), customers);
    assert_eq!(
        rows_below(&page, &["Name", "Type"]),
        json!([["id", "INTEGER"], ["name", "TEXT"], ["city", "TEXT"]])
    );
    for (name, value) in [("Rows", json!(4)), ("Columns", json!(3)), ("Kind", json!("SQLite"))] {
        assert_eq!(page.fact(name), value, "{name}");
    }
}

#[test]
fn another_table_is_shown_when_it_is_chosen_and_a_view_is_worked_out_then() {
    let page = preview("tables", "shop.db", SHOP);
    page.fill("Table", "3");
    assert_eq!(rows_in(&page), json!([["Ada", 1205.75], ["Bob", 100], ["Cem", 7]]));
    assert_eq!(choices_in(&page, "Table")[3], "totals (3 rows)");
    page.fill("Table", "0");
    assert!(page.says("There are no rows in it."));
    assert_eq!(rows_in(&page), json!([["name", "TEXT"], ["value", "TEXT"]]));
}

#[test]
fn a_view_that_cant_be_read_says_why_and_the_others_are_still_there() {
    let page = preview("tables", "shop.db", SHOP);
    page.fill("Table", "4");
    assert!(page.says("The view “faulty” can't be read. There is no function “soundex”"));
    page.fill("Table", "2");
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(5));
}

#[test]
fn a_double_click_on_a_row_shows_all_of_its_values() {
    let long = vec!["a long text"; 100].join(" ");
    let page = preview("tables", "a.csv", format!("id,text\n1,{long}\n2,\n").as_bytes());
    assert_eq!(rows_in(&page)[0][1], json!(format!("{}…", "a long text ".repeat(25))));
    assert!(page.says("Double-click a row to see all of it."));
    page.list("rows of a").open(0);
    assert_eq!(page.fact("text"), json!(long));
    page.list("rows of a").open(1);
    assert_eq!((page.fact("id"), page.fact("text")), (json!("2"), Json::Null));
    assert!(
        page.texts()
            .iter()
            .any(|text| text.starts_with("Without a value") && text.ends_with("text"))
    );
}

#[test]
fn only_the_first_100_rows_and_columns_are_shown_with_how_many_there_are() {
    let rows = lines(250, |n| n.to_string());
    let page = preview("tables", "a.csv", format!("n\n{rows}").as_bytes());
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(100));
    assert_eq!((page.fact("Rows"), page.fact("Kind")), (json!(250), json!("CSV")));
    let page = preview("tables", "a.parquet", WIDE);
    assert_eq!(rows_in(&page)[0].as_array().map(Vec::len), Some(100));
    assert!(page.says("These are the first 100 of 130 columns"));
    assert_eq!(rows_below(&page, &["Name", "Type"]).as_array().map(Vec::len), Some(130));
}

#[test]
fn where_a_column_cant_be_read_the_page_has_some_of_those_before_it() {
    let page = preview("tables", "a.parquet", BROKEN_COLUMN);
    let texts: Vec<String> = (0..16).map(|n| format!("text {n}.")).collect();
    assert_eq!(rows_in(&page)[0], json!(texts));
    assert!(page.says("These are the first 16 of 40 columns"));
    assert!(page.says("The file is broken, or a part of it is missing"));
    assert_eq!(rows_below(&page, &["Name", "Type"]).as_array().map(Vec::len), Some(40));
}

#[test]
fn ids_and_years_have_no_groups_of_digits_and_long_numbers_keep_all_of_theirs() {
    let page = preview("tables", "a.parquet", NUMBERS);
    assert_eq!(
        rows_in(&page),
        json!([["1234567", "2026", 1_234_567, "9007199254740993"]])
    );
    assert_eq!(
        (page.fact("Groups of rows"), page.fact("Kind")),
        (json!(1), json!("Parquet"))
    );
}

#[test]
fn a_file_that_breaks_off_shows_the_rows_that_can_be_read() {
    let mut broken = SHOP.to_vec();
    // The fourth page of 512 bytes has the orders.
    broken[3 * 512..4 * 512].fill(0xff);
    let page = preview("tables", "shop.db", &broken);
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(4));
    page.fill("Table", "2");
    assert!(page.says("The file is broken, or a part of it is missing"));
}

#[test]
fn a_file_that_is_no_database_is_said_to_be_none() {
    let random: Vec<u8> = (0..8192_u32)
        .map(|n| u8::try_from(n.wrapping_mul(2_654_435_761) >> 24).unwrap_or(0))
        .collect();
    for (name, bytes, why) in [
        ("notes.db", &b"Dear diary"[..], "This is no SQLite database"),
        ("empty.sqlite", b"", "There is nothing in this file"),
        (
            "secret.db",
            &random,
            "This SQLite database is encrypted, or it is something else",
        ),
        ("a.parquet", b"PAR", "This is no Parquet file"),
        ("half.db", &SHOP[..60], "The file is broken, or a part of it is missing"),
    ] {
        let page = window(&[(name, bytes)]).begin_preview("tables", &at(name));
        page.window.glint.settle();
        assert_eq!(page.failed(page.number), why, "{name}");
    }
    assert_eq!(
        rows_in(&preview("tables", "tiny.db", NOTES)).as_array().map(Vec::len),
        Some(2)
    );
}
