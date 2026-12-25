//! A table that was read: its rows in the kit's `DataTable`, and a box that filters them.
//!
//! The previews of delimited files ([`super::delimited`]) and of workbooks ([`super::sheet`]) share it. Each puts what it
//! has of its own in the bar over the rows and in the line under them ([`draw`] has what is the same there too).
//!
//! Cells, rows and columns are selected as in a spreadsheet, and copied as text that one takes apart into cells again.

mod copy;
mod draw;
mod grid;
mod rows;
#[cfg(test)]
mod tests;

pub(super) use draw::{bar, bar_end};

use super::SheetRow;
use super::find::Searched;
use super::previewer::{Copyable, Previewer, copy_text};
use crate::kit::prelude::*;
use crate::kit::{TableEvent, TableSelection, page_scroll};
use crate::{t, theme};
use glint_core::data_lens::TablePreview;
use gpui_kit::ScrollStrategy;
use grid::Grid;
#[cfg(test)]
use std::ops::RangeInclusive;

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
                let widths = (0..columns).map(|ix| grid.col_width(ix)).collect();
                grid.delegate_mut().renew(table, widths, rem);
                grid.refresh(cx);
                grid.clear_selection(cx);
                cx.notify();
            });
        } else {
            let grid = cx.new(|cx| {
                TableState::new(Grid::new(table, rem), window, cx)
                    .col_movable(false)
                    .row_selectable(true)
                    .cell_selectable(true)
                    .loop_selection(false)
            });
            cx.subscribe(&grid, |_, grid, event, cx| match event {
                TableEvent::ColumnWidthsChanged(_) => grid.update(cx, |grid, _| grid.delegate_mut().sized()),
                _ => select_for_the_menu(&grid, event, cx),
            })
            .detach();
            self.grid = Some(grid);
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
                // What was selected is elsewhere now, or gone.
                grid.clear_selection(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// Selects the cell in which something was `found`, or the whole row when its cell can't be told, and brings it into
    /// view. A filter that hides the row is taken away. Nothing is selected when the row wasn't read, or is of none of the
    /// sheets there are.
    pub(super) fn show_found(&mut self, found: Option<&SheetRow>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(grid) = self.grid.clone() else { return };
        let place = found.and_then(|found| grid.read(cx).delegate().place_of(found));
        let Some((row, column)) = place else {
            grid.update(cx, TableState::clear_selection);
            return;
        };
        let shown_at = |cx: &App| {
            let shown = grid.read(cx).delegate().shown();
            row.and_then(|row| shown.iter().position(|&shown| shown == row))
        };
        let is_hidden = row.is_some() && shown_at(cx).is_none();
        if is_hidden {
            self.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
            self.apply_filter(cx);
        }
        let at = shown_at(cx);
        grid.update(cx, |grid, cx| {
            let is_in_view = !is_hidden && at.is_some_and(|at| grid.visible_range().rows().contains(&at));
            grid.set_selection(
                match (at, column) {
                    (Some(at), Some(column)) => TableSelection::Cell(at, column),
                    (Some(at), None) => TableSelection::Row(at),
                    (None, Some(column)) => TableSelection::Column(column),
                    (None, None) => TableSelection::None,
                },
                cx,
            );
            if let (Some(at), false) = (at, is_in_view) {
                grid.vertical_scroll_handle.scroll_to_item(at, ScrollStrategy::Center);
            }
        });
    }

    /// Copies what is selected, or selects it all.
    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Keystroke { modifiers, key, .. } = &event.keystroke;
        let ctrl = modifiers.control || modifiers.platform;
        match key.as_str() {
            "a" if ctrl => self.select_all(window, cx),
            "c" if ctrl => self.copy_unread(window, cx),
            _ => return,
        }
        cx.stop_propagation();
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

    /// The rows and the columns that are selected.
    #[cfg(test)]
    pub(super) fn selected(&self, cx: &App) -> Option<(RangeInclusive<usize>, RangeInclusive<usize>)> {
        self.grid.as_ref()?.read(cx).selected_range(cx)
    }
}

/// Selects what was right-clicked, for the menu that opens there, unless it is in what is selected already.
fn select_for_the_menu(grid: &Entity<TableState<Grid>>, event: &TableEvent, cx: &mut App) {
    let clicked = match *event {
        TableEvent::RightClickedCell(row, column) => TableSelection::Cell(row, column),
        TableEvent::RightClickedRow(Some(row)) => TableSelection::Row(row),
        TableEvent::RightClickedColumn(column) => TableSelection::Column(column),
        _ => return,
    };
    grid.update(cx, |grid, cx| {
        let is_selected = grid
            .selected_range(cx)
            .is_some_and(|(rows, columns)| match (grid.selection(), &clicked) {
                (_, TableSelection::Cell(row, column)) => rows.contains(row) && columns.contains(column),
                (TableSelection::Row(_), TableSelection::Row(row)) => rows.contains(row),
                (TableSelection::Column(_), TableSelection::Column(column)) => columns.contains(column),
                _ => false,
            });
        if !is_selected {
            grid.set_selection(clicked, cx);
        }
    });
}

impl Previewer for Table {
    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let rows = self.grid.as_ref().map(|grid| &grid.read(cx).vertical_scroll_handle);
        let moved = rows.is_some_and(|rows| page_scroll(rows, page));
        if moved {
            cx.notify();
        }
        moved
    }

    fn copyable(&self, window: &Window, cx: &App) -> Option<Copyable> {
        let grid = self.grid.as_ref()?.read(cx);
        if grid.selected_range(cx).is_some() {
            Some(Copyable::Unread)
        } else {
            let has_keyboard = grid.focus_handle(cx).is_focused(window);
            has_keyboard.then(|| Copyable::Text(SharedString::default()))
        }
    }

    fn copy_unread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self
            .grid
            .as_ref()
            .and_then(|grid| copy::selected_text(grid.read(cx), cx));
        if let Some(text) = text {
            copy_text(&text.into(), window, cx);
        }
    }

    fn select_all(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(grid) = &self.grid {
            grid.update(cx, TableState::select_all);
        }
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        self.grid.is_some().then(|| Searched::ByBox(self.filter.clone()))
    }
}

impl Render for Table {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = t!("Rows of {name}", name = self.file.clone());
        let rows = self.grid.clone().map(|grid| {
            let rows = fitted(move |bounds, _, cx| {
                grid.update(cx, |grid, cx| {
                    if grid.delegate_mut().fill(bounds.size.width, cx) {
                        grid.refresh(cx);
                    }
                });
                let rows = DataTable::new(&grid).bordered(false).accessibility_label(label);
                rows.into_any_element()
            });
            rows.size_full()
        });
        div()
            .size_full()
            .min_h_0()
            .on_key_down(cx.listener(Self::on_key_down))
            .children(rows)
    }
}
