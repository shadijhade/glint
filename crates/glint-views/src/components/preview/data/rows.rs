//! The tree's rows, worked out once from the values and the open containers, and a row or a value as text.

use crate::t;
use glint_model::format::format_count;
use glint_model::json_tree::{JsonValue, PAGE, RowKey, is_container, jq_path, preview, size_of, tree_rows};
use std::collections::HashMap;

/// What kind of leaf a value is, for its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LeafKind {
    Null,
    Bool,
    Str,
    Num,
}

/// What a row shows besides its key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Body {
    /// An object or array: how many it holds, whether it is open, and its one-line preview for when it isn't.
    Container {
        array: bool,
        size: usize,
        open: bool,
        preview: String,
    },
    /// A value that holds nothing: as JSON writes it (strings cut at 400).
    Leaf { text: String, kind: LeafKind },
    /// "N more…": the rest of a big object or array.
    More { count: usize },
}

/// A row's key as shown: an index, or a name (written in quotes when it isn't a plain word).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum KeyText {
    Index(usize),
    Name(String),
}

/// One line of the tree, with everything it shows worked out once (the rows are cached between changes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) path: String,
    pub(super) root: usize,
    pub(super) depth: usize,
    /// The child index at each level below the value, to find it again (`value_at`).
    pub(super) steps: Vec<usize>,
    pub(super) key: Option<KeyText>,
    pub(super) body: Body,
}

/// A key as the tree writes it (`keyText`): a plain word as it is, anything else in quotes.
pub(super) fn key_text(key: &str) -> String {
    let mut chars = key.chars();
    let plain = matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_' || c == '$')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$' || c == '-');
    if plain {
        key.to_string()
    } else {
        preview(&JsonValue::String(key.to_string()), usize::MAX)
    }
}

/// The rows to show for `values` with `open` containers open: `json_tree`'s rows, each made ready to draw.
pub(super) fn build_rows(values: &[JsonValue], open: &HashMap<String, usize>) -> Vec<Row> {
    let mut counters: Vec<usize> = vec![0, 0];
    let mut chain: Vec<usize> = Vec::new();
    tree_rows(values, open)
        .into_iter()
        .map(|row| {
            let steps = if row.more.is_some() {
                chain.iter().take(row.depth.saturating_sub(1)).copied().collect()
            } else if row.depth == 0 {
                chain.clear();
                counters[1] = 0;
                Vec::new()
            } else {
                if counters.len() <= row.depth + 1 {
                    counters.resize(row.depth + 2, 0);
                }
                let index = counters[row.depth];
                counters[row.depth] += 1;
                counters[row.depth + 1] = 0;
                chain.truncate(row.depth - 1);
                chain.push(index);
                chain.clone()
            };
            let key = row.key.map(|key| match key {
                RowKey::Index(i) => KeyText::Index(i),
                RowKey::Name(name) => KeyText::Name(key_text(name)),
            });
            let body = if let Some(count) = row.more {
                Body::More { count }
            } else if is_container(row.value) {
                Body::Container {
                    array: matches!(row.value, JsonValue::Array(_)),
                    size: size_of(row.value),
                    open: row.open,
                    preview: preview(row.value, 80),
                }
            } else {
                let kind = match row.value {
                    JsonValue::Null => LeafKind::Null,
                    JsonValue::Bool(_) => LeafKind::Bool,
                    JsonValue::String(_) => LeafKind::Str,
                    _ => LeafKind::Num,
                };
                Body::Leaf {
                    text: preview(row.value, 400),
                    kind,
                }
            };
            Row {
                id: row.id,
                path: row.path,
                root: row.root,
                depth: row.depth,
                steps,
                key,
                body,
            }
        })
        .collect()
}

/// The value a row stands for, found again from its steps.
pub(super) fn value_at<'a>(values: &'a [JsonValue], root: usize, steps: &[usize]) -> Option<&'a JsonValue> {
    let mut value = values.get(root)?;
    for &step in steps {
        value = match value {
            JsonValue::Array(items) => items.get(step)?,
            JsonValue::Object(pairs) => &pairs.get(step)?.1,
            _ => return None,
        };
    }
    Some(value)
}

#[cfg(test)]
thread_local! {
    /// Tests only: how many values were made JSON.
    pub(super) static PRETTY_PRINTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A value as indented JSON, two spaces a level (numbers as they were written).
pub(super) fn pretty_json(value: &JsonValue) -> String {
    fn write(value: &JsonValue, indent: usize, out: &mut String) {
        match value {
            JsonValue::Array(items) if !items.is_empty() => {
                out.push_str("[\n");
                for (i, item) in items.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    write(item, indent + 1, out);
                    out.push_str(if i + 1 < items.len() { ",\n" } else { "\n" });
                }
                out.push_str(&"  ".repeat(indent));
                out.push(']');
            }
            JsonValue::Object(pairs) if !pairs.is_empty() => {
                out.push_str("{\n");
                for (i, (key, item)) in pairs.iter().enumerate() {
                    out.push_str(&"  ".repeat(indent + 1));
                    out.push_str(&preview(&JsonValue::String(key.clone()), usize::MAX));
                    out.push_str(": ");
                    write(item, indent + 1, out);
                    out.push_str(if i + 1 < pairs.len() { ",\n" } else { "\n" });
                }
                out.push_str(&"  ".repeat(indent));
                out.push('}');
            }
            JsonValue::Array(_) => out.push_str("[]"),
            JsonValue::Object(_) => out.push_str("{}"),
            JsonValue::String(_) => out.push_str(&preview(value, usize::MAX)),
            other => out.push_str(&preview(other, usize::MAX)),
        }
    }
    #[cfg(test)]
    PRETTY_PRINTED.with(|made| made.set(made.get() + 1));
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

/// Opens `value` and the containers under it, a page of each, as many as the budget allows.
pub(super) fn walk_open(
    value: &JsonValue,
    id: &str,
    path: &str,
    prefix: &str,
    open: &mut HashMap<String, usize>,
    budget: &mut isize,
) {
    if !is_container(value) {
        return;
    }
    let spent = *budget <= 0;
    *budget -= 1;
    if spent {
        return;
    }
    let shown = open.get(id).copied().unwrap_or(0).max(PAGE);
    open.insert(id.to_string(), shown);
    let children: Vec<(RowKey, &JsonValue)> = match value {
        JsonValue::Array(items) => items
            .iter()
            .take(PAGE)
            .enumerate()
            .map(|(i, v)| (RowKey::Index(i), v))
            .collect(),
        JsonValue::Object(pairs) => pairs
            .iter()
            .take(PAGE)
            .map(|(k, v)| (RowKey::Name(k.as_str()), v))
            .collect(),
        _ => Vec::new(),
    };
    for (key, child) in children {
        let child_path = jq_path(path, key);
        walk_open(
            child,
            &format!("{prefix}{child_path}"),
            &child_path,
            prefix,
            open,
            budget,
        );
    }
}

/// What a row says, for a screen reader and for tests: "key: value", or "key: {3}" for a container.
pub(super) fn row_label(row: &Row, many: bool) -> String {
    if let Body::More { count } = row.body {
        return t!(
            "{count} more… (show {next})",
            count = format_count(count),
            next = format_count(count.min(PAGE))
        )
        .to_string();
    }
    let key = match &row.key {
        Some(KeyText::Index(i)) => format!("{i}: "),
        Some(KeyText::Name(name)) => format!("{name}: "),
        None if many => format!("#{} ", row.root + 1),
        None => String::new(),
    };
    let value = match &row.body {
        Body::Container {
            array,
            size,
            open,
            preview,
        } => {
            if *open {
                let (a, b) = if *array { ('[', ']') } else { ('{', '}') };
                format!("{a}{}{b}", format_count(*size))
            } else {
                preview.clone()
            }
        }
        Body::Leaf { text, .. } => text.clone(),
        Body::More { .. } => String::new(),
    };
    format!("{key}{value}")
}
