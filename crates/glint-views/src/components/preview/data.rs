//! JSON, JSON Lines, YAML and TOML as a tree.
//!
//! The file is read in a process of its own (so a file or filter that never ends or eats memory is stopped there, not
//! here), up to 64 MB and 100,000 values; big objects and arrays show 500 items at a time and Alt+click opens
//! everything under one.

mod draw;
mod rows;
mod source;

use super::choose::is_empty;
use super::find::{FindCommand, FindStatus, Searched};
use super::on_core;
use super::previewer::{Copyable, Previewer};
use super::probe::{Raw, TextProbe};
use super::states::Waiting;
use crate::components::settings::tools::Tools;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{clipboard, t, theme};
use glint_core::jq;
use glint_model::cut::Cut;
use glint_model::entries::{FileEntry, is_archived};
use glint_model::file_types::DataFormat;
use glint_model::json_tree::{JsonValue, PAGE, initially_open, size_of};
use glint_model::paths::into_text;
use gpui_kit::{ScrollStrategy, Task, UniformListScrollHandle};
use rows::{Body, Row, build_rows, pretty_json, value_at, walk_open};
use std::collections::HashMap;
use std::sync::Arc;

pub use source::{DataSource, QueryError, core_data_source};

/// The most containers one Alt+click opens (`OPEN_ALL`): opening everything under a big one would be millions of
/// rows.
const OPEN_ALL: isize = 2000;
/// A row of the tree (`ROW`, 22 px at the usual size).
const ROW: Rems = rems(1.375);

/// What the tree's Copy puts on the clipboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Copied {
    /// The selected row's jq path.
    Path,
    /// The selected row's value, as JSON.
    Value,
}

/// The row selected.
struct Selected {
    id: String,
    /// Its index among the rows. `None` while it has none, in a container that was closed.
    at: Option<usize>,
}

/// What the last query gave.
enum Answer {
    /// Not answered yet.
    Waiting(Entity<Waiting>),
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
    entry: FileEntry,
    format: DataFormat,
    source: DataSource,
    /// The filter box.
    typed: Entity<InputState>,
    /// The filter running or run last (`.` is the file as it is).
    filter: String,
    answer: Answer,
    /// The file's text, for one that isn't the data its name says: under the line that says why, in the tree's place.
    /// Made the first time it is shown, and kept with what is looked for in it.
    raw: Option<Raw>,
    /// That text, while it shows.
    shown_raw: Option<Entity<TextProbe>>,
    running: bool,
    /// The file was written since that query began.
    again: bool,
    /// The filter that gave the values which are open and selected here.
    answered: Option<String>,
    /// The open containers, by row id, and how many of their children show.
    open: HashMap<String, usize>,
    selected: Option<Selected>,
    rows: Arc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    height: std::rc::Rc<std::cell::Cell<Pixels>>,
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
    fn look_for_jaq(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tools.is_none() {
            self.tools = (self.source.tools)(cx);
            self.tools_watch.hold(self.tools.as_ref().map(|tools| {
                cx.observe_in(tools, window, |this, tools, window, cx| {
                    this.on_tools(&tools, window, cx);
                })
            }));
        }
    }

    /// The tools were looked for, or jaq is being installed. Once it's installed, the filter that needed it runs
    /// again.
    fn on_tools(&mut self, tools: &Entity<Tools>, window: &mut Window, cx: &mut Context<Self>) {
        let missing = tools.read(cx).tool("jaq").is_some_and(|jaq| jaq.origin.is_none());
        if self.jaq_missing && !missing && self.filter != "." {
            self.query(window, cx);
        }
        self.jaq_missing = missing;
        cx.notify();
    }

    /// The tree of `entry`'s file, read as `format` in the background.
    pub fn new(entry: &FileEntry, format: DataFormat, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, format, core_data_source(), window, cx)
    }

    /// [`DataTree::new`] reading through `source` (tests pass fakes).
    pub fn with_source(
        entry: &FileEntry,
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
            entry: entry.clone(),
            format,
            source,
            typed,
            filter: ".".to_string(),
            answer: Answer::Waiting(cx.new(|cx| Waiting::new(entry, None, cx))),
            raw: None,
            shown_raw: None,
            running: false,
            again: false,
            answered: None,
            open: HashMap::new(),
            selected: None,
            rows: Arc::new(Vec::new()),
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle().tab_stop(true),
            height: std::rc::Rc::default(),
            task: Keep::default(),
            _typed_events: events,
            tools: None,
            jaq_missing: false,
            tools_watch: Keep::default(),
        };
        cx.on_release(|this, cx| this.free_values(cx)).detach();
        this.query(window, cx);
        this
    }

    /// Has the values freed on a background thread. A big file has millions of them and each is freed on its own,
    /// which held the window up when the tree was left or read again.
    fn free_values(&mut self, cx: &App) {
        if let Answer::Values { values, .. } = &mut self.answer {
            let values = std::mem::take(values);
            cx.background_spawn(async move { drop(values) }).detach();
        }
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
        self.selected.as_ref()?.at
    }

    /// The selected row, when it is a value (and not the "more" of a big container).
    fn selected_value(&self) -> Option<&Row> {
        self.rows
            .get(self.selected_index()?)
            .filter(|row| !matches!(row.body, Body::More { .. }))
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
    fn query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.running = true;
        self.again = false;
        // glint-core takes the path as text.
        let path = into_text(self.entry.path.clone());
        let (format, filter) = (self.format, self.filter.clone());
        let source = self.source.clone();
        let archived = is_archived(&self.entry);
        self.task.hold(cx.spawn_in(window, async move |this, cx| {
            let result = on_core::try_run(async move {
                let path = if archived { (source.copy)(path).await? } else { path };
                (source.query)(path, format, filter).await
            })
            .await;
            this.update_in(cx, |this, window, cx| {
                let wrong = result.as_ref().ok().and_then(|answer| answer.line);
                this.free_values(cx);
                match result {
                    Ok(answer) => {
                        // The same filter over the file as it is now leaves the tree as it was looked at. One saved
                        // half-way has no values for a moment, and is no other tree either.
                        if !answer.values.is_empty() && this.answered.as_ref() != Some(&this.filter) {
                            this.open = initially_open(&answer.values).into_iter().collect();
                            this.selected = None;
                            this.answered = Some(this.filter.clone());
                        }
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
                this.show_raw(wrong, window, cx);
                this.rebuild();
                if this.again {
                    this.query(window, cx);
                }
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    /// Whether the file was read and isn't the data its name says, such as JSON with comments in it, or has nothing in
    /// it.
    fn is_other_text(&self) -> bool {
        self.filter == "."
            && match &self.answer {
                // An empty TOML file is a table with nothing in it.
                Answer::Values { values, .. } => {
                    values.is_empty() || is_empty(&self.entry) && values.iter().all(|value| size_of(value) == 0)
                }
                Answer::Failed(QueryError::Jq(error)) => {
                    matches!(error, jq::Error::TooBig | jq::Error::FileMemory | jq::Error::TooSlow)
                }
                Answer::Waiting(_) | Answer::Failed(_) => false,
            }
    }

    /// Has the file's text show in the tree's place when that is all there is to see of it, with the line that is
    /// `wrong` marked.
    fn show_raw(&mut self, wrong: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_other_text() {
            if let Some(text) = self.shown_raw.take() {
                text.update(cx, |text, cx| text.show_wrong(None, window, cx));
            }
            return;
        }
        let renews = self
            .raw
            .as_ref()
            .is_some_and(|raw| raw.text.update(cx, |text, cx| text.renew(&self.entry, window, cx)));
        if !renews {
            self.raw = Some(Raw::new(&self.entry, window, cx));
        }
        self.shown_raw = self.raw.as_ref().map(|raw| raw.text.clone());
        if let Some(text) = &self.shown_raw {
            text.update(cx, |text, cx| text.show_wrong(wrong, window, cx));
        }
    }

    /// The file's text, while it shows in the tree's place.
    fn text(&self) -> Option<&Entity<TextProbe>> {
        self.shown_raw.as_ref()
    }

    /// Stops the query running, which isn't begun again for a file written meanwhile.
    pub fn stop(&mut self) {
        self.again = false;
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
            self.look_for_jaq(window, cx);
        }
        self.query(window, cx);
    }

    /// Works the rows out again after the values or the open containers changed, and where the selected one is now.
    fn rebuild(&mut self) {
        let rows = build_rows(self.values(), &self.open);
        if let Some(selected) = &mut self.selected {
            selected.at = rows.iter().position(|row| row.id == selected.id);
        }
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
    fn open_all(&mut self, row: &Row, cx: &mut Context<Self>) {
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
        self.selected = Some(Selected {
            id: self.rows[index].id.clone(),
            at: Some(index),
        });
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Clicking the row drawn at `index` with this id selects it and opens or closes it; Alt opens everything under it.
    fn click_row(&mut self, index: usize, id: &str, alt: bool, cx: &mut Context<Self>) {
        let rows = self.rows.clone();
        // An answer that came since the row was drawn has other rows.
        let Some(row) = rows.get(index).filter(|row| row.id == id) else {
            return;
        };
        self.selected = Some(Selected {
            id: id.to_string(),
            at: Some(index),
        });
        match row.body {
            Body::Container { open, .. } => {
                if alt && !open {
                    self.open_all(row, cx);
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
        let Some(row) = self.selected_value() else {
            return;
        };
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
            "c" if ctrl && self.selected_value().is_some() => self.copy_selected(window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Previewer for DataTree {
    fn is_ready(&self, cx: &App) -> bool {
        !matches!(self.answer, Answer::Waiting(_)) && self.text().is_none_or(|text| text.read(cx).is_ready(cx))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        match self.text() {
            Some(text) => text.update(cx, |text, cx| text.page(page, cx)),
            None => crate::kit::page_view(&self.scroll, page, cx),
        }
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        match self.text() {
            Some(text) => text.read(cx).copyable(window, cx),
            None => self.selected_value().map(|_| Copyable::Value),
        }
    }

    fn copy_unread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy_selected(window, cx);
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.text() {
            text.update(cx, |text, cx| text.select_all(window, cx));
        }
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        match self.text() {
            Some(text) => text.read(cx).searched(cx),
            None => Some(Searched::ByBox(self.typed.clone())),
        }
    }

    fn find_with(&mut self, command: FindCommand, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.text() {
            text.update(cx, |text, cx| text.find_with(command, window, cx));
        }
    }

    fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.text()?.read(cx).find_status(cx)
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.entry = entry.clone();
        // A file written all the time would never be read to its end if each time began it anew.
        if self.running {
            self.again = true;
        } else {
            self.query(window, cx);
        }
        true
    }

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.text()
            .is_some_and(|text| text.update(cx, |text, cx| text.go_to_line(window, cx)))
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

#[cfg(test)]
mod tests;
