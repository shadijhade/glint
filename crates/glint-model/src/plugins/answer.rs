//! What a plugin's code answers when it is asked for something that goes into Glint's own lists: the values of columns,
//! the marks on items, and what it finds for a text in the palette.
//!
//! Nobody waits for one of these alone. What can't be read in an answer is left out, and the rest of it stays.

use super::hooks::Mark;
use super::line_of;
use super::value::{Kind, Value};
use serde::Deserialize;
use serde_json::Value as Json;
use std::collections::HashMap;

/// The most that one search finds: as many as somebody looks at while they type.
const MOST_FOUND: usize = 20;

/// The most characters of what is found, and of what is said of it.
const LONGEST_FOUND: usize = 200;

/// Something that a plugin found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// What it is called.
    pub title: String,
    /// What there is to say of it.
    pub detail: Option<String>,
    /// What comes of choosing it.
    pub leads_to: LeadsTo,
}

/// What comes of choosing something that a plugin found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeadsTo {
    /// What is at this path opens.
    Item(String),
    /// The plugin does something, and may show a page. It is asked for that by this place in its answer.
    Function(usize),
}

/// The values of columns of these `kinds`, for each of so many `items`: the code `answered` with a list for each of them.
#[must_use]
pub fn values(answered: &Json, kinds: &[Kind], items: usize) -> Vec<Vec<Value>> {
    let of = |item: usize| {
        let values = answered.get(item);
        let value = |(column, kind): (usize, &Kind)| {
            let value = values.and_then(|values| values.get(column));
            value.map_or(Value::Nothing, |value| Value::read(value, *kind))
        };
        kinds.iter().enumerate().map(value).collect()
    };
    (0..items).map(of).collect()
}

/// The marks on the items of a folder, by their names in lower case, and the one on the folder itself, as `.`.
#[must_use]
pub fn marks(answered: Json) -> HashMap<String, Mark> {
    let Json::Object(marks) = answered else {
        return HashMap::new();
    };
    let mark = |(name, mark): (String, Json)| {
        let mark = Mark::deserialize(mark).ok()?;
        let mark = if name == "." {
            mark.on_the_folder()
        } else {
            mark.on_an_item()
        };
        Some((name.to_lowercase(), mark?))
    };
    marks.into_iter().filter_map(mark).collect()
}

/// What a search found, the best first.
#[must_use]
pub fn found(answered: Json) -> Vec<Found> {
    #[derive(Deserialize)]
    struct Written {
        title: String,
        detail: Option<String>,
        open: Option<String>,
        #[serde(default)]
        runs: bool,
    }

    let Json::Array(found) = answered else {
        return Vec::new();
    };
    let read = |(at, found): (usize, Json)| {
        let found = Written::deserialize(found).ok()?;
        let function = found.runs.then_some(LeadsTo::Function(at));
        Some(Found {
            title: line_of(&found.title, LONGEST_FOUND)?,
            detail: found.detail.and_then(|detail| line_of(&detail, LONGEST_FOUND)),
            leads_to: found.open.map(LeadsTo::Item).or(function)?,
        })
    };
    found
        .into_iter()
        .enumerate()
        .filter_map(read)
        .take(MOST_FOUND)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::value::Tone;
    use serde_json::json;

    #[test]
    fn each_item_has_a_value_in_each_column() {
        let answered = json!([[5, "a"], [null], "no list", [{"size": 7}, true, "too much"]]);
        let nothing = || vec![Value::Nothing, Value::Nothing];
        assert_eq!(
            values(&answered, &[Kind::Size, Kind::Text], 5),
            [
                vec![Value::Size(5), Value::Text("a".into())],
                nothing(),
                nothing(),
                vec![Value::Size(7), Value::YesNo(true)],
                nothing(),
            ]
        );
        assert_eq!(values(&Json::Null, &[Kind::Text], 1), [[Value::Nothing]]);
    }

    #[test]
    fn a_mark_that_is_none_leaves_the_others() {
        let marks = marks(json!({
            "README.md": {"text": "M", "tone": "warn", "tip": "Modified"},
            ".": {"text": "main, cherry-picking ↑2"},
            "a": {"text": ""},
            "b": "M",
            "c": {"tone": "bad"},
        }));
        assert_eq!(marks.len(), 2);
        let mark = &marks["readme.md"];
        assert_eq!((&*mark.text, mark.tone), ("M", Some(Tone::Warn)));
        assert_eq!(marks["."].text, "main, cherry-picking ↑2", "there is room for it");
        assert!(super::marks(json!(["M"])).is_empty());
    }

    #[test]
    fn what_is_found_has_a_title_and_leads_somewhere() {
        let one = |title: &str| json!({"title": title, "open": r"C:\a"});
        let mut answered = vec![
            json!({"title": " Glint \n", "detail": "Rust", "open": r"C:\Repos\glint"}),
            one(""),
            json!({"title": "Nothing comes of it"}),
            json!({"title": "A", "detail": "\u{202E}", "runs": true}),
        ];
        answered.extend((0..MOST_FOUND).map(|number| one(&number.to_string())));
        let found = found(Json::Array(answered));
        assert_eq!(
            found[0],
            Found {
                title: "Glint".into(),
                detail: Some("Rust".into()),
                leads_to: LeadsTo::Item(r"C:\Repos\glint".into()),
            }
        );
        assert_eq!(
            found[1],
            Found {
                title: "A".into(),
                detail: None,
                leads_to: LeadsTo::Function(3),
            },
            "by its place among all that was answered"
        );
        assert_eq!(found.len(), MOST_FOUND);
        assert_eq!(super::found(json!({"title": "A"})), []);
    }
}
