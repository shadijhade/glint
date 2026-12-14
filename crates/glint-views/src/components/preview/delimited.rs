//! A delimited file (CSV, TSV) or one of JSON Lines as a table, with the file's text on offer.
//!
//! What stands between the fields, whether the first row names the columns, and the encoding of the text are all told
//! from the file. The line under the rows (`status.rs`) says what they were taken for, and each can be changed there.
//! The file is read again for that, and once it was written since. Until then the table stays, and what is typed in
//! the filter stays after it.

mod status;
#[cfg(test)]
mod tests;

use super::find::{FindCommand, FindStatus, Searched};
use super::on_core::{self, TaskError};
use super::previewer::{Copyable, Previewer};
use super::probe::{As, TextProbe};
use super::states::{Waiting, empty};
use super::table::{Table, bar, bar_end};
use super::trouble::{Told, Trouble, cant_show};
use crate::components::menus::OpenMenu;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::data_lens::{self, Choices, TablePreview};
use glint_model::entries::FileEntry;
use gpui_kit::Task;
use status::Menu;
use std::future::Future;
use std::mem::take;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

/// Reads the start of a file of rows, in the way that is chosen.
type TableSource = Arc<
    dyn Fn(PathBuf, Choices) -> Pin<Box<dyn Future<Output = Result<TablePreview, data_lens::Error>> + Send>>
        + Send
        + Sync,
>;

/// Why a file's rows couldn't be read.
#[derive(Debug, thiserror::Error)]
enum TableError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] data_lens::Error),
}

impl From<&TableError> for Trouble {
    fn from(error: &TableError) -> Self {
        match error {
            TableError::Task(error) => error.into(),
            TableError::Read(data_lens::Error::Unread(error)) => error.into(),
            TableError::Read(data_lens::Error::Task(error)) => error.into(),
            TableError::Read(error) => Self::new(error.to_string()),
        }
    }
}

/// What came of reading the file.
enum Load {
    Waiting(Entity<Waiting>),
    /// There is nothing in it.
    Empty,
    /// It couldn't be read, and why.
    Failed(Trouble),
    /// Its table is there to see.
    Ready,
}

/// The file's text, which takes the table's place.
struct Raw {
    text: Entity<TextProbe>,
    /// What is looked for in it is said by what is around this view.
    _followed: Subscription,
}

/// A file of rows as a table, or as its text.
pub struct DelimitedPreview {
    entry: FileEntry,
    source: TableSource,
    /// How to read it, as far as that was chosen.
    chosen: Choices,
    /// How the table that is shown was read.
    shown_as: Choices,
    load: Load,
    table: Entity<Table>,
    /// Made the first time it is asked for.
    raw: Option<Raw>,
    shows_raw: bool,
    /// The menu of the line under the rows that is open.
    menu: Option<(Menu, OpenMenu)>,
    reading: Option<Task<()>>,
    /// The file was written since that read began.
    again: bool,
}

impl DelimitedPreview {
    /// The table of `entry`'s file, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let source: TableSource = Arc::new(|path, chosen| Box::pin(data_lens::inspect_tabular(path, chosen)));
        Self::with_source(entry, source, window, cx)
    }

    /// [`DelimitedPreview::new`] reading through `source` (tests pass fakes).
    fn with_source(entry: &FileEntry, source: TableSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            entry: entry.clone(),
            source,
            chosen: Choices::default(),
            shown_as: Choices::default(),
            load: Self::waiting(entry, cx),
            table: cx.new(|cx| Table::new(entry.name.clone().into(), window, cx)),
            raw: None,
            shows_raw: false,
            menu: None,
            reading: None,
            again: false,
        };
        this.read(window, cx);
        this
    }

    /// What shows until the file was read for the first time.
    fn waiting(entry: &FileEntry, cx: &mut Context<Self>) -> Load {
        Load::Waiting(cx.new(|cx| Waiting::new(entry, Some(t!("Reading the table…")), cx)))
    }

    /// Reads the file as it is chosen, instead of what is being read.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.again = false;
        let read = (self.source)(self.entry.path.clone(), self.chosen.clone());
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = on_core::try_run(read).await;
            this.update_in(cx, |this, window, cx| this.has_read(read, window, cx))
                .ok();
        }));
    }

    /// The file was read, or couldn't be.
    fn has_read(&mut self, read: Result<TablePreview, TableError>, window: &mut Window, cx: &mut Context<Self>) {
        self.reading = None;
        match read {
            Ok(table) => {
                self.table.update(cx, |shown, cx| shown.show(table, window, cx));
                self.shown_as.clone_from(&self.chosen);
                self.load = Load::Ready;
            }
            // It can't be read the way that was just chosen. The table stays, read as it was.
            Err(error) if self.chosen != self.shown_as => {
                self.chosen.clone_from(&self.shown_as);
                let notice = Notification::error(error.to_string()).title(t!("Couldn't read the table"));
                window.push_notification(notice, cx);
            }
            Err(TableError::Read(data_lens::Error::Empty)) => self.load = Load::Empty,
            Err(error) => self.load = Load::Failed(Trouble::from(&error)),
        }
        if take(&mut self.again) {
            self.read(window, cx);
        }
        cx.notify();
    }

    /// Reads the file anew, after it couldn't be.
    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load = Self::waiting(&self.entry, cx);
        self.read(window, cx);
        cx.notify();
    }

    /// The table, when there is one to see.
    fn table(&self) -> Option<&Entity<Table>> {
        matches!(self.load, Load::Ready).then_some(&self.table)
    }

    /// The file's text, while it shows in the table's place.
    fn text(&self) -> Option<&Entity<TextProbe>> {
        self.raw.as_ref().filter(|_| self.shows_raw).map(|raw| &raw.text)
    }

    /// Trades the table for the file's text, and back.
    fn toggle_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.shows_raw = !self.shows_raw;
        if self.shows_raw && self.raw.is_none() {
            self.read_raw(window, cx);
        }
        cx.notify();
    }

    /// Reads the file's text.
    fn read_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.new(|cx| TextProbe::new(&self.entry, As::Text, None, window, cx));
        let followed = cx.observe(&text, |_, _, cx| cx.notify());
        self.raw = Some(Raw {
            text,
            _followed: followed,
        });
    }

    /// Has the file's text follow what was written to it, if it was asked for.
    fn renew_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(raw) = &self.raw else { return };
        if raw.text.update(cx, |text, cx| text.renew(&self.entry, window, cx)) {
            return;
        }
        self.raw = None;
        if self.shows_raw {
            self.read_raw(window, cx);
        }
    }

    /// The bar: what the table is, the box that filters it, and what trades it for the file's text.
    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let table = self.table().map(|table| table.read(cx));
        let filter = table
            .filter(|_| !self.shows_raw)
            .map(|table| table.filter_box(cx).into_any_element());
        let (glyph, label, hint) = if self.shows_raw {
            (IconName::Table2, t!("Table"), t!("Switch to structured table grid"))
        } else {
            (IconName::FileCode, t!("Raw"), t!("Switch to raw text view"))
        };
        let trade = Button::new("table-raw")
            .outline()
            .small()
            .icon(glyph)
            .label(label)
            .tooltip(hint)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_raw(window, cx)));
        bar(theme::tokens(cx))
            .children(table.and_then(|table| table.facts(cx)))
            .child(bar_end().children(filter).child(trade))
    }
}

impl Previewer for DelimitedPreview {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Waiting(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        if let Some(text) = self.text() {
            return text.update(cx, |text, cx| text.page(page, cx));
        }
        self.table()
            .is_some_and(|table| table.update(cx, |table, cx| table.page(page, cx)))
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        match self.text() {
            Some(text) => text.read(cx).copyable(window, cx),
            None => self.table()?.read(cx).copyable(window, cx),
        }
    }

    fn copy_unread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(table) = self.table() {
            table.update(cx, |table, cx| table.copy_unread(window, cx));
        }
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.text() {
            text.update(cx, |text, cx| text.select_all(window, cx));
        } else if let Some(table) = self.table() {
            table.update(cx, |table, cx| table.select_all(window, cx));
        }
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        match self.text() {
            Some(text) => text.read(cx).searched(cx),
            None => self.table()?.read(cx).searched(cx),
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

    fn go_to_line(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.text()
            .is_some_and(|text| text.update(cx, |text, cx| text.go_to_line(window, cx)))
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.entry = entry.clone();
        // What is being read is wanted still. And a file written all the time would never be read to the end.
        if self.reading.is_some() {
            self.again = true;
        } else {
            self.read(window, cx);
        }
        self.renew_raw(window, cx);
        true
    }
}

impl Render for DelimitedPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = col().id("table-viewer").size_full().min_h_0().text_start();
        if let Some(text) = self.text() {
            let text = div().flex_1().min_h_0().child(text.clone());
            return root.child(self.bar(cx)).child(text);
        }
        match &self.load {
            Load::Waiting(waiting) => root.child(waiting.clone()),
            Load::Empty => root.child(empty(cx)),
            Load::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.try_again(window, cx)));
                root.child(cant_show(&self.entry, told, cx))
            }
            Load::Ready => root
                .child(self.bar(cx))
                .child(div().flex_1().min_h_0().child(self.table.clone()))
                .child(self.status(cx))
                .children(self.menu.as_ref().map(|(_, menu)| menu.layer())),
        }
    }
}
