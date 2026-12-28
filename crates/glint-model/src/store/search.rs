//! The searches made, how they match, and which search the box runs.

use crate::location::Location;
use serde::{Deserialize, Deserializer, Serialize};

/// A search made, kept for Home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    /// The text searched for.
    pub query: String,
    /// The folder the search covered.
    pub path: Location,
    /// Unix milliseconds.
    pub timestamp: i64,
}

/// How a text search matches its words: the switches both a search of files' text and one of documents' have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchOptions {
    /// Upper and lower case letters are different.
    pub case_sensitive: bool,
    /// A match must be a whole word.
    pub whole_word: bool,
    /// The query is a regular expression.
    pub regex: bool,
}

/// The switches of a text search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    /// How the words match.
    #[serde(flatten)]
    pub matching: MatchOptions,
    /// The text inside documents (PDF, Office, OpenDocument, EPUB) too, and not only text files' (doctext.rs).
    pub documents: bool,
    /// With documents: pictures' text too, read by Windows' OCR (ocr.rs).
    pub ocr: bool,
}

/// Names one of [`SearchOptions`]' switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchOptionKey {
    /// Upper and lower case letters are different.
    CaseSensitive,
    /// A match must be a whole word.
    WholeWord,
    /// The query is a regular expression.
    Regex,
    /// The search covers documents' text.
    Documents,
    /// The search reads text from pictures.
    Ocr,
}

/// Which search the main box runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// A search of file and folder names.
    #[default]
    Files,
    /// A search of the text inside files.
    Text,
}

lenient_deserialize!(HistoryItem { "query" => query, "path" => path, "timestamp" => timestamp });
lenient_deserialize!(SearchOptions {
    "caseSensitive" => matching.case_sensitive,
    "wholeWord" => matching.whole_word,
    "regex" => matching.regex,
    "documents" => documents,
    "ocr" => ocr,
});
