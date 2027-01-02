//! What an agent gives to a tool, held against the JSON schema of the tool. Whatever of that is looked at here is in
//! the tables below. A schema with more in it is refused: the plugin would count on what nobody looks at.

use super::fault::{Done, Fault};
use super::letters::is_space;
use serde_json::{Map, Value as Json};

/// The most that an agent is told of at once: how many things, how many names in one of them, and how many characters.
const MOST_WRONGS: usize = 10;
const MOST_NAMES: usize = 30;
const MOST_LENGTH: usize = 1_500;

/// The keys that only tell the agent something.
const WORDS: [&str; 2] = ["title", "description"];

/// The keys that say how much, how long or how large, each with the type that it is about.
const LIMITS: [(&str, &str); 6] = [
    ("minimum", "number"),
    ("maximum", "number"),
    ("minLength", "string"),
    ("maxLength", "string"),
    ("minItems", "array"),
    ("maxItems", "array"),
];

/// The pattern of a text that is one line, and has something in it from the first character on. It is the only one that is
/// looked at: nothing here reads others.
pub const ONE_LINE: &str = "^\\S[^\\r\\n]*$";

fn is_one_line(text: &str) -> bool {
    !text.is_empty() && !text.starts_with(is_space) && !text.contains(['\r', '\n'])
}

/// Whether `value` is of the type that is called `kind`.
fn is_of(kind: &str, value: &Json) -> bool {
    match kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.as_f64().is_some_and(|number| number.fract() == 0.0),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    }
}

const TYPES: [&str; 7] = ["object", "array", "string", "number", "integer", "boolean", "null"];

/// The types that a schema names: one, or several.
fn types_of(schema: &Map<String, Json>) -> Vec<&str> {
    match schema.get("type") {
        Some(Json::String(one)) => vec![one.as_str()],
        Some(Json::Array(several)) => several.iter().filter_map(Json::as_str).collect(),
        _ => Vec::new(),
    }
}

/// Looks whether all in `schema` is looked at here. It stands `at` this place in what the plugin has written.
///
/// # Errors
///
/// When something in it isn't, with what and where.
pub fn check_schema(schema: &Json, at: &str) -> Done {
    let complain = |what: String| Err(Fault::broken(format!("{at}: {what}")));
    let Some(schema) = schema.as_object() else {
        return complain("this is no JSON schema".into());
    };
    for (key, value) in schema {
        let is_right = match key.as_str() {
            "type" => {
                let named = types_of(schema);
                let count = value.as_array().map_or(1, Vec::len);
                !named.is_empty() && named.len() == count && named.iter().all(|kind| TYPES.contains(kind))
            }
            "enum" | "required" => value.is_array(),
            "properties" | "items" => value.is_object(),
            "additionalProperties" => value.is_boolean() || value.is_object(),
            "pattern" => value == ONE_LINE,
            key if WORDS.contains(&key) => value.is_string(),
            key if LIMITS.iter().any(|(limit, _)| *limit == key) => value.is_number(),
            _ => return complain(format!("Glint doesn't look at \"{key}\"")),
        };
        if !is_right {
            return complain(format!("{} can't be its \"{key}\"", short(value)));
        }
    }
    if let Some(items) = schema.get("items") {
        check_schema(items, &format!("{at}.items"))?;
    }
    if let Some(others) = schema.get("additionalProperties").filter(|others| others.is_object()) {
        check_schema(others, &format!("{at}.additionalProperties"))?;
    }
    if let Some(properties) = schema.get("properties").and_then(Json::as_object) {
        for (name, one) in properties {
            check_schema(one, &format!("{at}.properties.{name}"))?;
        }
    }
    Ok(())
}

/// What is wrong with a `value` by the `schema`, for the agent: a line for each thing. Nothing is when it is empty.
#[must_use]
pub fn wrong_in(schema: &Json, value: &Json) -> String {
    let mut wrongs = Vec::new();
    wrongs_of(schema, value, "", &mut wrongs);
    let more = wrongs.len().saturating_sub(MOST_WRONGS);
    let mut said: Vec<String> = wrongs
        .iter()
        .take(MOST_WRONGS)
        .map(|wrong| cut(wrong, MOST_LENGTH))
        .collect();
    if more > 0 {
        said.push(format!("And {more} more"));
    }
    said.join("\n")
}

/// The same one after another, for the `value` that is `at` this place in what the agent gives.
fn wrongs_of(schema: &Json, value: &Json, at: &str, wrongs: &mut Vec<String>) {
    let Some(schema) = schema.as_object() else { return };
    let says = |what: String| if at.is_empty() { what } else { format!("{at}: {what}") };
    let types = types_of(schema);
    if !types.is_empty() && !types.iter().any(|kind| is_of(kind, value)) {
        wrongs.push(says(format!("{} is no {}", short(value), types.join(" and no "))));
        // All else is about values of another type.
        return;
    }
    if let Some(among) = schema.get("enum").and_then(Json::as_array)
        && !among.iter().any(|one| is_same(one, value))
    {
        let names: Vec<String> = among.iter().map(short).collect();
        wrongs.push(says(format!("{} is none of {}", short(value), some(&names))));
    }
    for (key, kind) in LIMITS {
        let Some(limit) = schema.get(key).and_then(Json::as_f64) else {
            continue;
        };
        if !is_of(kind, value) {
            continue;
        }
        let size = match value {
            Json::String(text) => count_of(text.chars().count()),
            Json::Array(items) => count_of(items.len()),
            other => other.as_f64().unwrap_or(0.0),
        };
        let (shown, bound) = (number(size), number(limit));
        let wrong = match key {
            "minimum" if size < limit => format!("{shown} is less than {bound}"),
            "maximum" if size > limit => format!("{shown} is more than {bound}"),
            "minLength" if size < limit => format!("it needs {bound} characters"),
            "maxLength" if size > limit => format!("it has over {bound} characters"),
            "minItems" if size < limit => format!("it needs {bound} items"),
            "maxItems" if size > limit => format!("it has over {bound} items"),
            _ => continue,
        };
        wrongs.push(says(wrong));
    }
    if let Json::String(text) = value
        && schema.contains_key("pattern")
        && !is_one_line(text)
    {
        wrongs.push(says(format!("{value} doesn't fit {ONE_LINE}")));
    }
    if let (Json::Array(items), Some(each)) = (value, schema.get("items").filter(|items| items.is_object())) {
        for (number, item) in items.iter().enumerate() {
            wrongs_of(each, item, &format!("{at}[{number}]"), wrongs);
        }
    }
    if let Json::Object(inside) = value {
        wrongs_inside(schema, inside, at, wrongs);
    }
}

/// What is wrong with what is in an object.
fn wrongs_inside(schema: &Map<String, Json>, value: &Map<String, Json>, at: &str, wrongs: &mut Vec<String>) {
    let place_of = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}.{name}")
        }
    };
    let empty = Map::new();
    let properties = schema.get("properties").and_then(Json::as_object).unwrap_or(&empty);
    let required = schema.get("required").and_then(Json::as_array);
    for name in required.into_iter().flatten().filter_map(Json::as_str) {
        if !value.contains_key(name) {
            wrongs.push(format!("{}: this is missing", place_of(name)));
        }
    }
    let others = schema.get("additionalProperties");
    for (name, one) in value {
        let place = place_of(name);
        if let Some(property) = properties.get(name) {
            wrongs_of(property, one, &place, wrongs);
        } else if let Some(others) = others.filter(|others| others.is_object()) {
            wrongs_of(others, one, &place, wrongs);
        } else if others.and_then(Json::as_bool) == Some(false) {
            let names: Vec<String> = properties.keys().cloned().collect();
            wrongs.push(format!("{place}: there is no such key here, only {}", some(&names)));
        }
    }
}

/// Whether two values are the same as JSON: a number is the same however it is written.
fn is_same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(a), Json::Number(b)) => a.as_f64() == b.as_f64(),
        (Json::Array(a), Json::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| is_same(a, b)),
        (Json::Object(a), Json::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(name, a)| b.get(name).is_some_and(|b| is_same(a, b)))
        }
        _ => a == b,
    }
}

fn count_of(count: usize) -> f64 {
    glint_num::nearest_f64(count)
}

/// A number as it is named in a sentence: 3 and not 3.0.
fn number(value: f64) -> String {
    format!("{value}")
}

/// `value` as it is named in a sentence.
fn short(value: &Json) -> String {
    let written = match value.as_f64() {
        Some(number) if !value.is_i64() && !value.is_u64() => self::number(number),
        _ => value.to_string(),
    };
    cut(&written, 40)
}

/// `text` with so many characters at most.
fn cut(text: &str, most: usize) -> String {
    if text.chars().count() > most {
        let begins: String = text.chars().take(most).collect();
        return format!("{begins}…");
    }
    text.to_owned()
}

/// These `names` one after another. Of many there are the first ones, and how many more: the agent has all of them.
fn some(names: &[String]) -> String {
    let more = names.len().saturating_sub(MOST_NAMES);
    let first: Vec<&str> = names.iter().take(MOST_NAMES).map(String::as_str).collect();
    let rest = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!("{}{rest}", first.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn takes() -> Json {
        json!({
            "type": "object",
            "properties": {
                "step": {"type": "string", "description": "What was done", "minLength": 1, "maxLength": 5},
                "strength": {"type": "integer", "minimum": 0, "maximum": 100},
                "show": {"type": "string", "enum": ["window", "tiles"]},
                "colors": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": 2},
                "more": {"type": "object", "additionalProperties": true},
            },
            "required": ["step"],
            "additionalProperties": false,
        })
    }

    #[test]
    fn a_schema_is_one_whose_every_key_is_looked_at() {
        assert_eq!(check_schema(&takes(), "paint.takes"), Ok(()));
        for (schema, wrong) in [
            (json!([]), "t: this is no JSON schema"),
            (json!({"type": "text"}), "t: \"text\" can't be its \"type\""),
            (json!({"pattern": "a+"}), "t: \"a+\" can't be its \"pattern\""),
            (
                json!({"properties": {"a": {"minimum": "1"}}}),
                "t.properties.a: \"1\" can't be its \"minimum\"",
            ),
            (
                json!({"items": {"anyOf": []}}),
                "t.items: Glint doesn't look at \"anyOf\"",
            ),
        ] {
            assert_eq!(check_schema(&schema, "t"), Err(Fault::broken(wrong)), "{schema}");
        }
    }

    #[test]
    fn an_agent_is_told_each_thing_that_is_wrong_with_what_it_gives() {
        let right = json!({"step": "Dusk", "strength": 40, "show": "tiles", "colors": ["#fff"], "more": {"a": 1}});
        assert_eq!(wrong_in(&takes(), &right), "");
        assert_eq!(wrong_in(&json!({}), &json!({"anything": 1})), "");
        let line = json!({"type": "string", "pattern": ONE_LINE});
        assert_eq!(wrong_in(&line, &json!("A line: ä")), "");
        for wrong in ["", " a", "a\nb", "a\r"] {
            let said = format!("{} doesn't fit {ONE_LINE}", json!(wrong));
            assert_eq!(wrong_in(&line, &json!(wrong)), said);
        }
        let wrong = json!({
            "strength": 140.5,
            "show": "sky",
            "colors": ["#fff", 3, "#000"],
            "step": "",
            "other": true,
        });
        assert_eq!(
            wrong_in(&takes(), &wrong),
            [
                "strength: 140.5 is no integer",
                "show: \"sky\" is none of \"window\", \"tiles\"",
                "colors: it has over 2 items",
                "colors[1]: 3 is no string",
                "step: it needs 1 characters",
                "other: there is no such key here, only step, strength, show, colors, more",
            ]
            .join("\n")
        );
        assert_eq!(wrong_in(&takes(), &json!("text")), "\"text\" is no object");
        assert_eq!(
            wrong_in(&takes(), &json!({"strength": 101})),
            "step: this is missing\nstrength: 101 is more than 100"
        );
        let many: Vec<Json> = (0..14).map(|_| json!(1)).collect();
        let said = wrong_in(&json!({"type": "array", "items": {"type": "string"}}), &json!(many));
        assert_eq!(said.lines().count(), 11);
        assert!(said.ends_with("And 4 more"));
    }
}
