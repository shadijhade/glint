//! Tests "Ask with SQL…", with SQL.

use super::*;

const QUESTION: &str = "question";

/// Asks a question on the page.
fn ask(page: &Page, question: &str) {
    page.fill(QUESTION, question);
    page.press("Ask");
}

#[test]
fn the_page_begins_with_a_question_that_makes_sense_and_answers_others() {
    let window = window(&[("shop.db", SHOP)]);
    let page = run(&window, ASK, &["shop.db"]);
    assert_eq!(page.held(QUESTION), json!("SELECT * FROM customers LIMIT 100"));
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(4));
    assert_eq!(
        (page.fact("orders"), page.fact("totals")),
        (json!("id, customer, day, total, note"), json!("name, total"))
    );
    assert_eq!(
        page.fact("faulty"),
        json!("The view “faulty” can't be read. There is no function “soundex”")
    );
    ask(
        &page,
        "SELECT note, count(*) AS n FROM orders GROUP BY note ORDER BY n DESC, note",
    );
    assert_eq!(
        rows_below(&page, &["note", "n"]),
        json!([[null, 2], ["gift", 2], ["late", 1]])
    );
    assert!(page.texts().iter().any(|text| text.starts_with("3 rows in ")));
    // The page keeps what was asked, but not what it has asked itself.
    assert_eq!(
        choices_in(&page, "Earlier questions"),
        ["SELECT note, count(*) AS n FROM orders GROUP BY note ORDER BY n DESC, note"]
    );
}

#[test]
fn a_mistake_is_named_with_its_place_and_the_question_stays() {
    let window = window(&[("shop.db", SHOP)]);
    let page = run(&window, ASK, &["shop.db"]);
    ask(&page, "SELECT id,\n\tnme FROM customers");
    assert!(page.says("There is no column “nme”. There are id, name, city"));
    assert!(page.says("Line 2, character 2:") && page.says("```sql\n\tnme FROM customers\n\t^\n```"));
    assert_eq!(rows_in(&page), Json::Null);
    assert_eq!(page.held(QUESTION), json!("SELECT id,\n\tnme FROM customers"));
    assert_eq!(page.lists(), [""; 0]);
    // What is wrong only while the rows are read has no place.
    ask(&page, "SELECT json_extract('{', '$.a') FROM customers");
    assert!(page.says("“{” is no JSON"));
}

#[test]
fn an_answer_is_saved_with_all_of_its_rows() {
    let rows = lines(3000, |n| n.to_string());
    let window = window(&[("numbers.csv", format!("n\n{rows}").as_bytes())]);
    let page = run(&window, ASK, &["numbers.csv"]);
    ask(&page, "SELECT n * 2 AS twice FROM numbers");
    // Only the first thousand are shown.
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(1000));
    assert!(page.texts().iter().any(|text| text.starts_with("3,000 rows in ")));
    page.fill("format", "tsv");
    page.press("Save");
    assert!(page.says("“numbers answer.tsv” is saved"), "{:?}", page.texts());
    let made = window.around.files.borrow().text(&at("numbers answer.tsv"));
    assert_eq!((made.lines().count(), made.lines().last()), (3001, Some("5998")));
}

#[test]
fn earlier_questions_are_kept_for_each_file_and_can_be_asked_again() {
    let keeps = json!([
        { "paths": at("shop.db"), "questions": ["SELECT 1 AS\n  one", "SELECT 2 AS two"] },
        { "paths": at("other.db"), "questions": ["SELECT 3"] },
    ]);
    let window = window(&[("shop.db", SHOP)]);
    window.glint.store.borrow_mut().insert("questions".into(), keeps);
    let page = run(&window, ASK, &["shop.db"]);
    // What the page asks itself stands before them, as nobody can choose what is chosen.
    let all = [
        "SELECT * FROM customers LIMIT 100",
        "SELECT 1 AS one",
        "SELECT 2 AS two",
    ];
    assert_eq!(choices_in(&page, "Earlier questions"), all);
    assert_eq!(page.held("Earlier questions"), json!(all[0]));
    page.fill("Earlier questions", "SELECT 2 AS two");
    assert_eq!(
        (rows_in(&page), page.held(QUESTION)),
        (json!([[2]]), json!("SELECT 2 AS two"))
    );
    let questions = ["SELECT 2 AS two", "SELECT 1 AS\n  one"];
    let kept = window.kept("questions");
    assert_eq!(kept[0], json!({ "paths": at("shop.db"), "questions": questions }));
    assert_eq!(kept[1]["paths"], json!(at("other.db")));
    assert_eq!(
        choices_in(&page, "Earlier questions"),
        ["SELECT 2 AS two", "SELECT 1 AS one"]
    );
    // A question with a mistake isn't kept, and neither is a very long one.
    ask(&page, "SELECT x");
    ask(&page, &format!("SELECT '{}' AS long", "x".repeat(2000)));
    assert_eq!(window.kept("questions")[0]["questions"], json!(questions));
}

#[test]
fn several_files_answer_one_question() {
    let other = b"id,name\n1,Ada\n9,Zoe\n";
    let window = window(&[("shop.db", SHOP), ("customers.csv", other), ("bad.db", b"nothing")]);
    let page = run(&window, ASK, &["shop.db", "customers.csv", "bad.db"]);
    assert_eq!(
        rows_below(&page, &["File", "What to know"]),
        json!([["bad.db", "This is no SQLite database"]])
    );
    // Two tables have the same name, so that of the file stands before it.
    assert_eq!(
        (page.fact("shop.customers"), page.fact("customers.customers")),
        (json!("id, name, city"), json!("id, name"))
    );
    ask(
        &page,
        "SELECT b.name FROM customers.customers b LEFT JOIN shop.customers a ON a.id = b.id WHERE a.id IS NULL",
    );
    assert_eq!(rows_in(&page), json!([["Zoe"]]));
}

#[test]
fn a_question_is_asked_while_the_page_still_reads_its_own() {
    let rows = lines(400_000, |n| n.to_string());
    let window = window(&[("long.csv", format!("n\n{rows}").as_bytes())]);
    let page = window.begin(ASK, &[&at("long.csv")]);
    window.glint.settle();
    ask(&page, "SELECT max(n) AS most FROM long");
    assert_eq!(rows_in(&page), json!([[399_999]]));
    // A question can be stopped, and another one asked then.
    page.fill(QUESTION, "SELECT count(*) FROM long a, long b");
    window.glint.stops_at(0.0);
    page.starts("Ask");
    ask(&page, "SELECT 5 AS five");
    assert_eq!(rows_in(&page), json!([[5]]));
}

#[test]
fn a_question_that_is_nested_deeply_is_answered_or_refused() {
    let window = window(&[("one.csv", b"n\n1\n")]);
    let page = run(&window, ASK, &["one.csv"]);
    let nested = |begin: &str, end: &str, times: usize| {
        format!("SELECT {}n{} AS x FROM one", begin.repeat(times), end.repeat(times))
    };
    for question in [
        nested("(", ")", 95),
        nested("-(", ")", 45),
        nested("NOT ", "", 95),
        nested("", " + n", 990),
        nested("", " AND n = 1", 990),
        nested("abs(", ")", 95),
        nested("CASE WHEN n THEN ", " END", 95),
        nested("(SELECT ", ")", 95),
        nested("(SELECT max(n) FROM one WHERE n = ", ")", 20),
        nested("n IN (SELECT n FROM one WHERE ", ")", 40),
        format!("SELECT * FROM {}one{}", "(SELECT * FROM ".repeat(90), ")".repeat(90)),
        format!("SELECT * FROM one{}", " UNION ALL SELECT * FROM one".repeat(400)),
    ] {
        ask(&page, &question);
        assert!(rows_in(&page).is_array(), "{question}: {:?}", page.texts());
    }
    for question in [
        nested("(", ")", 5000),
        nested("NOT ", "", 5000),
        nested("", " + n", 5000),
    ] {
        ask(&page, &question);
        assert!(
            page.texts().iter().any(|text| text.starts_with("More than ")),
            "{:?}",
            page.texts()
        );
    }
}
