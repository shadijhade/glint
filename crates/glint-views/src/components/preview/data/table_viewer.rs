//! A delimited file as a table: its rows filtered and sorted, with the file's text on offer.

use super::on_core;
use super::source::{DataSource, TableError, core_data_source};
use crate::components::preview::previewer::Previewer;
use crate::components::preview::sheet::counts_text;
use crate::components::preview::table::{Grid, filter_rows, page_rows};
use crate::components::preview::text::{TextPreview, big_icon, name_of, note_centered, redraw_after_delay, waiting};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{actions, t, theme};
use glint_core::data_lens::TablePreview;
use glint_model::entries::FileEntry;
use glint_model::format::plural;
use glint_model::paths::into_text;
use gpui_kit::Task;
use std::sync::Arc;
use std::time::Instant;

/// What the table shows.
pub(super) enum TableLoad {
    Waiting,
    Failed(TableError),
    Ready {
        table: Arc<TablePreview>,
        grid: Entity<TableState<Grid>>,
    },
}

/// A table's rows, filtered and sorted by a click on a column, with the file's text on offer.
pub struct TableViewer {
    /// The file as its listing has it, for the text view (`raw`).
    entry: FileEntry,
    path: String,
    source: DataSource,
    pub(super) load: TableLoad,
    pub(super) filter: Entity<InputState>,
    /// The file's text in place of the grid (`mode` "raw"), made the first time it is asked for.
    pub(super) raw: Option<Entity<TextPreview>>,
    pub(super) showing_raw: bool,
    started: Instant,
    generation: u64,
    task: Keep<Task<()>>,
    _filter_events: Subscription,
}

impl TableViewer {
    /// The table of `entry`'s delimited file, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, core_data_source(), window, cx)
    }

    /// [`TableViewer::new`] reading through `source` (tests pass fakes).
    pub fn with_source(entry: &FileEntry, source: DataSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let events = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        });
        let mut this = Self {
            entry: entry.clone(),
            // The previews read the file through glint-core, which takes paths as text.
            path: into_text(entry.path.clone()),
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
            let result = on_core::try_run(read).await;
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.load = match result {
                    Err(error) => TableLoad::Failed(error),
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
            filter_rows(grid, &query, cx);
        }
        cx.notify();
    }

    /// Switches between the grid and the file's text (`mode`).
    pub fn toggle_raw(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.showing_raw = !self.showing_raw;
        if self.showing_raw && self.raw.is_none() {
            let entry = self.entry.clone();
            self.raw = Some(cx.new(|cx| TextPreview::new(&entry, window, cx)));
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
                    div().w(space(40.)).child(
                        Input::new(&self.filter)
                            .small()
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
        !matches!(self.load, TableLoad::Waiting)
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        match (&self.load, &self.raw) {
            (_, Some(raw)) if self.showing_raw => raw.update(cx, |raw, cx| raw.page(page, cx)),
            (TableLoad::Ready { grid, .. }, _) => page_rows(grid, page, cx),
            _ => false,
        }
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
        .child(format!("{ms:.2} ms"))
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
                this.page(Page::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(Page::Up, cx);
            }));
        let (table, grid) = match &self.load {
            TableLoad::Waiting => {
                return root.child(waiting(self.started, Some(t!("Reading the table…")), cx));
            }
            TableLoad::Failed(error) => return root.child(big_icon(&self.path, Some(error.to_string().into()), cx)),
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
