//! Reading a whole query into name terms and filters.

use crate::filters::{Filters, Kind, PROPS, Prop};
use crate::marks::{MARK_KEYS, add_mark_filter};
use crate::terms::terms;
use crate::values::{duration, range, seconds, size, split_op, taken, whole};

/// A filter that doesn't read right. Its text is for whoever typed it: the term, and how the filter goes.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    #[error("“label:”: give a label, like label:important or label:red;orange")]
    NoLabel,
    #[error("“tag:”: give a tag, like tag:work or tag:red;blue")]
    NoTag,
    #[error("“comment:”: give a word, like comment:invoice or comment:\"second draft\"")]
    NoComment,
    #[error("“path:”: give part of a folder or file path, like path:Users\\me")]
    NoPath,
    #[error("“{0}”: has: takes label, tag, comment or mark")]
    Has(String),
    #[error("“{0}”: a size goes like size:>10mb or size:<=1gb")]
    Size(String),
    #[error("“{0}”: a time goes like dm:7d (the last 7 days) or dm:>1y (before that)")]
    Modified(String),
    #[error("“{0}”: pixels go like width:>1920 or height:<=1080")]
    Pixels(String),
    #[error("“{0}”: a length goes like duration:>5m, duration:<30s or duration:>1:30")]
    Duration(String),
    #[error("“{0}”: a date goes like taken:2024, taken:2024-06-15, taken:>2023-06 or taken:7d")]
    Date(String),
}

/// A query's name terms and its filters. A `word:` term that isn't a filter stays a name term (which
/// can't match: names can't hold a colon); a filter that doesn't read right is an error saying how
/// it goes.
///
/// # Errors
///
/// A `QueryError` for a filter that doesn't read right: a `size:`, `dm:`, `has:` or property term that can't be
/// understood, or an empty `label:`, `tag:`, `comment:` or `path:`.
pub fn parse(query: &str) -> Result<(Vec<String>, Filters), QueryError> {
    let mut names = Vec::new();
    let mut filters = Filters::default();
    for term in terms(query) {
        let Some((key, value)) = term.split_once(':') else {
            names.push(term);
            continue;
        };
        let (not, mark_key) = match key.strip_prefix('!') {
            Some(k) => (true, k),
            None => (false, key),
        };
        let mark_key = mark_key.to_ascii_lowercase();
        if MARK_KEYS.contains(&mark_key.as_str()) {
            add_mark_filter(&mut filters, &mark_key, not, value, &term)?;
            continue;
        }
        match key.to_ascii_lowercase().as_str() {
            "ext" => filters.exts.extend(
                value
                    .split([';', ','])
                    .map(|e| e.trim().trim_start_matches('.').to_lowercase())
                    .filter(|e| !e.is_empty()),
            ),
            "size" => {
                let (op, amount) = split_op(value);
                let bytes = size(amount).ok_or_else(|| QueryError::Size(term.clone()))?;
                match op {
                    ">" => filters.min_size = Some(bytes.saturating_add(1)),
                    ">=" => filters.min_size = Some(bytes),
                    "<" => filters.max_size = Some(bytes.saturating_sub(1)),
                    "<=" => filters.max_size = Some(bytes),
                    _ => (filters.min_size, filters.max_size) = (Some(bytes), Some(bytes)),
                }
            }
            "dm" => {
                let (op, amount) = split_op(value);
                let secs = duration(amount).ok_or_else(|| QueryError::Modified(term.clone()))?;
                if op.starts_with('>') {
                    filters.older_than = Some(secs);
                } else {
                    filters.newer_than = Some(secs);
                }
            }
            "tag" | "tags" => {
                let any: Vec<String> = value
                    .split([';', ','])
                    .map(|t| t.trim().trim_matches('"').to_string())
                    .filter(|t| !t.is_empty())
                    .collect();
                if any.is_empty() {
                    return Err(QueryError::NoTag);
                }
                filters.tags.push(any);
            }
            "file" | "files" if value.is_empty() => filters.kind = Some(Kind::Files),
            "folder" | "folders" if value.is_empty() => filters.kind = Some(Kind::Folders),
            "path" => {
                let v = value.trim();
                if v.is_empty() {
                    return Err(QueryError::NoPath);
                }
                names.push(format!("path:{v}"));
            }
            key if PROPS.contains(&key) => filters
                .props
                .push(prop(key, value).ok_or_else(|| prop_error(key, term.clone()))?),
            _ => names.push(term),
        }
    }
    Ok((names, filters))
}

/// A property filter that doesn't read right.
fn prop_error(key: &str, term: String) -> QueryError {
    match key {
        "width" | "height" => QueryError::Pixels(term),
        "duration" => QueryError::Duration(term),
        _ => QueryError::Date(term),
    }
}

fn prop(key: &str, value: &str) -> Option<Prop> {
    let text = || value.trim().to_lowercase();
    Some(match key {
        "width" => Prop::Width(range(value, whole)?),
        "height" => Prop::Height(range(value, whole)?),
        "duration" => Prop::Duration(range(value, seconds)?),
        "taken" => Prop::Taken(taken(value)?),
        "camera" => Prop::Camera(text()),
        "artist" => Prop::Artist(text()),
        _ => Prop::Album(text()),
    })
}

/// The query without its `Prop` filters, for the index and fd, which can't read them.
#[must_use]
pub fn without_props(query: &str) -> String {
    without(query, |key| PROPS.contains(&key.to_ascii_lowercase().as_str()))
}

/// The query without its marks terms (`label:`, `tag:`, `comment:`, `has:`, with or without `!`), for what can't
/// read marks (fd).
#[must_use]
pub fn without_marks(query: &str) -> String {
    without(query, |key| {
        MARK_KEYS.contains(&key.strip_prefix('!').unwrap_or(key).to_ascii_lowercase().as_str())
    })
}

/// The query without the `key:value` terms whose key `dropped` says yes to. A term with a space in it gets its
/// quotes back.
fn without(query: &str, dropped: impl Fn(&str) -> bool) -> String {
    terms(query)
        .into_iter()
        .filter(|t| !t.split_once(':').is_some_and(|(key, _)| dropped(key)))
        .map(|t| {
            if t.contains(char::is_whitespace) {
                format!("\"{t}\"")
            } else {
                t
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
