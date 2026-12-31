//! How the tools say what they take, as JSON schema. Each part has a type: some agents leave out a tool otherwise.

use crate::making::agent::told::said_of;
use crate::making::wholes::{Object, Takes};
use serde_json::{Map, Value as Json, json};

/// A text.
#[must_use]
pub fn text(description: &str) -> Json {
    json!({ "type": "string", "description": description })
}

/// A text of so many letters at the least, if that is said, and at the most.
#[must_use]
pub fn text_of(description: &str, least: Option<usize>, most: usize) -> Json {
    let mut text = json!({ "type": "string", "description": description });
    if let Some(least) = least {
        text["minLength"] = json!(least);
    }
    text["maxLength"] = json!(most);
    text
}

/// One of these words.
#[must_use]
pub fn one_of(description: &str, of: &[impl AsRef<str>]) -> Json {
    let of: Vec<&str> = of.iter().map(AsRef::as_ref).collect();
    json!({ "type": "string", "description": description, "enum": of })
}

/// A whole number from `least` to `most`.
#[must_use]
pub fn number(description: &str, least: i64, most: i64) -> Json {
    json!({ "type": "integer", "description": description, "minimum": least, "maximum": most })
}

/// Yes or no.
#[must_use]
pub fn flag(description: &str) -> Json {
    json!({ "type": "boolean", "description": description })
}

/// From `least` to `most` of these `items`.
#[must_use]
pub fn list(description: &str, items: &Json, least: usize, most: usize) -> Json {
    json!({ "type": "array", "description": description, "items": items, "minItems": least, "maxItems": most })
}

/// An object with these keys, of which some are always needed.
#[must_use]
pub fn takes<'key>(properties: impl IntoIterator<Item = (&'key str, Json)>, required: &[&str]) -> Json {
    let properties: Map<String, Json> = properties
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value))
        .collect();
    let mut takes = json!({ "type": "object", "properties": properties });
    if !required.is_empty() {
        takes["required"] = json!(required);
    }
    takes["additionalProperties"] = json!(false);
    takes
}

/// The kinds of values that something can be written as. A slip in it is mended where it is read, so a number can be a
/// text here, and one thing can stand where there can be several.
fn kinds_of(takes: &Takes) -> Vec<&'static str> {
    match takes {
        Takes::Word(_) | Takes::Color | Takes::Fill | Takes::Ink | Takes::Mote | Takes::Motif | Takes::Drawing => {
            vec!["string"]
        }
        Takes::Whole(..) | Takes::Hour => vec!["number", "string"],
        Takes::Flag => vec!["boolean", "string"],
        Takes::Steps | Takes::Row(_) => vec!["array"],
        Takes::List(..) => vec!["array", "object", "string"],
        Takes::Object(object) if object.fields.len() == 1 => vec!["object", "array"],
        Takes::Object(_) => vec!["object"],
        Takes::Effect(_) => vec!["object", "boolean"],
        Takes::Either(ways) => {
            let mut all: Vec<&str> = Vec::new();
            for kind in ways.iter().flat_map(kinds_of) {
                if !all.contains(&kind) {
                    all.push(kind);
                }
            }
            all
        }
    }
}

/// What `object` has by names, down to things that are `deep` in each other.
fn parts_of(object: &Object, deep: usize) -> Map<String, Json> {
    let all = object.fields.iter();
    all.map(|(name, takes)| ((*name).to_owned(), loosely(takes, deep)))
        .collect()
}

/// What can stand in one place of a theme that is more than one choice. What is wrong in it is said by the tool, and so
/// this turns nothing away but what is of another kind altogether. What is more than `deep` in each other is only named.
#[must_use]
pub fn loosely(takes: &Takes, deep: usize) -> Json {
    let kinds: Vec<&str> = kinds_of(takes).into_iter().chain(["null"]).collect();
    let mut schema = json!({ "type": kinds });
    let inside = match (takes, deep.checked_sub(1)) {
        (Takes::Object(object) | Takes::Effect(object), Some(deep)) => parts_of(object, deep),
        (Takes::Either(ways), Some(deep)) => {
            let objects = ways.iter().filter_map(|way| match way {
                Takes::Object(object) => Some(parts_of(object, deep)),
                _ => None,
            });
            objects.flatten().collect()
        }
        (Takes::List(of, ..), Some(_)) if matches!(**of, Takes::Object(_)) => {
            schema["items"] = loosely(of, deep);
            Map::new()
        }
        _ => Map::new(),
    };
    if inside.is_empty() {
        schema["description"] = said_of(takes).into();
    } else {
        schema["properties"] = Json::Object(inside);
    }
    schema
}

/// What the person reads of a change.
#[must_use]
pub fn step() -> Json {
    text_of(
        "What the person reads for this in the list of all steps, where they can take it back: two to five words in \
         their language about what is seen, such as \"Dark water, warm lamps\". No names of options.",
        Some(1),
        60,
    )
}

/// What there is to see of a window.
pub const VIEWS: [&str; 4] = ["window", "tiles", "head", "icons"];
