//! JSON, YAML and TOML as a tree; CSV and TSV as a table.
//!
//! - [`DataTree`]: the values of a JSON, YAML or TOML file as a tree.
//! - [`QuerySource`] (glint-core's `jq_query` in its own process), [`parse_answer`]: the jq filter.
//! - glint_model::json_tree makes the rows, cached as [`Row`]s.
//! - [`DataTree::open_all`], [`DataTree::more`], [`DataTree::toggle`], [`DataTree::on_key_down`]: opening, paging and
//!   the keys.
//! - [`TableViewer`]: a virtualized table with a filter, sorting, and the raw text.
//! - [`TableSource`] (glint-core's `inspect_tabular`, the first 256 KB): a table's sample.
//! - [`DataPreview`], by [`data_kind`]: which preview a file gets.
//!
//! Tree: the file is read in a process of its own (so a file or filter that never ends or eats memory is stopped
//! there, not here), up to 64 MB and 100,000 values; big objects and arrays show 500 items at a time and Alt+click
//! opens everything under one. The jq filter is run by jaq, an optional tool: when it isn't installed, the error
//! says so and a card offers to install it. Once jaq is installed, the filter runs again.
//!
//! Table: the first 256 KB of the file, sampled by glint-core. The kit's `DataTable` draws only the rows on screen.
//!
//! Notes:
//! - The tree has no horizontal scroll: a row longer than the pane is cut at its end (strings are cut at 400
//!   characters anyway), and its full value is what Copy gives.
//! - The jaq card shows under the error while a filter other than `.` is in force and jaq isn't installed. The
//!   tools are first looked for when such a filter runs, not for every file: the first look can run some of
//!   them to ask their versions.
//! - The kit's `DataTable` cycles a column's sort descending, ascending, off.

use super::hex::{CopySource, core_hex_source};
use super::table::{Grid, shown_rows};
use super::text::{
    TextPreview, big_icon, entry_of, is_archived_path, name_of, note_centered, page_list, redraw_after_delay, waiting,
};
use crate::components::settings::tools::{Tools, needed};
use crate::core_bridge::{self, CallError};
use crate::dialogs::action_run::tools_model;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{actions, t, theme};
use glint_core::data_lens::TablePreview;
use glint_model::cut::Cut;
use glint_model::file_types::{DataFormat, data_format};
use glint_model::format::format_count;
use glint_model::json_tree::{
    JsonValue, PAGE, RowKey, initially_open, is_container, jq_path, parse_json, preview, size_of, tree_rows,
};
use gpui_kit::{ClipboardItem, ScrollStrategy, Task, UniformListScrollHandle};
use std::collections::HashMap;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

/// The most containers one Alt+click opens (`OPEN_ALL`): opening everything under a big one would be millions of
/// rows.
const OPEN_ALL: isize = 2000;
/// A row of the tree (`ROW`, 22 px at the usual size).
const ROW: Rems = rems(1.375);
/// How much of a delimited file is sampled.
pub const TABLE_BYTES: usize = 256 * 1024;

// ---- Where the data comes from -------------------------------------------------------------------------------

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
    /// Milliseconds.
    pub elapsed: f64,
}

/// A query: the path, the file's format and the jq filter (`.` for the file as it is).
pub type QuerySource = Arc<
    dyn Fn(String, DataFormat, String) -> Pin<Box<dyn Future<Output = Result<JqAnswer, CallError>> + Send>>
        + Send
        + Sync,
>;

/// A delimited file's first rows.
pub type TableSource =
    Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<TablePreview, String>> + Send>> + Send + Sync>;

/// Makes the tools model (none without core).
pub type ToolsSource = Arc<dyn Fn(&mut App) -> Option<Entity<Tools>> + Send + Sync>;

/// What the data previewers read from: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct DataSource {
    /// `jq_query`.
    pub query: QuerySource,
    /// Stops the query running (`jq_stop`).
    pub stop: Arc<dyn Fn() + Send + Sync>,
    /// `inspect_tabular`.
    pub table: TableSource,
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
/// When the worker's values aren't UTF-8 or aren't JSON (the message says which).
pub fn parse_answer(queried: glint_core::jq::Queried) -> Result<JqAnswer, String> {
    let text = std::str::from_utf8(&queried.values).map_err(|e| e.to_string())?;
    // Numbers stay as written: a big integer or 1.50 isn't turned into a float and back.
    let values = match parse_json(text).map_err(|e| e.to_string())? {
        JsonValue::Array(items) => items,
        _ => Vec::new(),
    };
    Ok(JqAnswer {
        values,
        truncated: queried.truncated,
        error: queried.error.filter(|e| !e.is_empty()),
        elapsed: queried.elapsed,
    })
}

/// glint-core's jq worker, `inspect_tabular`, the archive copy and the tools.
pub fn core_data_source() -> DataSource {
    DataSource {
        query: Arc::new(|path, format, filter| {
            Box::pin(async move {
                let answer = glint_core::jq::jq_query(path.into(), format_word(format).to_string(), filter)
                    .await
                    .map_err(CallError::new)?;
                // The values can be many megabytes of JSON: read off the thread that runs core's tasks.
                glint_core::host::async_runtime::spawn_blocking(move || parse_answer(answer))
                    .await
                    .map_err(|e| CallError::Failed(e.to_string()))?
                    .map_err(CallError::Failed)
            })
        }),
        stop: Arc::new(glint_core::jq::jq_stop),
        table: Arc::new(|path| {
            Box::pin(async {
                glint_core::data_lens::inspect_tabular(path.into(), TABLE_BYTES)
                    .await
                    .map_err(|e| e.to_string())
            })
        }),
        copy: core_hex_source().copy,
        tools: Arc::new(tools_model),
    }
}

// ---- Which preview a file gets -------------------------------------------------------------------------------

/// How a data file is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataKind {
    /// JSON, YAML or TOML: the values as a tree.
    Tree(DataFormat),
    /// CSV, TSV and JSON lines: the rows as a table.
    Table,
}

/// A file's way of being shown, by its extension.
pub fn data_kind(path: &str) -> Option<DataKind> {
    if let Some(format) = data_format(&entry_of(path)) {
        return Some(DataKind::Tree(format));
    }
    matches!(super::text::ext_of(path).as_str(), "csv" | "tsv" | "jsonl" | "ndjson").then_some(DataKind::Table)
}

// ---- The tree's rows -----------------------------------------------------------------------------------------

/// What kind of leaf a value is, for its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LeafKind {
    Null,
    Bool,
    Str,
    Num,
}

/// What a row shows besides its key.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Body {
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
enum KeyText {
    Index(usize),
    Name(String),
}

/// One line of the tree, with everything it shows worked out once (the rows are cached between changes).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: String,
    path: String,
    root: usize,
    depth: usize,
    /// The child index at each level below the value, to find it again (`value_at`).
    steps: Vec<usize>,
    key: Option<KeyText>,
    body: Body,
}

/// A key as the tree writes it (`keyText`): a plain word as it is, anything else in quotes.
pub fn key_text(key: &str) -> String {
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
fn build_rows(values: &[JsonValue], open: &HashMap<String, usize>) -> Vec<Row> {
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
fn value_at<'a>(values: &'a [JsonValue], root: usize, steps: &[usize]) -> Option<&'a JsonValue> {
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

/// A value as `JSON.stringify(value, null, 2)` writes it (numbers as they were written).
pub fn pretty_json(value: &JsonValue) -> String {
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
    let mut out = String::new();
    write(value, 0, &mut out);
    out
}

/// Opens `value` and the containers under it, a page of each, as many as the budget allows.
fn walk_open(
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

/// "1.2" or "34": a duration in ms as the status line says it.
fn elapsed_text(ms: f64) -> String {
    if ms < 10. {
        format!("{ms:.1}")
    } else {
        format!("{}", ms.round())
    }
}

// ---- The tree ------------------------------------------------------------------------------------------------

/// What the last query gave.
enum Answer {
    /// Not answered yet.
    Waiting,
    /// The answer.
    Values {
        values: Vec<JsonValue>,
        truncated: bool,
        error: Option<String>,
        elapsed: f64,
    },
    /// The query failed outright (the file is too big or can't be read, the filter wouldn't start, it was stopped).
    Failed(String),
}

/// A JSON, YAML or TOML file as a tree of its values, with a jq filter over it, run by jaq (installed on demand).
pub struct DataTree {
    path: String,
    format: DataFormat,
    source: DataSource,
    /// The filter box.
    typed: Entity<InputState>,
    /// The filter running or run last (`.` is the file as it is).
    filter: String,
    answer: Answer,
    running: bool,
    /// The open containers, by row id, and how many of their children show.
    open: HashMap<String, usize>,
    selected: Option<String>,
    rows: Arc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    height: std::rc::Rc<std::cell::Cell<Pixels>>,
    started: Instant,
    generation: u64,
    task: Keep<Task<()>>,
    _typed_events: Subscription,
    /// What looks for jaq and installs it: none before a filter needs jaq, or without core.
    tools: Option<Entity<Tools>>,
    /// Whether jaq was missing when the tools were last looked for.
    jaq_missing: bool,
    tools_watch: Keep<Subscription>,
}

impl DataTree {
    /// Looks for jaq, if that hasn't been done yet.
    fn look_for_jaq(&mut self, cx: &mut Context<Self>) {
        if self.tools.is_none() {
            self.tools = (self.source.tools)(cx);
            self.tools_watch.hold(
                self.tools
                    .as_ref()
                    .map(|tools| cx.observe(tools, |this, tools, cx| this.on_tools(&tools, cx))),
            );
        }
    }

    /// The tools were looked for, or jaq is being installed. Once it's installed, the filter that needed it runs
    /// again.
    fn on_tools(&mut self, tools: &Entity<Tools>, cx: &mut Context<Self>) {
        let missing = tools.read(cx).tool("jaq").is_some_and(|jaq| jaq.origin.is_none());
        if self.jaq_missing && !missing && self.filter != "." {
            self.query(cx);
        }
        self.jaq_missing = missing;
        cx.notify();
    }

    /// The card that offers to install jaq: while a filter is in force and jaq isn't there.
    fn jaq_card(&self, cx: &App) -> Option<AnyElement> {
        let tools = self.tools.as_ref().filter(|_| self.filter != ".")?;
        needed(
            tools,
            "jaq",
            t!(
                "Filters run in jaq, jq rewritten in Rust: a 5 MB program from its GitHub release, checked before it's used."
            ),
            IconName::Braces,
            cx,
        )
    }

    /// The tree of the file at `path`, read as `format` through `source` (tests pass fakes).
    pub fn with_source(
        path: String,
        format: DataFormat,
        source: DataSource,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let typed = cx.new(|cx| InputState::new(window, cx).placeholder(".items[] | select(.size > 1000) | .name"));
        let events = cx.subscribe_in(&typed, window, |this, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                let text = this.typed.read(cx).value().to_string();
                this.run(&text, window, cx);
            }
        });
        let mut this = Self {
            path,
            format,
            source,
            typed,
            filter: ".".to_string(),
            answer: Answer::Waiting,
            running: false,
            open: HashMap::new(),
            selected: None,
            rows: Arc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
            height: std::rc::Rc::default(),
            started: Instant::now(),
            generation: 0,
            task: Keep::default(),
            _typed_events: events,
            tools: None,
            jaq_missing: false,
            tools_watch: Keep::default(),
        };
        this.query(cx);
        this
    }

    /// The values the filter gave.
    fn values(&self) -> &[JsonValue] {
        match &self.answer {
            Answer::Values { values, .. } => values,
            _ => &[],
        }
    }

    /// The selected row's index among the rows.
    fn selected_index(&self) -> Option<usize> {
        let id = self.selected.as_ref()?;
        self.rows.iter().position(|row| &row.id == id)
    }

    /// The rows shown now, as text: key and value (tests read this).
    #[cfg(test)]
    pub fn row_texts(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| row_label(row, self.values().len() > 1))
            .collect()
    }

    /// Runs the query for the current filter.
    fn query(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.running = true;
        self.started = Instant::now();
        redraw_after_delay(cx);
        let (path, format, filter) = (self.path.clone(), self.format, self.filter.clone());
        let source = self.source.clone();
        let archived = is_archived_path(&self.path);
        self.task.hold(cx.spawn(async move |this, cx| {
            let result = core_bridge::run(async move {
                let path = if archived { (source.copy)(path).await? } else { path };
                (source.query)(path, format, filter).await
            })
            .await
            .map_err(CallError::from)
            .and_then(|inner| inner);
            this.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                match result {
                    Ok(answer) => {
                        this.open = initially_open(&answer.values).into_iter().collect();
                        this.selected = None;
                        this.answer = Answer::Values {
                            values: answer.values,
                            truncated: answer.truncated,
                            error: answer.error,
                            elapsed: answer.elapsed,
                        };
                    }
                    Err(CallError::Cancelled) => this.answer = Answer::Failed(t!("Stopped.").to_string()),
                    Err(CallError::Failed(reason)) => this.answer = Answer::Failed(reason),
                }
                this.running = false;
                this.rebuild();
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Scrolls the rows a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let moved = page_list(&self.scroll, down);
        if moved {
            cx.notify();
        }
        moved
    }

    /// Stops the query running.
    pub fn stop(&mut self) {
        (self.source.stop)();
    }

    /// Runs a filter (`run`): the text, or `.` when it is empty.
    pub fn run(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.typed
            .update(cx, |typed, cx| typed.set_value(text.clone(), window, cx));
        let trimmed = text.trim();
        self.filter = if trimmed.is_empty() {
            ".".to_string()
        } else {
            trimmed.to_string()
        };
        if self.filter != "." {
            self.look_for_jaq(cx);
        }
        self.query(cx);
    }

    /// Works the rows out again after the values or the open containers changed.
    fn rebuild(&mut self) {
        let rows = build_rows(self.values(), &self.open);
        self.rows = Arc::new(rows);
    }

    /// Opens or closes a container (`toggle`).
    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.open.remove(id).is_none() {
            self.open.insert(id.to_string(), PAGE);
        }
        self.rebuild();
        cx.notify();
    }

    /// Opens a container and what is under it.
    pub fn open_all(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(row) = self.rows.iter().find(|row| row.id == id).cloned() else {
            return;
        };
        let prefix = row.id.cut(..row.id.find(':').map_or(0, |at| at + 1));
        let mut open = std::mem::take(&mut self.open);
        if let Some(value) = value_at(self.values(), row.root, &row.steps) {
            let mut budget = OPEN_ALL;
            walk_open(value, &row.id, &row.path, prefix, &mut open, &mut budget);
        }
        self.open = open;
        self.rebuild();
        cx.notify();
    }

    /// Shows the next page of a big container (`more`); `id` is the "more" row's.
    pub fn more(&mut self, id: &str, cx: &mut Context<Self>) {
        let parent = id.trim_end_matches("more").trim_end_matches('\u{0}').to_string();
        let shown = self.open.get(&parent).copied().unwrap_or(PAGE) + PAGE;
        self.open.insert(parent, shown);
        self.rebuild();
        cx.notify();
    }

    /// Selects the row at `index` (kept inside the rows) and scrolls to it (`select`).
    pub fn select(&mut self, index: isize, cx: &mut Context<Self>) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        let index = index.clamp(0, last.cast_signed()).cast_unsigned();
        self.selected = Some(self.rows[index].id.clone());
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Clicking a row selects it and opens or closes it; Alt opens everything under it.
    fn click_row(&mut self, id: &str, alt: bool, cx: &mut Context<Self>) {
        self.selected = Some(id.to_string());
        let Some(row) = self.rows.iter().find(|row| row.id == id) else {
            return;
        };
        match row.body {
            Body::Container { open, .. } => {
                if alt && !open {
                    self.open_all(id, cx);
                } else {
                    self.toggle(id, cx);
                }
            }
            Body::More { .. } => self.more(id, cx),
            Body::Leaf { .. } => cx.notify(),
        }
    }

    /// Copies text, saying so.
    fn copy(text: String, what: &str, window: &mut Window, cx: &mut App) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        window.push_notification(Notification::success(t!("Copied the {what}", what = what)), cx);
    }

    /// The selected row's value as JSON, for Copy.
    fn selected_json(&self) -> Option<String> {
        let row = self.rows.iter().find(|row| Some(&row.id) == self.selected.as_ref())?;
        if matches!(row.body, Body::More { .. }) {
            return None;
        }
        value_at(self.values(), row.root, &row.steps).map(pretty_json)
    }

    /// The arrows, Home, End, Page, Enter and Ctrl+C.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = self.selected_index().map_or(-1, usize::cast_signed);
        let rows = self.rows.clone();
        let row = usize::try_from(at).ok().and_then(|i| rows.get(i));
        let key = event.keystroke.key.as_str();
        let ctrl = event.keystroke.modifiers.control || event.keystroke.modifiers.platform;
        let visible = (f32::from(self.height.get()) / (ROW.0 * f32::from(theme::rem_size(cx)))).floor();
        let page = (isize::try_from(glint_model::num::saturating_i64(visible)).unwrap_or(isize::MAX) - 1).max(1);
        match key {
            "down" => self.select(at + 1, cx),
            "up" => self.select(at - 1, cx),
            "home" => self.select(0, cx),
            "end" => self.select(rows.len().cast_signed() - 1, cx),
            "pagedown" => self.select(at + page, cx),
            "pageup" => self.select(at - page, cx),
            "right" => match row.map(|r| (&r.id, &r.body)) {
                Some((id, Body::Container { open, .. })) => {
                    if *open {
                        self.select(at + 1, cx);
                    } else {
                        let id = id.clone();
                        self.toggle(&id, cx);
                    }
                }
                _ => return,
            },
            "left" => {
                let Some(row) = row else { return };
                if matches!(row.body, Body::Container { open: true, .. }) {
                    let id = row.id.clone();
                    self.toggle(&id, cx);
                } else if let Some(parent) = rows[..at.cast_unsigned()].iter().rposition(|r| r.depth < row.depth) {
                    self.select(parent.cast_signed(), cx);
                }
            }
            "enter" | "space" => {
                let Some(row) = row else { return };
                let id = row.id.clone();
                match row.body {
                    Body::More { .. } => self.more(&id, cx),
                    Body::Container { .. } => self.toggle(&id, cx),
                    Body::Leaf { .. } => return,
                }
            }
            "c" if ctrl => {
                if let Some(json) = self.selected_json() {
                    Self::copy(json, &t!("value"), window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The filter bar: `jq`, the box, and Run or Stop.
    fn filter_bar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let action = if self.running {
            Button::new("json-stop")
                .ghost()
                .small()
                .icon(IconName::Square)
                .label(t!("Stop"))
                .on_click(cx.listener(|this, _, _, _| this.stop()))
        } else {
            Button::new("json-run")
                .ghost()
                .small()
                .label(t!("Run"))
                .tooltip(t!("Run the filter (Enter); Esc clears it"))
                .on_click(cx.listener(|this, _, window, cx| {
                    let text = this.typed.read(cx).value().to_string();
                    this.run(&text, window, cx);
                }))
        };
        row_start()
            .flex_none()
            .items_center()
            .gap(space(1.5))
            .px(space(2.))
            .py(space(1.5))
            .border_b_1()
            .border_color(t.border)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let typed = this.typed.read(cx).value().to_string();
                if event.keystroke.key == "escape" && (!typed.is_empty() || this.filter != ".") {
                    this.run("", window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .id("json-jq")
                    .ps(1.)
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XS)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.muted_foreground)
                    .tooltip(|window, cx| tooltip(t!("A jq filter, run by jaq"), window, cx))
                    .child("jq"),
            )
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.typed)
                        .small()
                        .aria_label(t!("jq filter"))
                        .font_family(theme::mono_font(cx)),
                ),
            )
            .child(action)
    }

    /// The footer: the selected value's path and its buttons, or how the query went.
    fn footer(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let many = self.values().len() > 1;
        let selected = self
            .rows
            .iter()
            .find(|row| Some(&row.id) == self.selected.as_ref())
            .filter(|row| !matches!(row.body, Body::More { .. }))
            .cloned();
        let bar = row_start()
            .h(space(8.))
            .flex_none()
            .items_center()
            .gap(space(1.))
            .px(space(2.))
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground);
        match selected {
            Some(row) => self.selection_footer(bar, &row, many, t, cx),
            None => self.status_footer(bar),
        }
    }

    /// The footer of a selected value: its path and the buttons that copy it or filter to it.
    fn selection_footer(
        &self,
        bar: Div,
        row: &Row,
        many: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path_text = format!(
            "{}{}",
            if many {
                format!("#{} ", row.root + 1)
            } else {
                String::new()
            },
            row.path
        );
        let path = row.path.clone();
        let json = self.selected_json().unwrap_or_default();
        let filterable = !many && row.path != ".";
        bar.child(
            div()
                .id("json-path")
                .role(Role::Status)
                .aria_label(path_text.clone())
                .test_support()
                .flex_1()
                .min_w_0()
                .truncate()
                .font_family(theme::mono_font(cx))
                .text_color(t.foreground)
                .child(path_text),
        )
        .child({
            let path = path.clone();
            Button::new("json-copy-path")
                .ghost()
                .compact()
                .icon(IconName::ClipboardCopy)
                .label(t!("Path"))
                .tooltip(t!("Copy its jq path"))
                .on_click(move |_, window, cx| Self::copy(path.clone(), &t!("path"), window, cx))
        })
        .child(
            Button::new("json-copy-value")
                .ghost()
                .compact()
                .icon(IconName::ClipboardCopy)
                .label(t!("Value"))
                .tooltip(t!("Copy it as JSON (Ctrl+C)"))
                .on_click(move |_, window, cx| Self::copy(json.clone(), &t!("value"), window, cx)),
        )
        .when(filterable, |this| {
            this.child(
                Button::new("json-filter-to")
                    .ghost()
                    .compact()
                    .icon(IconName::Funnel)
                    .label(t!("Filter"))
                    .tooltip(t!("Filter to it"))
                    .on_click(cx.listener(move |this, _, window, cx| this.run(&path, window, cx))),
            )
        })
        .into_any_element()
    }

    /// The footer with nothing selected: how the query went.
    fn status_footer(&self, bar: Div) -> AnyElement {
        let text: SharedString = match &self.answer {
            Answer::Values {
                values,
                truncated,
                elapsed,
                ..
            } => {
                let count = values.len();
                let what = if count == 1 { t!("value") } else { t!("values") };
                let more = if *truncated {
                    t!(" (stopped there: there were more)")
                } else {
                    SharedString::default()
                };
                let how = if self.filter == "." { t!("read") } else { t!("jaq") };
                t!(
                    "{count} {what}{more} · {how} in {ms} ms",
                    count = format_count(count),
                    what = what,
                    more = more,
                    how = how,
                    ms = elapsed_text(*elapsed)
                )
            }
            _ if self.running => t!("Running…"),
            _ => SharedString::default(),
        };
        bar.child(
            div()
                .id("json-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .truncate()
                .child(text),
        )
        .into_any_element()
    }

    /// One row of the list.
    fn tree_row(
        &self,
        index: usize,
        row: &Row,
        many: bool,
        t: &theme::Tokens,
        mono: &SharedString,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = Some(&row.id) == self.selected.as_ref();
        let indent = 1.5 + glint_model::num::nearest_f32(row.depth) * 4.;
        let id = row.id.clone();
        let click_id = id.clone();
        let base = row_start()
            .id(("json-row", index))
            .role(Role::TreeItem)
            .aria_label(row_label(row, many))
            .aria_selected(selected)
            .test_support()
            .h(ROW)
            .w_full()
            .ps(indent)
            .pe(4.)
            .gap(space(1.))
            .items_center()
            .whitespace_nowrap()
            .overflow_hidden()
            .font_family(mono.clone())
            .text_size(rems(0.8125))
            .when(selected, |this| this.bg(t.accent))
            .when(!selected, |this| this.hover(|this| this.bg(t.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.click_row(&click_id, event.modifiers.alt, cx);
                }),
            );
        if let Body::More { count } = row.body {
            let text = t!(
                "{count} more… (show {next})",
                count = format_count(count),
                next = format_count(count.min(PAGE))
            );
            return base
                .aria_label(text.clone())
                .text_color(t.primary)
                .child(div().w(space(3.5)).flex_none())
                .child(text)
                .into_any_element();
        }
        let muted = t.muted_foreground;
        let chevron = match &row.body {
            Body::Container { open, .. } => icon(if *open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size_3p5()
            .flex_none()
            .text_color(muted)
            .into_any_element(),
            _ => div().w(space(3.5)).flex_none().into_any_element(),
        };
        let key = row_key(row, many, t);
        let value = row_value(row, t);
        let base = if let Body::Container { open, .. } = row.body {
            base.aria_expanded(open)
        } else {
            base
        };
        base.child(chevron).children(key).child(value).into_any_element()
    }
}

/// The key a row starts with: its index or name, or its place among several roots.
fn row_key(row: &Row, many: bool, t: &theme::Tokens) -> Option<AnyElement> {
    let muted = t.muted_foreground;
    match &row.key {
        Some(KeyText::Index(i)) => Some(
            div()
                .flex_none()
                .text_color(muted)
                .child(format!("{i}: "))
                .into_any_element(),
        ),
        Some(KeyText::Name(name)) => Some(
            row_start()
                .flex_none()
                .child(div().text_color(t.tk_function).child(name.clone()))
                .child(div().text_color(muted).child(": "))
                .into_any_element(),
        ),
        None if many => Some(
            div()
                .flex_none()
                .text_color(muted)
                .child(format!("#{} ", row.root + 1))
                .into_any_element(),
        ),
        None => None,
    }
}

/// The value a row shows: a container's size or preview, or a leaf's text.
fn row_value(row: &Row, t: &theme::Tokens) -> AnyElement {
    let muted = t.muted_foreground;
    match &row.body {
        Body::Container {
            array,
            size,
            open,
            preview,
        } => {
            let text = if *open {
                let (a, b) = if *array { ('[', ']') } else { ('{', '}') };
                format!("{a}{}{b}", format_count(*size))
            } else {
                preview.clone()
            };
            div().text_color(muted).child(text).into_any_element()
        }
        Body::Leaf { text, kind } => match kind {
            LeafKind::Null => div().italic().text_color(muted).child("null").into_any_element(),
            LeafKind::Str => div().text_color(t.tk_string).child(text.clone()).into_any_element(),
            LeafKind::Bool => div().text_color(t.tk_keyword).child(text.clone()).into_any_element(),
            LeafKind::Num => div().text_color(t.tk_number).child(text.clone()).into_any_element(),
        },
        Body::More { .. } => div().into_any_element(),
    }
}

/// What a row says, for a screen reader and for tests: "key: value", or "key: {3}" for a container.
fn row_label(row: &Row, many: bool) -> String {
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

impl Render for DataTree {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let mono = theme::mono_font(cx);
        let root = col()
            .id("data-tree")
            .size_full()
            .min_h_0()
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollDown, _, cx| {
                this.page(true, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(false, cx);
            }));
        let bar = self.filter_bar(&t, cx);
        let error = match &self.answer {
            Answer::Values {
                error: Some(error),
                values,
                ..
            } => Some((error.clone(), !values.is_empty())),
            Answer::Failed(error) => Some((error.clone(), false)),
            _ => None,
        };
        let error = error.map(|(text, with_values)| {
            div()
                .id("json-error")
                .role(Role::Alert)
                .aria_label(SharedString::from(text.clone()))
                .test_support()
                .max_h(space(40.))
                .flex_none()
                .overflow_hidden()
                .px(space(3.))
                .py(space(2.))
                .border_b_1()
                .border_color(t.border)
                .when(with_values, |this| this.bg(t.destructive.opacity(0.05)))
                .font_family(mono.clone())
                .text_size(theme::size::XS)
                .text_color(t.destructive)
                .child(SharedString::from(text))
        });
        let body = if matches!(self.answer, Answer::Waiting) {
            waiting(self.started, None, cx)
        } else {
            let many = self.values().len() > 1;
            let rows = self.rows.clone();
            let count = rows.len();
            let tokens = t.clone();
            let mono = mono.clone();
            let height = self.height.clone();
            let measure = canvas(move |bounds, _, _| height.set(bounds.size.height), |_, (), _, _| {})
                .absolute()
                .size_full();
            let list = uniform_list(
                "json-rows",
                count,
                cx.processor(move |this, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|i| rows.get(i).map(|row| (i, row.clone())))
                        .map(|(i, row)| this.tree_row(i, &row, many, &tokens, &mono, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .size_full();
            div()
                .id("json-values")
                .role(Role::Tree)
                .aria_label(t!("Values"))
                .test_support()
                .track_focus(&self.focus)
                .tab_stop(true)
                .on_key_down(cx.listener(Self::on_key_down))
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .py(space(1.))
                .child(measure)
                .child(list)
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout())
                .into_any_element()
        };
        let card = self.jaq_card(cx);
        root.child(bar)
            .children(error)
            .children(card)
            .child(body)
            .child(self.footer(&t, cx))
    }
}

impl Focusable for DataTree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---- The table -----------------------------------------------------------------------------------------------

/// What the table shows.
enum TableLoad {
    Waiting,
    Failed(SharedString),
    Ready {
        table: Arc<TablePreview>,
        grid: Entity<TableState<Grid>>,
    },
}

/// A table's rows, filtered and sorted by a click on a column, with the file's text on offer.
pub struct TableViewer {
    path: String,
    source: DataSource,
    load: TableLoad,
    filter: Entity<InputState>,
    /// The file's text in place of the grid (`mode` "raw"), made the first time it is asked for.
    raw: Option<Entity<TextPreview>>,
    showing_raw: bool,
    started: Instant,
    generation: u64,
    task: Keep<Task<()>>,
    _filter_events: Subscription,
}

impl TableViewer {
    /// The table of the delimited file at `path`, read through `source` (tests pass fakes).
    pub fn with_source(path: String, source: DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let events = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        });
        let mut this = Self {
            path,
            source,
            load: TableLoad::Waiting,
            filter,
            raw: None,
            showing_raw: false,
            started: Instant::now(),
            generation: 0,
            task: Keep::default(),
            _filter_events: events,
        };
        this.read(window, cx);
        this
    }

    /// The rows the grid shows now, as text.
    #[cfg(test)]
    pub fn shown_cells(&self, cx: &App) -> Vec<Vec<String>> {
        match &self.load {
            TableLoad::Ready { grid, table } => {
                let delegate = grid.read(cx).delegate();
                delegate.order.iter().map(|&i| table.rows[i].clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.load = TableLoad::Waiting;
        self.started = Instant::now();
        let read = (self.source.table)(self.path.clone());
        self.task.hold(cx.spawn_in(window, async move |this, cx| {
            let result = core_bridge::run(read).await.and_then(|inner| inner);
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.load = match result {
                    Err(reason) => TableLoad::Failed(reason.into()),
                    Ok(table) => {
                        let table = Arc::new(table);
                        let rem = theme::rem_size(cx);
                        let grid_table = table.clone();
                        let grid = cx.new(|cx| {
                            TableState::new(Grid::new(grid_table, rem), window, cx)
                                .col_movable(false)
                                .row_selectable(true)
                        });
                        TableLoad::Ready { table, grid }
                    }
                };
                cx.notify();
            })
            .ok();
        }));
        redraw_after_delay(cx);
        cx.notify();
    }

    /// The filter box changed: the rows follow (the sort is kept by the grid when the filter is cleared).
    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if let TableLoad::Ready { grid, .. } = &self.load {
            grid.update(cx, |grid, cx| {
                let delegate = grid.delegate_mut();
                delegate.query.clone_from(&query);
                delegate.order = shown_rows(&delegate.table, &query, delegate.sort);
                grid.refresh(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Scrolls the rows a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        if self.showing_raw {
            return match &self.raw {
                Some(raw) => raw.update(cx, |raw, cx| raw.page(down, cx)),
                None => false,
            };
        }
        let TableLoad::Ready { grid, .. } = &self.load else {
            return false;
        };
        grid.update(cx, |grid, cx| {
            let rows = grid.delegate().order.len();
            let visible = grid.visible_range().rows().clone();
            let page = visible.len().max(2) - 1;
            let target = if down {
                (visible.end.saturating_sub(1) + page).min(rows.saturating_sub(1))
            } else {
                visible.start.saturating_sub(page)
            };
            if rows == 0 || visible.contains(&target) && visible.len() >= rows {
                return false;
            }
            grid.scroll_to_row(target, cx);
            true
        })
    }

    /// Switches between the grid and the file's text (`mode`).
    pub fn toggle_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing_raw = !self.showing_raw;
        if self.showing_raw && self.raw.is_none() {
            let path = self.path.clone();
            self.raw = Some(cx.new(|cx| TextPreview::new(path, window, cx)));
        }
        cx.notify();
    }

    /// The header: the format, the counts, how long it took, the filter and the Raw button.
    fn header(
        &self,
        table: &TablePreview,
        shown: usize,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = !self.filter.read(cx).value().trim().is_empty();
        let counts = {
            let total = format_count(table.total_rows_sampled);
            let plus = if table.truncated { "+" } else { "" };
            let cols = format_count(table.columns.len());
            if query {
                t!(
                    "{cols} cols · {shown} of {total}{plus} rows",
                    cols = cols,
                    shown = format_count(shown),
                    total = total,
                    plus = plus
                )
            } else {
                t!(
                    "{cols} cols · {total}{plus} rows",
                    cols = cols,
                    total = total,
                    plus = plus
                )
            }
        };
        let green = theme::tailwind(if t.dark { "emerald-400" } else { "emerald-600" }).unwrap_or(t.primary);
        let raw_button = Button::new("table-raw")
            .outline()
            .small()
            .icon(if self.showing_raw {
                IconName::Table2
            } else {
                IconName::FileCode
            })
            .label(if self.showing_raw { t!("Table") } else { t!("Raw") })
            .tooltip(if self.showing_raw {
                t!("Switch to structured table grid")
            } else {
                t!("Switch to raw text view")
            })
            .on_click(cx.listener(|this, _, window, cx| this.toggle_raw(window, cx)));
        row_start()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(space(2.))
            .px(space(3.))
            .py(space(2.))
            .border_b_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.2))
            .text_size(theme::size::XS)
            .child(
                row_start()
                    .id("table-format")
                    .role(Role::Group)
                    .aria_label(SharedString::from(table.format.clone()))
                    .test_support()
                    .gap(space(1.))
                    .px(space(2.))
                    .py(space(0.5))
                    .rounded(theme::size::RADIUS)
                    .bg(green.opacity(0.15))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(green)
                    .child(icon(IconName::Table2).size_3())
                    .child(SharedString::from(table.format.clone())),
            )
            .child(
                div()
                    .id("table-counts")
                    .role(Role::Status)
                    .aria_label(counts.clone())
                    .test_support()
                    .text_color(t.muted_foreground)
                    .child(counts),
            )
            .child(
                div()
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(format!("{:.2} ms", table.elapsed_ms)),
            )
            .child(
                align_row(1.)
                    .ms(0.)
                    .flex_1()
                    .justify_end()
                    .when(!self.showing_raw, |this| {
                        this.child(
                            div().w(space(40.)).child(
                                Input::new(&self.filter)
                                    .small()
                                    .aria_label(t!("Filter rows…"))
                                    .prefix(icon(IconName::Search).size_3().text_color(t.muted_foreground)),
                            ),
                        )
                    })
                    .child(raw_button),
            )
    }
}

impl Render for TableViewer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col()
            .id("table-viewer")
            .size_full()
            .min_h_0()
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollDown, _, cx| {
                this.page(true, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(false, cx);
            }));
        let (table, grid) = match &self.load {
            TableLoad::Waiting => {
                return root.child(waiting(self.started, Some(t!("Reading the table…")), cx));
            }
            TableLoad::Failed(reason) => return root.child(big_icon(&self.path, Some(reason.clone()), cx)),
            TableLoad::Ready { table, grid } => (table.clone(), grid.clone()),
        };
        let shown = grid.read(cx).delegate().order.len();
        let body = match (&self.raw, self.showing_raw) {
            (Some(raw), true) => div().flex_1().min_h_0().child(raw.clone()).into_any_element(),
            _ if table.rows.is_empty() => note_centered("table-empty", t!("This file is empty."), cx),
            _ => div()
                .flex_1()
                .min_h_0()
                .child(
                    DataTable::new(&grid)
                        .bordered(false)
                        .accessibility_label(name_of(&self.path)),
                )
                .into_any_element(),
        };
        let note = (table.truncated && !self.showing_raw).then(|| {
            let text = t!(
                "Showing the first {count} rows sampled from the file header.",
                count = format_count(table.rows.len())
            );
            div()
                .id("table-truncated")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .flex_none()
                .px(space(3.))
                .py(space(2.))
                .border_t_1()
                .border_color(t.border)
                .bg(t.muted.opacity(0.1))
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child(text)
        });
        root.child(self.header(&table, shown, &t, cx))
            .child(body)
            .children(note)
    }
}

// ---- The previewer the frame builds ---------------------------------------------------------------------------

/// What the previewer holds.
enum Shown {
    Tree(Entity<DataTree>),
    Table(Entity<TableViewer>),
    /// Not a file this shows.
    Neither,
}

/// JSON, YAML and TOML as a tree; CSV and TSV as a table.
pub struct DataPreview {
    path: String,
    shown: Shown,
}

impl DataPreview {
    /// The previewer for the file at `path`. Reading happens in the background; the view shows its loading state
    /// until then.
    pub fn new(path: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(path, core_data_source(), window, cx)
    }

    /// [`DataPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source(path: String, source: DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let file = path.clone();
        let shown = match data_kind(&path) {
            Some(DataKind::Tree(format)) => {
                Shown::Tree(cx.new(|cx| DataTree::with_source(file, format, source, window, cx)))
            }
            Some(DataKind::Table) => Shown::Table(cx.new(|cx| TableViewer::with_source(file, source, window, cx))),
            None => Shown::Neither,
        };
        Self { path, shown }
    }

    /// Scrolls the preview a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        match &self.shown {
            Shown::Tree(tree) => tree.update(cx, |tree, cx| tree.page(down, cx)),
            Shown::Table(table) => table.update(cx, |table, cx| table.page(down, cx)),
            Shown::Neither => false,
        }
    }
}

impl Render for DataPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("data-preview").size_full().min_h_0();
        match &self.shown {
            Shown::Tree(tree) => root.child(tree.clone()),
            Shown::Table(table) => root.child(table.clone()),
            Shown::Neither => root.child(big_icon(
                &self.path,
                Some(t!("This isn't a data file Glint shows as a tree or a table")),
                cx,
            )),
        }
    }
}

#[cfg(test)]
mod tests;
