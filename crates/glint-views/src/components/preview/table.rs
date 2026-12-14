//! A table that was read: its rows in the kit's `DataTable`, and a box that filters them.
//!
//! The previews of delimited files ([`super::delimited`]) and of workbooks ([`super::sheet`]) share it. Each puts what it
//! has of its own in the bar over the rows and in the line under them ([`draw`] has what is the same there too).

mod draw;
mod grid;
mod rows;

pub(super) use draw::{bar, bar_end};

use super::find::Searched;
use super::previewer::Previewer;
use crate::kit::page_view;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::data_lens::TablePreview;
use grid::Grid;

/// A table, its rows filtered and sorted.
pub(super) struct Table {
    /// The name of its file.
    file: SharedString,
    filter: Entity<InputState>,
    /// The rows, once they were read.
    grid: Option<Entity<TableState<Grid>>>,
    _typed: Subscription,
}

impl Table {
    /// The table in the file called `file`, which is still to be read.
    pub(super) fn new(file: SharedString, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let typed = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.apply_filter(cx);
            }
        });
        Self {
            file,
            filter,
            grid: None,
            _typed: typed,
        }
    }

    /// Shows `table`. If there is one already, this is the same one read again: it stays filtered, and where it is
    /// scrolled to.
    pub(super) fn show(&mut self, table: TablePreview, window: &mut Window, cx: &mut Context<Self>) {
        let rem = theme::rem_size(cx);
        if let Some(grid) = &self.grid {
            grid.update(cx, |grid, cx| {
                let columns = grid.delegate().table().columns.len();
                let widths = (1..=columns).map(|ix| grid.col_width(ix)).collect();
                grid.delegate_mut().renew(table, widths, rem);
                grid.refresh(cx);
                grid.clear_selection(cx);
                cx.notify();
            });
        } else {
            self.grid = Some(cx.new(|cx| {
                TableState::new(Grid::new(table, rem), window, cx)
                    .col_movable(false)
                    .row_selectable(true)
            }));
        }
        cx.notify();
    }

    /// Forgets the table and what is typed in the filter: another one is shown next.
    pub(super) fn start_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.grid = None;
        self.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
        cx.notify();
    }

    /// Something was typed in the filter: the rows follow.
    fn apply_filter(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value();
        if let Some(grid) = &self.grid {
            grid.update(cx, |grid, cx| {
                grid.delegate_mut().filter(&query);
                // The row that was selected is elsewhere now, or gone.
                grid.clear_selection(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The table that is shown.
    pub(super) fn shown<'a>(&self, cx: &'a App) -> Option<&'a TablePreview> {
        self.grid.as_ref().map(|grid| grid.read(cx).delegate().table())
    }

    /// The rows on offer now, as text.
    #[cfg(test)]
    pub(super) fn cells(&self, cx: &App) -> Vec<Vec<String>> {
        let Some(grid) = &self.grid else {
            return Vec::new();
        };
        let grid = grid.read(cx).delegate();
        grid.shown().iter().map(|&row| grid.table().rows[row].clone()).collect()
    }

    /// The first row in view.
    #[cfg(test)]
    pub(super) fn first_in_view(&self, cx: &App) -> Option<usize> {
        let grid = self.grid.as_ref()?.read(cx);
        Some(grid.visible_range().rows().start)
    }

    /// The box that filters them.
    #[cfg(test)]
    pub(super) fn filter(&self) -> &Entity<InputState> {
        &self.filter
    }
}

impl Previewer for Table {
    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let rows = self.grid.as_ref().map(|grid| &grid.read(cx).vertical_scroll_handle);
        rows.cloned().is_some_and(|rows| page_view(&rows, page, cx))
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        self.grid.is_some().then(|| Searched::ByBox(self.filter.clone()))
    }
}

impl Render for Table {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let rows = self.grid.as_ref().map(|grid| {
            DataTable::new(grid)
                .bordered(false)
                .accessibility_label(t!("Rows of {name}", name = self.file.clone()))
        });
        div().size_full().min_h_0().children(rows)
    }
}
