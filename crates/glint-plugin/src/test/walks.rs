//! Walks through the pages of a plugin that was a script once: what the person did, what its programs said, and what came of
//! that with the script. A test goes each way again and compares.

#![expect(clippy::must_use_candidate, reason = "a test that asks for something looks at it")]

use super::window::{Page, Window};
use crate::js;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;

/// A text that was written down, or bytes in base64.
pub fn bytes_of(written: &Json) -> Vec<u8> {
    match written["base64"].as_str() {
        Some(packed) => js::from_base64(packed).expect("bytes in base64"),
        None => written.as_str().unwrap_or_default().as_bytes().to_vec(),
    }
}

/// What a page is, with numbers in the place of the names that only the plugin knows, and with how long the bytes of its
/// pictures are in the place of where they stand.
pub fn tidied(page: &Json) -> Json {
    tidy(page, &mut BTreeMap::new())
}

fn tidy(value: &Json, names: &mut BTreeMap<String, usize>) -> Json {
    const NAMED: [&str; 7] = ["press", "change", "changed", "drag", "pan", "zoom", "order"];
    match value {
        Json::Array(list) => list.iter().map(|one| tidy(one, names)).collect(),
        Json::Object(pairs) => {
            let mut keys: Vec<&String> = pairs.keys().collect();
            keys.sort();
            let kept = keys.into_iter().filter(|key| {
                let value = &pairs[*key];
                !(*key == "off" && *value == json!(false) || *key == "without" && *value == json!([]))
            });
            let mut tidied = Map::new();
            for key in kept {
                let one = match &pairs[key] {
                    Json::String(name) if NAMED.contains(&&**key) => {
                        let next = names.len();
                        json!(format!("#{}", names.entry(name.clone()).or_insert(next)))
                    }
                    Json::Array(place) if key == "bytes" && place.len() == 2 => place[1].clone(),
                    other => tidy(other, names),
                };
                tidied.insert(key.clone(), one);
            }
            Json::Object(tidied)
        }
        other => other.clone(),
    }
}

/// Where two values differ, and how.
pub fn difference(own: &Json, gold: &Json, at: &str) -> Option<String> {
    match (own, gold) {
        (Json::Array(one), Json::Array(other)) if one.len() == other.len() => {
            let mut pairs = one.iter().zip(other).enumerate();
            pairs.find_map(|(number, (one, other))| difference(one, other, &format!("{at}[{number}]")))
        }
        (Json::Object(one), Json::Object(other)) if one.keys().eq(other.keys()) => {
            let mut pairs = one.iter().zip(other.values());
            pairs.find_map(|((key, one), other)| difference(one, other, &format!("{at}.{key}")))
        }
        (one, other) => (one != other).then(|| format!("{at}: {one}\nand the script had {other}")),
    }
}

/// What the script has asked its programs in a step and nobody has asked here yet, and what was asked here that it hasn't.
#[derive(Debug, Default)]
pub struct Calls {
    left: Vec<Json>,
    strange: Vec<String>,
}

impl Calls {
    /// Those of a step.
    pub fn of(step: &Json) -> Self {
        Self {
            left: step["calls"].as_array().cloned().unwrap_or_default(),
            strange: Vec::new(),
        }
    }

    /// What was answered when all was as in `asked`. Without an "input" there is none.
    pub fn answer(&mut self, asked: &Json) -> Option<Json> {
        let asked_for = asked.as_object().expect("what was asked");
        let text = |value: &Json| value.as_str().unwrap_or_default().to_owned();
        let is_asked = |call: &Json| {
            asked_for.iter().all(|(key, value)| match &**key {
                "input" => text(&call[key]) == text(value),
                _ => call[key] == *value,
            })
        };
        let at = self.left.iter().position(is_asked);
        if at.is_none() {
            self.strange.push(asked.to_string());
        }
        at.map(|at| self.left.remove(at))
    }

    /// What was asked otherwise than by the script, if anything was.
    pub fn wrong(&self) -> Option<String> {
        let strange = self.strange.first();
        let strange = strange.map(|asked| format!("the script hasn't asked {asked}"));
        strange.or_else(|| {
            self.left
                .first()
                .map(|left| format!("nobody has asked {}", left["args"]))
        })
    }
}

/// Does what the person did on the `page`, and gives the number of the call: `["press", "Cut"]`, `["fill", "to", 20]`.
///
/// # Panics
///
/// When nobody can do that there.
pub fn goes(window: &Window, page: &Page, does: &Json) -> u64 {
    let text = |at: usize| does[at].as_str().unwrap_or_default();
    let row = |at: usize| usize::try_from(does[at].as_u64().unwrap_or(0)).unwrap_or(0);
    let rows = || -> Vec<usize> { serde_json::from_value(does[1].clone()).unwrap_or_default() };
    // The first list with which the person can do this, and what it says of that.
    let list = |can: &str| {
        let blocks = page.blocks();
        let found = blocks.iter().find_map(|block| {
            let kinds = ["table", "tiles"].map(|kind| &block[kind][can]);
            let way = kinds.into_iter().find(|way| !way.is_null())?;
            Some((block["id"].as_str().unwrap_or_default().to_owned(), way.clone()))
        });
        found.unwrap_or_else(|| panic!("there is nothing to {can} on the page"))
    };
    match text(0) {
        "press" => page.starts(text(1)),
        "fill" => page.fills(text(1), does[2].clone()),
        "open" => page.list(&list("open").0).opening(row(1)),
        "choose" => page.list(&list("menu").0).choosing(text(1), row(2)),
        "order" => page.list(&list("order").0).ordering(&rows()),
        what @ ("tick" | "untick") => {
            let (id, pick) = list("pick");
            let (rows, ticked) = (rows(), page.list(&id).ticked());
            let mut numbers: Vec<usize> = match (what, pick == "one") {
                ("tick", true) => rows.last().copied().into_iter().collect(),
                ("tick", false) => [rows, ticked].concat(),
                _ => ticked.into_iter().filter(|number| !rows.contains(number)).collect(),
            };
            numbers.sort_unstable();
            numbers.dedup();
            window.glint.tick(page.number, &id, &numbers)
        }
        other => panic!("nobody does this: {other}"),
    }
}

/// Where what has come of a `call` on the `page` isn't what it was with the script: why it failed, whether the page is open,
/// what stands there and what the person was told.
///
/// # Panics
///
/// When the call goes on still.
pub fn compares(window: &Window, page: &Page, call: u64, step: &Json) -> Option<String> {
    let answered = window.glint.answered.borrow().get(&call).cloned();
    let failed = match answered.expect("it has ended") {
        Ok(_) => Json::Null,
        Err(_) => json!(page.failed(call).split('\n').next()),
    };
    let told = window.glint.told.borrow();
    let is_closed = told
        .iter()
        .any(|(method, params)| method == "close" && params["page"] == page.number);
    let is_shown = window.glint.shown.borrow().contains_key(&page.number);
    let shown = || difference(&tidied(&page.shown()), &tidied(&step["page"]), "page");
    difference(&failed, &step["failed"], "the failure")
        .or_else(|| difference(&json!(is_shown && !is_closed), &step["isOpen"], "whether it is open"))
        .or_else(|| if step["isOpen"] == true { shown() } else { None })
        .or_else(|| difference(&json!(page.notices()), &step["notices"], "the notices"))
}
