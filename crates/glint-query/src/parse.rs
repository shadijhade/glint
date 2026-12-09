//! Reading a whole query into name terms and filters.

use crate::filters::{Filters, Kind, Prop, PropKey};
use crate::marks::MARK_KEYS;
use crate::terms::terms;
use crate::values::{duration, range, seconds, size, split_op, taken, whole};

/// A malformed filter. Its text is shown to the user and gives the term and the expected syntax.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    /// `label:` with no label.
    #[error("“label:”: give a label, like label:important or label:red;orange")]
    NoLabel,
    /// `tag:` with no tag.
    #[error("“tag:”: give a tag, like tag:work or tag:red;blue")]
    NoTag,
    /// `comment:` with no word.
    #[error("“comment:”: give a word, like comment:invoice or comment:\"second draft\"")]
    NoComment,
    /// `path:` with no path.
    #[error("“path:”: give part of a folder or file path, like path:Users\\me")]
    NoPath,
    /// A `has:` term that names no kind of mark, with the term.
    #[error("“{0}”: has: takes label, tag, comment or mark")]
    Has(String),
    /// A `size:` term that isn't a size, with the term.
    #[error("“{0}”: a size goes like size:>10mb or size:<=1gb")]
    Size(String),
    /// A `dm:` term that isn't a time, with the term.
    #[error("“{0}”: a time goes like dm:7d (the last 7 days) or dm:>1y (before that)")]
    Modified(String),
    /// A `width:` or `height:` term that isn't a number of pixels, with the term.
    #[error("“{0}”: pixels go like width:>1920 or height:<=1080")]
    Pixels(String),
    /// A `duration:` term that isn't a length, with the term.
    #[error("“{0}”: a length goes like duration:>5m, duration:<30s or duration:>1:30")]
    Duration(String),
    /// A `taken:` term that isn't a date, with the term.
    #[error("“{0}”: a date goes like taken:2024, taken:2024-06-15, taken:>2023-06 or taken:7d")]
    Date(String),
}

/// A query's name terms and filters. A `word:` term that isn't a filter stays a name term, which can't match
/// because names can't contain a colon. A malformed filter is an error that states the expected syntax.
///
/// # Errors
///
/// A `QueryError` for a malformed filter: a `size:`, `dm:`, `has:` or property term that can't be understood,
/// or an empty `label:`, `tag:`, `comment:` or `path:`.
pub fn parse(query: &str) -> Result<(Vec<String>, Filters), QueryError> {
    let mut names = Vec::new();
    let mut filters = Filters::default();
    for term in terms(query) {
        let Some((key, value)) = term.split_once(':') else {
            names.push(term);
            continue;
        };
        if filters.marks.add_term(&term)? {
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
                let bad = || QueryError::Size(term.clone());
                let bytes = size(amount).ok_or_else(bad)?;
                match op {
                    ">" => filters.min_size = Some(bytes.saturating_add(1)),
                    ">=" => filters.min_size = Some(bytes),
                    // Nothing is smaller than 0 bytes.
                    "<" => filters.max_size = Some(bytes.checked_sub(1).ok_or_else(bad)?),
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
            "file" | "files" if value.is_empty() => filters.kind = Some(Kind::Files),
            "folder" | "folders" if value.is_empty() => filters.kind = Some(Kind::Folders),
            "path" => {
                let v = value.trim();
                if v.is_empty() {
                    return Err(QueryError::NoPath);
                }
                names.push(format!("path:{v}"));
            }
            key => match PropKey::of(key) {
                Some(key) => filters.props.push(prop(key, value, &term)?),
                None => names.push(term),
            },
        }
    }
    Ok((names, filters))
}

/// The filter that `value` sets for `key`.
///
/// # Errors
///
/// The error for `key`'s syntax, holding the whole `term`, when `value` doesn't fit it.
fn prop(key: PropKey, value: &str, term: &str) -> Result<Prop, QueryError> {
    let bad = |error: fn(String) -> QueryError| error(term.to_owned());
    let text = || value.trim().to_lowercase();
    Ok(match key {
        PropKey::Width => Prop::Width(range(value, whole).ok_or_else(|| bad(QueryError::Pixels))?),
        PropKey::Height => Prop::Height(range(value, whole).ok_or_else(|| bad(QueryError::Pixels))?),
        PropKey::Duration => Prop::Duration(range(value, seconds).ok_or_else(|| bad(QueryError::Duration))?),
        PropKey::Taken => Prop::Taken(taken(value).ok_or_else(|| bad(QueryError::Date))?),
        PropKey::Camera => Prop::Camera(text()),
        PropKey::Artist => Prop::Artist(text()),
        PropKey::Album => Prop::Album(text()),
    })
}

/// The query without its `Prop` filters, for the index and fd, which can't evaluate them.
#[must_use]
pub fn without_props(query: &str) -> String {
    without(query, |key| PropKey::of(&key.to_ascii_lowercase()).is_some())
}

/// The query without its marks terms (`label:`, `tag:`, `comment:`, `has:`, with or without `!`), for fd,
/// which can't read marks.
#[must_use]
pub fn without_marks(query: &str) -> String {
    without(query, |key| {
        MARK_KEYS.contains(&key.strip_prefix('!').unwrap_or(key).to_ascii_lowercase().as_str())
    })
}

/// The query without the `key:value` terms whose key `dropped` accepts. A term containing a space is
/// re-quoted.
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
