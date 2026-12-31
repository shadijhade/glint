//! How the tools say what they take, as JSON schema. Each part has a type: some agents leave out a tool otherwise.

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
pub fn takes<const COUNT: usize>(properties: [(&str, Json); COUNT], required: &[&str]) -> Json {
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
