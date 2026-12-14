//! A delimited file as a table: its rows filtered and sorted, with the file's text on offer.

use super::on_core;
use super::source::{DataSource, TableError, TableSource, core_data_source};
use crate::components::preview::find::{FindCommand, FindStatus, Searched};
use crate::components::preview::previewer::{Copyable, Previewer};
use crate::components::preview::probe::{As, TextProbe};
use crate::components::preview::sheet::counts_text;
use crate::components::preview::states::{Waiting, empty};
use crate::components::preview::table::{Grid, filter_rows, page_rows};
use crate::components::preview::trouble::{Told, Trouble, cant_show};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_core::data_lens::{self, TablePreview};
use glint_model::entries::FileEntry;
use glint_model::format::{format_duration, plural};
use glint_model::paths::into_text;
use gpui_kit::Task;
use std::sync::Arc;

/// What the table shows.
pub(super) enum TableLoad {
    Waiting(Entity<Waiting>),
    /// There is nothing in the file.
    Empty,
    /// It couldn't be read, and why.
    Failed(Trouble),
    Ready {
        table: Arc<TablePreview>,
        grid: Entity<TableState<Grid>>,
    },
}

/// A table's rows, filtered and sorted by a click on a column, with the file's text on offer.
pub struct TableViewer {
    entry: FileEntry,
    source: TableSource,
    pub(super) load: TableLoad,
    pub(super) filter: Entity<InputState>,
    /// The file's text in place of the grid, made the first time it is asked for.
    pub(super) raw: Option<Entity<TextProbe>>,
    pub(super) showing_raw: bool,
    /// What is looked for in that text is said by what is around this view.
    followed: Keep<Subscription>,
    reading: Keep<Task<()>>,
    _filter_events: Subscription,
}

impl TableViewer {
    /// The table of `entry`'s delimited file, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, &core_data_source(), window, cx)
    }

    /// [`TableViewer::new`] reading through `source` (tests pass fakes).
    pub fn with_source(entry: &FileEntry, source: &DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let events = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        });
        let mut viewer = Self {
            entry: entry.clone(),
            source: source.table.clone(),
            load: Self::waiting(entry, cx),
            filter,
            raw: None,
            showing_raw: false,
            followed: Keep::default(),
            reading: Keep::default(),
            _filter_events: events,
        };
        viewer.read(window, cx);
        viewer
    }

    /// What shows while the file is read.
    fn waiting(entry: &FileEntry, cx: &mut Context<Self>) -> TableLoad {
        TableLoad::Waiting(cx.new(|cx| Waiting::new(entry, Some(t!("Reading the table…")), cx)))
    }

    /// Reads the file's table.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // glint-core takes the path as text.
        let read = (self.source)(into_text(self.entry.path.clone()));
        self.reading.hold(cx.spawn_in(window, async move |this, cx| {
            let table = on_core::try_run(read).await;
            this.update_in(cx, |this, window, cx| this.arrived(table, window, cx))
                .ok();
        }));
    }

    /// Reads the file anew, after it couldn't be.
    fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load = Self::waiting(&self.entry, cx);
        self.read(window, cx);
        cx.notify();
    }

    /// The rows the grid shows now, as text.
    #[cfg(test)]
    pub fn shown_cells(&self, cx: &App) -> Vec<Vec<String>> {
        match &self.load {
            TableLoad::Ready { grid, table } => {
                let delegate = grid.read(cx).delegate();
                delegate.shown().iter().map(|&i| table.rows[i].clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The table was read, or couldn't be.
    fn arrived(&mut self, table: Result<TablePreview, TableError>, window: &mut Window, cx: &mut Context<Self>) {
        self.load = match table {
            Err(TableError::Read(data_lens::Error::Empty)) => TableLoad::Empty,
            Err(error) => TableLoad::Failed(Trouble::from(&error)),
            Ok(table) => {
                let table = Arc::new(table);
                let rows = Grid::new(table.clone(), theme::rem_size(cx));
                let grid = cx.new(|cx| {
                    TableState::new(rows, window, cx)
                        .col_movable(false)
                        .row_selectable(true)
                });
                TableLoad::Ready { table, grid }
            }
        };
        cx.notify();
    }

    /// The filter box changed: the rows follow (the sort is kept by the grid when the filter is cleared).
    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if let TableLoad::Ready { grid, .. } = &self.load {
            filter_rows(grid, &query, cx);
        }
        cx.notify();
    }

    /// The file's text, while it shows.
    fn text(&self) -> Option<&Entity<TextProbe>> {
        self.raw.as_ref().filter(|_| self.showing_raw)
    }

    /// Switches between the grid and the file's text.
    pub fn toggle_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing_raw = !self.showing_raw;
        if self.showing_raw && self.raw.is_none() {
            let text = cx.new(|cx| TextProbe::new(&self.entry, As::Text, None, window, cx));
            self.followed.hold(cx.observe(&text, |_, _, cx| cx.notify()));
            self.raw = Some(text);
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
            .child(format_badge(&table.format, t))
            .child(counts_status(table_counts(table, query.then_some(shown)), t))
            .child(read_time(table.elapsed_ms, t, cx))
            .child(self.filter_and_raw(t, cx))
    }

    /// The filter box while the grid shows, and the button that swaps the grid and the file's text.
    fn filter_and_raw(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        align_row(1.)
            .ms(0.)
            .flex_1()
            .justify_end()
            .when(!self.showing_raw, |this| {
                this.child(
                    div().w(space(40.)).on_key_down(clears_on_escape(&self.filter)).child(
                        Input::new(&self.filter)
                            .small()
                            .cleanable(true)
                            .aria_label(t!("Filter rows…"))
                            .prefix(icon(IconName::Search).size_3().text_color(t.muted_foreground)),
                    ),
                )
            })
            .child(self.raw_button(cx))
    }

    /// Raw, or Table while the file's text shows.
    fn raw_button(&self, cx: &mut Context<Self>) -> Button {
        Button::new("table-raw")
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
            .on_click(cx.listener(|this, _, window, cx| this.toggle_raw(window, cx)))
    }
}

impl Previewer for TableViewer {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, TableLoad::Waiting(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        match (self.text(), &self.load) {
            (Some(text), _) => text.update(cx, |text, cx| text.page(page, cx)),
            (None, TableLoad::Ready { grid, .. }) => page_rows(grid, page, cx),
            (None, _) => false,
        }
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        self.text()?.read(cx).copyable(window, cx)
    }

    fn select_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.text() {
            text.update(cx, |text, cx| text.select_all(window, cx));
        }
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        match (self.text(), &self.load) {
            (Some(text), _) => text.read(cx).searched(cx),
            (None, TableLoad::Ready { .. }) => Some(Searched::ByBox(self.filter.clone())),
            (None, _) => None,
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
}

/// How many columns and rows the table has, and how many rows the filter left (`shown`) while one is typed.
fn table_counts(table: &TablePreview, shown: Option<usize>) -> SharedString {
    counts_text(table.columns.len(), shown, table.total_rows_sampled, table.truncated)
}

/// The file's format on a green badge.
fn format_badge(format: &str, t: &theme::Tokens) -> impl IntoElement {
    let green = if t.dark {
        Tailwind::Emerald400
    } else {
        Tailwind::Emerald600
    }
    .hsla();
    row_start()
        .id("table-format")
        .role(Role::Group)
        .aria_label(SharedString::from(format.to_owned()))
        .test_support()
        .gap(space(1.))
        .px(space(2.))
        .py(space(0.5))
        .rounded(theme::size::RADIUS)
        .bg(green.opacity(0.15))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(green)
        .child(icon(IconName::Table2).size_3())
        .child(SharedString::from(format.to_owned()))
}

/// The counts, as a status that a screen reader reads.
fn counts_status(counts: SharedString, t: &theme::Tokens) -> impl IntoElement {
    div()
        .id("table-counts")
        .role(Role::Status)
        .aria_label(counts.clone())
        .test_support()
        .text_color(t.muted_foreground)
        .child(counts)
}

/// How long the sample took to read, in milliseconds.
fn read_time(ms: f64, t: &theme::Tokens, cx: &App) -> impl IntoElement {
    div()
        .font_family(theme::mono_font(cx))
        .text_size(theme::size::XXS)
        .text_color(t.muted_foreground)
        .child(format_duration(ms))
}

impl Render for TableViewer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col().id("table-viewer").size_full().min_h_0().text_start();
        let (table, grid) = match &self.load {
            TableLoad::Waiting(waiting) => return root.child(waiting.clone()),
            TableLoad::Empty => return root.child(empty(cx)),
            TableLoad::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.again(window, cx)));
                return root.child(cant_show(&self.entry, told, cx));
            }
            TableLoad::Ready { table, grid } => (table.clone(), grid.clone()),
        };
        let shown = grid.read(cx).delegate().shown().len();
        let body = match (&self.raw, self.showing_raw) {
            (Some(raw), true) => div().flex_1().min_h_0().child(raw.clone()).into_any_element(),
            _ if table.rows.is_empty() => empty(cx).into_any_element(),
            _ => div()
                .flex_1()
                .min_h_0()
                .child(
                    DataTable::new(&grid)
                        .bordered(false)
                        .accessibility_label(self.entry.name.clone()),
                )
                .into_any_element(),
        };
        let note = (table.truncated && !self.showing_raw).then(|| {
            let text = t!(
                "Showing the first {rows} sampled from the file header.",
                rows = plural(table.rows.len(), "row")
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
