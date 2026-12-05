//! A delimited file as a table: its rows filtered and sorted, with the file's text on offer.

use super::*;

/// What the table shows.
pub(super) enum TableLoad {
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
