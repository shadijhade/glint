//! All that an agent is told before it does anything is what the script told it, letter for letter.

use super::{Table, tools_for};
use crate::making::agent::about::{ABOUT, Around, wish_of};
use crate::making::agent::deeds::deed_of;
use crate::making::agent::guide::GUIDE;
use crate::making::agent::programs::{PROGRAMS, Way};
use crate::making::chance::hash_of;
use crate::making::drawn::dressed::Side;
use crate::making::js::length;
use crate::making::options::before;
use crate::making::poster::tests::compare;
use crate::making::theme::plain;
use serde_json::{Value as Json, json};
use std::rc::Rc;

const GOLD: &str = include_str!("../../gold/agent_told.txt");

fn texts(value: &Json) -> Vec<String> {
    let all = value.as_array().into_iter().flatten();
    all.filter_map(Json::as_str).map(str::to_owned).collect()
}

fn around(asked: &Json) -> Around {
    let text = |key: &str| asked[key].as_str().unwrap_or_default().to_owned();
    let is = |key: &str| asked[key].as_bool().unwrap_or_default();
    Around {
        language: text("language"),
        is_dark: is("isDark"),
        goes_on: is("goesOn"),
        has_look: is("hasLook"),
        name: text("name"),
        before: texts(&asked["before"]),
        has_pictures: is("hasPictures"),
        is_long: is("isLong"),
    }
}

#[test]
fn an_agent_is_told_what_the_script_told_it() {
    let _before = before::go_back();
    let tools = tools_for(Rc::new(Table::new(&plain(""), false)));
    let text = |asked: &Json| asked.as_str().expect("a text").to_owned();
    compare(GOLD, |tag, asked| match tag {
        "topic" => {
            let topic = GUIDE.iter().find(|topic| *asked == topic.name).expect("a topic");
            let text = topic.text();
            let parts: Vec<u32> = text.split("\n\n").map(hash_of).collect();
            json!([topic.when, length(&text), hash_of(&text), parts])
        }
        "about" => json!(ABOUT),
        "wish" => json!(wish_of(&text(&asked[0]), &around(&asked[1]))),
        "program" => {
            let program = PROGRAMS
                .iter()
                .find(|program| asked[0] == program.id)
                .expect("a program");
            let way = Way {
                command: text(&asked[1]["command"]),
                args: texts(&asked[1]["args"]),
            };
            let facts = [program.name, program.file, program.menu, program.language];
            json!([facts, program.write(&way)])
        }
        "tool" => {
            let tool = tools.iter().find(|tool| *asked == tool.name).expect("a tool");
            json!([tool.about, tool.reads, tool.takes])
        }
        "deed" => {
            let seen = Side::of(&text(&asked[2])).expect("a side");
            json!(deed_of(&text(&asked[0]), &asked[1], seen))
        }
        _ => panic!("no such tag: {tag}"),
    });
}
