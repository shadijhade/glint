//! Tests "Convert…".

use super::*;

/// The text of a file that was made.
fn text(window: &Window, name: &str) -> String {
    window.around.files.borrow().text(&at(name))
}

fn has(window: &Window, name: &str) -> bool {
    window.around.files.borrow().has(&at(name))
}

/// Whether the plugin hasn't had the page closed.
fn is_open(page: &Page) -> bool {
    let told = page.window.glint.told.borrow();
    !told
        .iter()
        .any(|(method, params)| method == "close" && params["page"] == page.number)
}

#[test]
fn a_file_with_one_table_becomes_a_file_beside_it_and_the_page_closes() {
    let window = window(&[("prices.csv", PRICES)]);
    let page = run(&window, CONVERT, &["prices.csv"]);
    assert!(page.says("The new file goes beside the old one."));
    // Nobody needs a CSV file of a CSV file.
    assert_eq!(page.held("format"), json!("json"));
    page.press("Convert");
    assert_eq!(
        text(&window, "prices.json"),
        "[\n{\"id\":1,\"price\":2.5},\n{\"id\":2,\"price\":10}\n]\n"
    );
    assert_eq!(page.notices(), ["The file is made"]);
    assert!(!is_open(&page));
}

#[test]
fn all_tables_of_a_database_go_into_a_folder_and_views_only_if_they_are_ticked() {
    let window = window(&[("shop.db", SHOP)]);
    let page = run(&window, CONVERT, &["shop.db"]);
    assert_eq!(
        rows_in(&page),
        json!([
            ["settings", 0],
            ["customers", 4],
            ["orders", 5],
            ["totals", null],
            ["faulty", null]
        ])
    );
    assert!(page.says("The tables of a file go into a new folder beside it, each as a file of its own."));
    page.press("Convert");
    let made = window.around.files.borrow().paths();
    let mut made: Vec<&str> = made
        .iter()
        .filter_map(|path| path.strip_prefix("C:\\data\\shop\\"))
        .collect();
    made.sort_unstable();
    assert_eq!(made, ["customers.csv", "orders.csv", "settings.csv"]);
    assert_eq!(text(&window, "shop\\settings.csv"), "name,value\r\n");
    assert_eq!(
        text(&window, "shop\\orders.csv").split("\r\n").nth(1),
        Some("10,1,2026-10-01,1200.5,")
    );
    assert_eq!(page.notices(), ["3 files are made"]);
}

#[test]
fn a_table_that_cant_be_read_is_named_with_the_reason_and_the_others_are_made() {
    let window = window(&[("shop.db", SHOP)]);
    let page = run(&window, CONVERT, &["shop.db"]);
    page.list_of("table").tick(3);
    page.list_of("table").tick(4);
    page.press("Convert");
    assert!(is_open(&page) && page.says("4 of 5 files are made"));
    assert_eq!(
        rows_below(&page, &["Table", "What is wrong"]),
        json!([[
            "faulty",
            "The view “faulty” can't be read. There is no function “soundex”"
        ]])
    );
    assert_eq!(
        text(&window, "shop\\totals.csv"),
        "name,total\r\nAda,1205.75\r\nBob,100.0\r\nCem,7.0\r\n"
    );
}

#[test]
fn one_of_several_tables_has_the_names_of_the_file_and_the_table_in_the_persons_way() {
    let about = json!({ "region": "de-DE", "decimal": "," });
    let window = window_in(about, &[("notes.db", NOTES), ("prices.csv", PRICES)]);
    let page = run(&window, CONVERT, &["notes.db"]);
    page.fill("format", "excel");
    page.press("Convert");
    // Windows doesn't allow all that is in the name of the table, and Excel wants a mark and other separators.
    assert_eq!(
        text(&window, "notes to do_ now.csv"),
        "\u{feff}id;text\r\n1;Write\r\n2;Read\r\n"
    );
    // The format is there the next time, unless the file has that type already.
    assert_eq!(run(&window, ASK, &["prices.csv"]).held("format"), json!("excel"));
    assert_eq!(run(&window, CONVERT, &["prices.csv"]).held("format"), json!("json"));
    assert_eq!(window.kept("format"), json!("excel"));
}

#[test]
fn several_files_are_converted_at_once_and_nothing_is_written_over() {
    let files: [(&str, &[u8]); 4] = [
        ("prices.csv", PRICES),
        ("days.csv", b"day\n2026-10-01\n"),
        ("bad.db", b"nothing"),
        ("prices.json", b"mine"),
    ];
    let window = window(&files);
    let page = run(&window, CONVERT, &["prices.csv", "days.csv", "bad.db"]);
    assert_eq!(
        rows_below(&page, &["File", "What to know"]),
        json!([["bad.db", "This is no SQLite database"]])
    );
    let file = |name: &str| json!({ "file": name, "isFolder": false, "path": at(name) });
    assert_eq!(
        rows_below(&page, &["Table", "File", "Rows"]),
        json!([["prices", file("prices.csv"), 2], ["days", file("days.csv"), 1]])
    );
    assert!(page.says("The new files go beside the old ones."));
    page.press("Convert");
    assert_eq!(text(&window, "days.json"), "[\n{\"day\":\"2026-10-01\"}\n]\n");
    assert_eq!(text(&window, "prices.json"), "mine");
    assert!(text(&window, "prices (2).json").starts_with('['));
}

#[test]
fn converting_can_be_stopped_and_finished_files_stay() {
    let long = format!("n,part\n{}", lines(5000, |n| format!("{n},x")));
    let window = window(&[("days.csv", b"day\n2026-10-01\n"), ("long.csv", long.as_bytes())]);
    let page = run(&window, CONVERT, &["days.csv", "long.csv"]);
    window.glint.stops_at(2.0);
    page.starts("Convert");
    assert!(has(&window, "days.json") && !has(&window, "long.json"));
    assert!(
        is_open(&page) && page.says("1 of 2 files are made"),
        "{:?}",
        page.texts()
    );
}
