//! What the search box remembers: the searches made, how they match, and which search it runs.

use serde::{Deserialize, Deserializer, Serialize};

/// A search made, kept for Home.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub query: String,
    pub path: String,
    /// Unix milliseconds.
    pub timestamp: i64,
}

/// How a text search matches its words: the switches both a search of files' text and one of documents' have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// The switches of a text search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    #[serde(flatten)]
    pub matching: MatchOptions,
    /// The text inside documents (PDF, Office, OpenDocument, EPUB) rather than files' own (doctext.rs).
    pub documents: bool,
    /// With documents: pictures' text too, read by Windows' OCR (ocr.rs).
    pub ocr: bool,
}

/// One of [`SearchOptions`]' switches, for [`AppState::set_option`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchOptionKey {
    CaseSensitive,
    WholeWord,
    Regex,
    Documents,
    Ocr,
}

/// Which search the main box runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Files,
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
