//! JSON, YAML and TOML as a tree; CSV and TSV as a table.
//!
//! For the tree, the file is read in a process of its own (so a file or filter that never ends or eats memory is
//! stopped there, not here), up to 64 MB and 100,000 values; big objects and arrays show 500 items at a time and
//! Alt+click opens everything under one.

mod draw;
mod rows;
mod source;
mod table_viewer;

use super::on_core;
use super::text::{big_icon, entry_of, is_archived_path, redraw_after_delay};
use crate::components::settings::tools::Tools;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{clipboard, t, theme};
use glint_model::cut::Cut;
use glint_model::entries::FileEntry;
use glint_model::file_types::{DataFormat, data_format};
use glint_model::json_tree::{JsonValue, PAGE, initially_open};
use glint_model::paths::into_text;
use gpui_kit::{ScrollStrategy, Task, UniformListScrollHandle};
use rows::{Body, Row, build_rows, pretty_json, value_at, walk_open};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

pub use source::{DataSource, QueryError, core_data_source};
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
#[must_use]
pub fn data_kind(path: &str) -> Option<DataKind> {
    if let Some(format) = data_format(&entry_of(path)) {
        return Some(DataKind::Tree(format));
    }
    matches!(super::text::ext_of(path).as_str(), "csv" | "tsv" | "jsonl" | "ndjson").then_some(DataKind::Table)
}

/// What the tree's Copy puts on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copied {
    /// The selected row's jq path.
    Path,
    /// The selected row's value, as JSON.
    Value,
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
    #[must_use]
    pub fn row_texts(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|row| rows::row_label(row, self.values().len() > 1))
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
    pub fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        crate::kit::page_view(&self.scroll, page, cx)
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

    /// Copies the selected row's jq path or its value, saying whether it was copied.
    fn copy(text: String, what: Copied, window: &mut Window, cx: &mut App) {
        let notice = match (clipboard::copy_text(cx, text), what) {
            (Ok(()), Copied::Path) => Notification::success(t!("Copied the path")),
            (Ok(()), Copied::Value) => Notification::success(t!("Copied the value")),
            (Err(clipboard::NotCopied), Copied::Path) => clipboard::not_copied(t!("Couldn't copy the path")),
            (Err(clipboard::NotCopied), Copied::Value) => clipboard::not_copied(t!("Couldn't copy the value")),
        };
        window.push_notification(notice, cx);
    }

    /// Copies the selected row's value as JSON (Value and Ctrl+C). It is made JSON only here, as a document's root
    /// can be many megabytes of it.
    fn copy_selected(&self, window: &mut Window, cx: &mut App) {
        let Some(row) = self.rows.iter().find(|row| Some(&row.id) == self.selected.as_ref()) else {
            return;
        };
        if matches!(row.body, Body::More { .. }) {
            return;
        }
        if let Some(value) = value_at(self.values(), row.root, &row.steps) {
            Self::copy(pretty_json(value), Copied::Value, window, cx);
        }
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
            "c" if ctrl => self.copy_selected(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Drop for DataTree {
    // Nothing is left to show the answer of the query under way, and each preview's queries run in a slot of their
    // own, which no newer query from another preview ends.
    fn drop(&mut self) {
        (self.source.stop)();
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
    /// The previewer for `entry`'s file. Reading happens in the background; the view shows its loading state until
    /// then.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, core_data_source(), window, cx)
    }

    /// [`DataPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source(entry: &FileEntry, source: DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // The previews read the file through glint-core, which takes paths as text.
        let path = into_text(entry.path.clone());
        let file = path.clone();
        let shown = match data_kind(&path) {
            Some(DataKind::Tree(format)) => {
                Shown::Tree(cx.new(|cx| DataTree::with_source(file, format, source, window, cx)))
            }
            Some(DataKind::Table) => Shown::Table(cx.new(|cx| TableViewer::with_source(entry, source, window, cx))),
            None => Shown::Neither,
        };
        Self { path, shown }
    }

    /// Scrolls the preview a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        match &self.shown {
            Shown::Tree(tree) => tree.update(cx, |tree, cx| tree.page(page, cx)),
            Shown::Table(table) => table.update(cx, |table, cx| table.page(page, cx)),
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
