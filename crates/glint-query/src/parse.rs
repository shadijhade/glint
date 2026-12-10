//! Reading a whole query into name terms and filters.

use crate::filters::{Filters, Kind, Prop, PropKey};
use crate::marks::is_marks_term;
use crate::terms::terms;
use crate::values::{age, range, seconds, size, taken, whole};

/// Marks a text for the translators' catalog, as glint-model's macro of the same name does, because this crate is
/// below glint-model. It evaluates to the text, and `node scripts/i18n.mjs` lists it.
macro_rules! english {
    ($text:literal) => {
        $text
    };
}

/// A malformed filter. Its text is shown to the user and gives the term and the expected syntax. Display gives it in
/// English; a window says it in its own language from [`QueryError::template`] and [`QueryError::term`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QueryError {
    /// `label:` with no label.
    #[error("{}", self.english())]
    NoLabel,
    /// `tag:` with no tag.
    #[error("{}", self.english())]
    NoTag,
    /// `comment:` with no word.
    #[error("{}", self.english())]
    NoComment,
    /// `path:` with no path.
    #[error("{}", self.english())]
    NoPath,
    /// A `has:` term that names no kind of mark, with the term.
    #[error("{}", self.english())]
    Has(String),
    /// A `size:` term that isn't a size, with the term.
    #[error("{}", self.english())]
    Size(String),
    /// A `dm:` term that isn't a time, with the term.
    #[error("{}", self.english())]
    Modified(String),
    /// A `width:` or `height:` term that isn't a number of pixels, with the term.
    #[error("{}", self.english())]
    Pixels(String),
    /// A `duration:` term that isn't a length, with the term.
    #[error("{}", self.english())]
    Duration(String),
    /// A `taken:` term that isn't a date, with the term.
    #[error("{}", self.english())]
    Date(String),
}

impl QueryError {
    /// The text in English, with `{term}` where [`QueryError::term`] goes: the catalog's key for it.
    #[must_use]
    pub fn template(&self) -> &'static str {
        match self {
            Self::NoLabel => english!("“label:”: give a label, like label:important or label:red;orange"),
            Self::NoTag => english!("“tag:”: give a tag, like tag:work or tag:red;blue"),
            Self::NoComment => english!("“comment:”: give a word, like comment:invoice or comment:\"second draft\""),
            Self::NoPath => english!("“path:”: give part of a folder or file path, like path:Users\\me"),
            Self::Has(_) => english!("“{term}”: has: takes label, tag, comment or mark"),
            Self::Size(_) => english!("“{term}”: a size goes like size:>10mb or size:<=1gb"),
            Self::Modified(_) => english!("“{term}”: a time goes like dm:7d (the last 7 days) or dm:>1y (before that)"),
            Self::Pixels(_) => english!("“{term}”: pixels go like width:>1920 or height:<=1080"),
            Self::Duration(_) => {
                english!("“{term}”: a length goes like duration:>5m, duration:<30s or duration:>1:30")
            }
            Self::Date(_) => {
                english!("“{term}”: a date goes like taken:2024, taken:2024-06-15, taken:>2023-06 or taken:7d")
            }
        }
    }

    /// The term the text quotes, as it was typed. Empty for the four whose text quotes their filter's name instead.
    #[must_use]
    pub fn term(&self) -> &str {
        match self {
            Self::NoLabel | Self::NoTag | Self::NoComment | Self::NoPath => "",
            Self::Has(term)
            | Self::Size(term)
            | Self::Modified(term)
            | Self::Pixels(term)
            | Self::Duration(term)
            | Self::Date(term) => term,
        }
    }

    /// [`QueryError::template`] with the term in it.
    fn english(&self) -> String {
        self.template().replace("{term}", self.term())
    }
}

/// A query as `parse` reads it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    /// The terms a name or path must match, as typed. A `path:` term is `path:` and its trimmed value.
    pub names: Vec<String>,
    /// What an item must be besides its name.
    pub filters: Filters,
}

/// A query's name terms and filters. A `word:` term that isn't a filter stays a name term, which can't match
/// because names can't contain a colon. A malformed filter is an error that states the expected syntax.
///
/// # Errors
///
/// A `QueryError` for a malformed filter: a `size:`, `dm:`, `has:` or property term that can't be understood,
/// or an empty `label:`, `tag:`, `comment:` or `path:`.
pub fn parse(query: &str) -> Result<Query, QueryError> {
    let mut names = Vec::new();
    let mut filters = Filters::default();
    for term in terms(query) {
        if filters.marks.add_term(&term)? {
            continue;
        }
        let Some((key, value)) = Key::of(&term) else {
            names.push(term);
            continue;
        };
        match key {
            Key::Ext => filters.exts.extend(
                value
                    .split([';', ','])
                    .map(|e| e.trim().trim_start_matches('.').to_lowercase())
                    .filter(|e| !e.is_empty()),
            ),
            Key::Size => {
                let range = range(value, size).ok_or_else(|| QueryError::Size(term.clone()))?;
                filters.size = filters.size.and(range);
            }
            Key::Modified => {
                let range = age(value).ok_or_else(|| QueryError::Modified(term.clone()))?;
                filters.age = filters.age.and(range);
            }
            Key::Kind(Kind::File) => filters.only_files = true,
            Key::Kind(Kind::Folder) => filters.only_folders = true,
            Key::Path => {
                let v = value.trim();
                if v.is_empty() {
                    return Err(QueryError::NoPath);
                }
                names.push(format!("path:{v}"));
            }
            Key::Prop(key) => filters.props.push(prop(key, value, &term)?),
        }
    }
    Ok(Query { names, filters })
}

/// What the key of a `key:value` term names, the marks keys aside. `parse` reads a filter for each but `Path`,
/// which stays a name term.
#[derive(Clone, Copy)]
enum Key {
    Ext,
    Size,
    Modified,
    Kind(Kind),
    Path,
    Prop(PropKey),
}

impl Key {
    /// What the key of `term` names, in any case, and the value after it. `file:` and `folder:` take no value,
    /// and with one they are a name term. `None` for a name term.
    fn of(term: &str) -> Option<(Key, &str)> {
        let (key, value) = term.split_once(':')?;
        let key = match key.to_ascii_lowercase().as_str() {
            "ext" => Key::Ext,
            "size" => Key::Size,
            "dm" => Key::Modified,
            "file" | "files" if value.is_empty() => Key::Kind(Kind::File),
            "folder" | "folders" if value.is_empty() => Key::Kind(Kind::Folder),
            "path" => Key::Path,
            key => Key::Prop(PropKey::of(key)?),
        };
        Some((key, value))
    }
}

/// Whether `parse` reads `term` as an `ext:`, `size:`, `dm:`, `file:` or `folder:` filter, the ones
/// `Filters::accepts` tests, even one whose value is malformed.
#[must_use]
pub fn is_filter_term(term: &str) -> bool {
    matches!(
        Key::of(term),
        Some((Key::Ext | Key::Size | Key::Modified | Key::Kind(_), _))
    )
}

/// Whether `parse` reads `term` as a property filter (`width:`, `taken:`…), even one whose value is malformed.
/// `without_props` drops these terms.
#[must_use]
pub fn is_prop_term(term: &str) -> bool {
    matches!(Key::of(term), Some((Key::Prop(_), _)))
}

impl Prop {
    /// The property filter `key:value` as `parse` reads it in a query, or `None` when `key` names no property.
    /// Inside the `Some` is the error `parse` gives when `value` doesn't fit `key`'s syntax.
    #[must_use]
    pub fn read(key: &str, value: &str) -> Option<Result<Prop, QueryError>> {
        let prop_key = PropKey::of(&key.to_ascii_lowercase())?;
        Some(prop(prop_key, value, &format!("{key}:{value}")))
    }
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
    without(query, is_prop_term)
}

/// The query without its marks terms (`label:`, `tag:`, `comment:`, `has:`, with or without `!`), for fd,
/// which can't read marks.
#[must_use]
pub fn without_marks(query: &str) -> String {
    without(query, is_marks_term)
}

/// The query without the terms `dropped` accepts. A term containing a space is re-quoted.
fn without(query: &str, dropped: fn(&str) -> bool) -> String {
    terms(query)
        .into_iter()
        .filter(|t| !dropped(t))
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
