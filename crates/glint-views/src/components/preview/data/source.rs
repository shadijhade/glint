//! Where the data previews read from (glint-core in the app, fakes in tests), and why a read gave nothing.

use crate::components::preview::hex::{CopySource, core_hex_source};
use crate::components::preview::on_core::TaskError;
use crate::components::preview::trouble::Trouble;
use crate::components::settings::tools::Tools;
use crate::dialogs::action_run::tools_model;
use glint_core::cancel::Cancellable;
use glint_core::jq;
use glint_model::file_types::DataFormat;
use glint_model::json_tree::{JsonValue, parse_json};
use gpui_kit::{App, Entity};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// What a jq query gave: the values (a filter can give several, a file's documents are its values), whether it
/// stopped at the caps, the error it ended with (after the values before it), and how long it took in ms.
#[derive(Clone, Debug, PartialEq)]
pub struct JqAnswer {
    /// The values, in order.
    pub values: Vec<JsonValue>,
    /// It stopped at 100,000 values or 64 MB of them.
    pub truncated: bool,
    /// Why it ended early: the file couldn't be read as its format, or the filter failed.
    pub error: Option<String>,
    /// The file's line that this is about, where it is known.
    pub line: Option<usize>,
    /// Milliseconds.
    pub elapsed: f64,
}

/// A query: the path, the file's format and the jq filter (`.` for the file as it is).
pub(super) type QuerySource = Arc<
    dyn Fn(String, DataFormat, String) -> Pin<Box<dyn Future<Output = Result<JqAnswer, QueryError>> + Send>>
        + Send
        + Sync,
>;

/// Why jq's values couldn't be read as the tree shows them.
#[derive(Debug, thiserror::Error)]
pub enum AnswerError {
    /// The worker's values aren't UTF-8.
    #[error(transparent)]
    NotUtf8(#[from] std::str::Utf8Error),
    /// The worker's values aren't JSON.
    #[error(transparent)]
    NotJson(#[from] glint_model::json_tree::ParseError),
}

/// Why a jq query gave no values.
#[derive(Debug, thiserror::Error)]
pub enum QueryError {
    #[error(transparent)]
    Task(#[from] TaskError),
    /// A file in an archive couldn't be copied out to be read.
    #[error(transparent)]
    Copy(#[from] glint_core::archive::Error),
    /// glint-core's jq worker failed, or was stopped.
    #[error(transparent)]
    Jq(#[from] jq::Error),
    #[error(transparent)]
    Answer(#[from] AnswerError),
}

impl QueryError {
    /// Whether the query was stopped (Stop, or a newer query), which the tree says in its own words.
    pub(super) fn stopped(&self) -> bool {
        matches!(self, QueryError::Jq(error) if error.is_cancelled())
    }

    /// Why the file couldn't be read, if it was that, and not what is in it or the filter.
    pub(super) fn trouble(&self) -> Option<Trouble> {
        match self {
            QueryError::Task(error) => Some(error.into()),
            QueryError::Copy(error) => Some(error.into()),
            QueryError::Jq(jq::Error::Io(error)) => Some(error.into()),
            QueryError::Jq(jq::Error::Task(error)) => Some(error.into()),
            // What Windows says of a process that doesn't start isn't about the file.
            QueryError::Jq(_) | QueryError::Answer(_) => None,
        }
    }
}

/// Makes the tools model (none without core).
pub(super) type ToolsSource = Arc<dyn Fn(&mut App) -> Option<Entity<Tools>> + Send + Sync>;

/// What the data previewers read from: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct DataSource {
    /// `jq_query`.
    pub query: QuerySource,
    /// Stops the query running from this source, and no other.
    pub stop: Arc<dyn Fn() + Send + Sync>,
    /// A copy on disk of a file in an archive (`archive_extract`).
    pub copy: CopySource,
    /// Makes what looks for jaq and installs it.
    pub tools: ToolsSource,
}

/// The words glint-core's jq worker is told a format by.
fn format_word(format: DataFormat) -> &'static str {
    match format {
        DataFormat::Json => "json",
        DataFormat::Yaml => "yaml",
        DataFormat::Toml => "toml",
    }
}

/// What `jq_query` answered, its values (the worker's JSON array) read as the tree shows them.
///
/// # Errors
///
/// When the worker's values aren't UTF-8 or aren't JSON.
pub(super) fn parse_answer(queried: jq::Queried) -> Result<JqAnswer, AnswerError> {
    let text = std::str::from_utf8(&queried.values)?;
    // Numbers stay as written: a big integer or 1.50 isn't turned into a float and back.
    let values = match parse_json(text)? {
        JsonValue::Array(items) => items,
        _ => Vec::new(),
    };
    Ok(JqAnswer {
        values,
        truncated: queried.truncated,
        error: queried.error.filter(|e| !e.is_empty()),
        line: queried.line,
        elapsed: queried.elapsed,
    })
}

/// glint-core's jq worker, the archive copy and the tools. Its queries run in a slot of their own,
/// so a query or a stop from another source (Quick Look beside the pane) never ends them.
pub fn core_data_source() -> DataSource {
    let slot = jq::Slot::default();
    let stops = slot.clone();
    DataSource {
        query: Arc::new(move |path, format, filter| {
            let slot = slot.clone();
            Box::pin(async move {
                let answer = jq::jq_query(path.into(), format_word(format).to_string(), filter, slot).await?;
                // The values can be many megabytes of JSON: read off the thread that runs core's tasks.
                let parsed = glint_core::host::async_runtime::spawn_blocking(move || parse_answer(answer))
                    .await
                    .map_err(TaskError::from)?;
                Ok(parsed?)
            })
        }),
        stop: Arc::new(move || stops.stop()),
        copy: core_hex_source().copy,
        tools: Arc::new(tools_model),
    }
}
