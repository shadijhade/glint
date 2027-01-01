//! Tests what an agent has to answer a question in the person's own words, and what becomes of it.

use super::*;
use glint_plugin::test::At;
use std::cell::{Cell, RefCell};
use std::future::Future;
use std::rc::Rc;

const WORDS: &str = "words";
const CLAUDE: &str = "Ask Claude Code";

/// What the agent was told, one after the other.
type Told = Rc<RefCell<Vec<String>>>;

/// The page on these files, with two agents that do the same.
fn open<F>(files: &[(&str, &[u8])], does: impl Fn(String, At) -> F + Clone + 'static) -> Page
where
    F: Future<Output = Result<String, String>> + 'static,
{
    let window = window(files);
    window.glint.agents.add("claude", "Claude Code", does.clone());
    window.glint.agents.add("other", "Another", does);
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    run(&window, ASK, &names)
}

/// Uses tools one after another, and keeps what they say.
async fn calls(told: Told, at: At, tools: Vec<(&'static str, Json)>) {
    for (tool, input) in tools {
        let said = at.call(tool, input).await.unwrap_or_else(|why| panic!("{tool}: {why}"));
        told.borrow_mut().push(said);
    }
}

fn sql(question: &str) -> Json {
    json!({ "sql": question })
}

#[test]
fn an_agent_looks_at_the_tables_tries_a_question_and_answers_one_on_the_page() {
    let told = Told::default();
    let keeps = Rc::clone(&told);
    let page = open(&[("shop.db", SHOP)], move |_, at| {
        let told = Rc::clone(&keeps);
        async move {
            let tools = vec![
                ("look", json!({})),
                ("query", sql("SELECT name, city FROM customers WHERE city <> 'Rome'")),
                ("answer", sql("SELECT count(*) AS orders FROM orders")),
            ];
            calls(told, at, tools).await;
            Ok("There are **5** orders.".into())
        }
    });
    assert!(!page.can(CLAUDE));
    page.fill(WORDS, "How many orders are there?");
    page.press(CLAUDE);
    let told = told.borrow();
    assert!(
        told[0]
            .contains("customers:\nid INTEGER, name TEXT, city TEXT\n1, \"Ada\", \"Oslo\"\n2, \"Bob\", \"Rome\"\n\n"),
        "{}",
        told[0]
    );
    assert!(told[0].contains("\nfaulty: The view “faulty” can't be read. There is no function “soundex”\n"));
    // Only the columns of a view are told, as its rows would have to be worked out.
    assert!(told[0].contains("\ntotals:\nname TEXT, total\n\n"), "{}", told[0]);
    let (_, today) = told[0].rsplit_once("\n\nToday is ").expect("it says the day");
    let (day, rest) = today.split_at(10);
    assert!(day.starts_with("20") && day.matches('-').count() == 2, "{day}");
    assert_eq!(rest, ". This stands on the page:\nSELECT * FROM customers LIMIT 100");
    assert_eq!(told[1], "name, city\n\"Ada\", \"Oslo\"\n\"Cem\", \"Oslo\"");
    assert_eq!(told[2], "The person sees it now, with 1 rows");
    assert_eq!(page.held("question"), json!("SELECT count(*) AS orders FROM orders"));
    assert!(page.says("There are **5** orders."));
    assert_eq!(rows_in(&page), json!([[5]]));
    assert_eq!(
        choices_in(&page, "Earlier questions"),
        ["SELECT count(*) AS orders FROM orders"]
    );
    // What the person asks in SQL then is another matter.
    page.fill("question", "SELECT 1");
    page.press("Ask");
    assert!(!page.says("There are **5** orders."));
    assert_eq!(page.window.glint.agents.asked.borrow().len(), 1);
}

#[test]
fn what_is_wrong_is_told_to_the_agent_with_its_place_and_the_page_stays_as_it_was() {
    let told = Told::default();
    let keeps = Rc::clone(&told);
    let page = open(&[("shop.db", SHOP)], move |_, at| {
        let told = Rc::clone(&keeps);
        async move {
            let wrong = [
                "SELECT '😀', nam FROM customers",
                "SELEC 1",
                "SELECT abs('x', 2)",
                "SELECT json_extract('{', '$')",
            ];
            let mut tools: Vec<(&str, Json)> = Vec::new();
            for question in wrong {
                tools.extend([("query", sql(question)), ("answer", sql(question))]);
            }
            tools.push(("query", sql("SELECT * FROM customers WHERE id > 100")));
            calls(told, at, tools).await;
            Ok("It isn't there.".into())
        }
    });
    page.fill("question", "SELECT name FROM customers");
    page.press("Ask");
    page.fill(WORDS, "What is it?");
    page.press(CLAUDE);
    let told = told.borrow();
    assert_eq!(
        told[0],
        "There is no column “nam”. There are id, name, city (character 14)"
    );
    for (query, answer) in [(0, 1), (2, 3), (4, 5), (6, 7)] {
        assert_eq!(told[query], told[answer]);
    }
    assert_eq!((&*told[6], &*told[8]), ("“{” is no JSON", "There are no such rows"));
    assert_eq!(page.held("question"), json!("SELECT name FROM customers"));
    assert_eq!(rows_in(&page).as_array().map(Vec::len), Some(4));
    assert!(page.says("It isn't there."));
}

#[test]
fn enter_asks_what_is_new_and_a_question_to_the_same_agent_goes_on() {
    let is_broken = Rc::new(Cell::new(true));
    let breaks = Rc::clone(&is_broken);
    let page = open(&[("shop.db", SHOP)], move |wish, at| {
        let is_broken = breaks.get();
        async move {
            if is_broken {
                return Err("There is no way to it".into());
            }
            if wish == "Which?" {
                at.call("answer", sql("SELECT 2")).await?;
            }
            Ok(String::new())
        }
    });
    let agents = &page.window.glint.agents;
    let asked = || -> Vec<(String, String, bool)> {
        let asked = agents.asked.borrow();
        asked
            .iter()
            .map(|one| (one.agent.clone(), one.wish.clone(), one.goes_on.is_some()))
            .collect()
    };
    let wished = |agent: &str, wish: &str, goes_on: bool| (agent.to_owned(), wish.to_owned(), goes_on);
    page.fill(WORDS, "Who?");
    assert!(page.fails("Ask").contains("There is no way to it"));
    // It has no answer yet, so it is asked again.
    is_broken.set(false);
    agents.asked.borrow_mut().clear();
    page.press("Ask");
    assert_eq!(asked(), [wished("claude", "Who?", false)]);
    // Nothing is new, so it is the SQL that is asked once more.
    page.press("Ask");
    assert_eq!(asked().len(), 1);
    // Both are new, and SQL costs nothing.
    page.fill(WORDS, "Which?");
    page.fill("question", "SELECT 1");
    page.press("Ask");
    assert_eq!((asked().len(), rows_in(&page)), (1, json!([[1]])));
    page.press("Ask");
    assert_eq!(
        (asked().last(), rows_in(&page)),
        (Some(&wished("claude", "Which?", true)), json!([[2]]))
    );
    page.press("Another");
    assert_eq!(asked().last(), Some(&wished("other", "Which?", false)));
}

#[test]
fn an_agent_sees_the_sql_as_it_stands_and_only_a_part_of_what_is_large() {
    let told = Told::default();
    let keeps = Rc::clone(&told);
    let names: Vec<String> = (0..900).map(|n| format!("a_long_name_{n}")).collect();
    let wide = format!("{}\n{}\n", names.join(","), vec!["1"; 900].join(","));
    let many = format!("n,text\n{}", lines(300, |n| format!("{n},{}", "x".repeat(5000))));
    let page = open(
        &[("wide.csv", wide.as_bytes()), ("many.csv", many.as_bytes())],
        move |_, at| {
            let told = Rc::clone(&keeps);
            async move {
                let tools = vec![
                    ("look", json!({})),
                    ("look", json!({ "tables": ["MANY"] })),
                    ("look", json!({ "tables": ["none"] })),
                    ("query", sql("SELECT * FROM many")),
                ];
                calls(told, at, tools).await;
                Ok(String::new())
            }
        },
    );
    page.fill("question", "SELECT text FROM");
    page.fill(WORDS, "What is missing here?");
    page.press(CLAUDE);
    let told = told.borrow();
    assert!(
        told[0].len() < 12_000 && told[0].contains("wide:\n") && told[0].contains("many:\n"),
        "{}",
        told[0].len()
    );
    let value = format!("{}…", "x".repeat(200));
    let one = format!("many:\nn integer, text text\n0, \"{value}\"\n1, \"{value}\"\n\nToday is ");
    assert!(
        told[1].starts_with(&one) && told[1].ends_with("This stands on the page:\nSELECT text FROM"),
        "{}",
        told[1]
    );
    assert!(told[2].starts_with("There is no such table\n\n"));
    assert_eq!(
        (told[3].lines().count(), told[3].lines().last()),
        (52, Some("… and more rows"))
    );
}

#[test]
fn without_an_agent_on_the_pc_the_page_has_nothing_of_that() {
    let window = window(&[("days.csv", b"day\n1\n")]);
    let page = run(&window, ASK, &["days.csv"]);
    assert!(!page.asks(WORDS) && page.asks("question") && page.asks("format"));
    assert_eq!(page.buttons(), ["Save", "Ask"]);
}
