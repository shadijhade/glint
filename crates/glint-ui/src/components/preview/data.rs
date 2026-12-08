//! JSON, YAML and TOML as a tree; CSV and TSV as a table.
//!
//! - [`DataTree`]: the values of a JSON, YAML or TOML file as a tree.
//! - [`QuerySource`] (glint-core's `jq_query` in its own process), [`parse_answer`]: the jq filter.
//! - `glint_model::json_tree` makes the rows, cached as [`Row`]s.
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

mod draw;
mod rows;
mod source;
mod table_viewer;

use super::on_core;
use super::table::{Grid, filter_rows, page_rows};
use super::text::{
    TextPreview, big_icon, entry_of, is_archived_path, name_of, note_centered, page_list, redraw_after_delay, waiting,
};
use crate::components::settings::tools::{Tools, needed};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{actions, t, theme};
use glint_core::data_lens::TablePreview;
use glint_model::cut::Cut;
use glint_model::file_types::{DataFormat, data_format};
use glint_model::format::format_count;
use glint_model::json_tree::{JsonValue, PAGE, initially_open};
use gpui_kit::{ClipboardItem, ScrollStrategy, Task, UniformListScrollHandle};
use rows::{Body, KeyText, LeafKind, Row, build_rows, pretty_json, row_label, value_at, walk_open};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

pub use source::{DataSource, QueryError, TableError, core_data_source};
pub use table_viewer::TableViewer;

/// The most containers one Alt+click opens (`OPEN_ALL`): opening everything under a big one would be millions of
/// rows.
const OPEN_ALL: isize = 2000;
/// A row of the tree (`ROW`, 22 px at the usual size).
const ROW: Rems = rems(1.375);
/// How much of a delimited file is sampled.
pub const TABLE_BYTES: usize = 256 * 1024;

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
    Failed(QueryError),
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
            let result = on_core::try_run(async move {
                let path = if archived { (source.copy)(path).await? } else { path };
                (source.query)(path, format, filter).await
            })
            .await;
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
                    Err(error) => this.answer = Answer::Failed(error),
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
}

impl Focusable for DataTree {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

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
