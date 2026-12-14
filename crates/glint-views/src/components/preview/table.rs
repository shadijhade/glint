//! A table of cells with a filter and sorting: what the data preview (CSV, TSV, JSON lines) and the workbook
//! preview show in the kit's `DataTable`.

mod rows;

use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_core::data_lens::{ColumnKind, TablePreview};
use std::sync::Arc;

/// The grid's columns and rows for the kit's `DataTable`.
pub(super) struct Grid {
    table: Arc<TablePreview>,
    /// All the rows in the order they are sorted in, as indices into the table's, so a key typed in the filter sorts
    /// nothing again.
    sorted: Vec<usize>,
    /// Those of them the filter matches, which are the ones shown.
    shown: Vec<usize>,
    /// What the filter box says.
    query: String,
    widths: Vec<Pixels>,
}

impl Grid {
    pub(super) fn new(table: Arc<TablePreview>, rem: Pixels) -> Self {
        // A column is as wide as its widest cell in the first rows (and its name and icon), between 3 and 16 rems.
        let widths = table
            .columns
            .iter()
            .enumerate()
            .map(|(i, column)| {
                let widest = table
                    .rows
                    .iter()
                    .take(100)
                    .map(|row| row.get(i).map_or(0, |cell| cell.chars().count()))
                    .max()
                    .unwrap_or(0)
                    .max(column.name.chars().count() + 4)
                    .min(40);
                rem * (glint_model::num::nearest_f32(widest) * 0.42 + 1.75).clamp(3., 16.)
            })
            .collect();
        let sorted = rows::sorted(&table, None);
        Self {
            table,
            shown: sorted.clone(),
            sorted,
            query: String::new(),
            widths,
        }
    }

    /// The rows shown, in order, as indices into the table's.
    pub(super) fn shown(&self) -> &[usize] {
        &self.shown
    }

    fn filter(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.shown = rows::matching(&self.table, &self.sorted, query);
    }

    /// Sorts by a column (the table's, without the # column) and whether it is descending, or not at all.
    fn sort(&mut self, by: Option<(usize, bool)>) {
        self.sorted = rows::sorted(&self.table, by);
        self.shown = rows::matching(&self.table, &self.sorted, &self.query);
    }

    fn cell(&self, row: usize, column: usize) -> &str {
        self.shown
            .get(row)
            .and_then(|&i| self.table.rows.get(i))
            .and_then(|cells| cells.get(column))
            .map_or("", String::as_str)
    }
}

/// The filter box changed: the grid shows the rows with `query` in a cell, in the sort it had.
pub(super) fn filter_rows(grid: &Entity<TableState<Grid>>, query: &str, cx: &mut App) {
    grid.update(cx, |grid, cx| {
        grid.delegate_mut().filter(query);
        grid.refresh(cx);
        cx.notify();
    });
}

/// Scrolls the grid's rows a page (Page Down and Page Up in Quick Look). Returns whether it moved.
pub(super) fn page_rows(grid: &Entity<TableState<Grid>>, page: Page, cx: &mut App) -> bool {
    grid.update(cx, |grid, cx| {
        let rows = grid.delegate().shown.len();
        let visible = grid.visible_range().rows().clone();
        let step = visible.len().max(2) - 1;
        let target = match page {
            Page::Down => (visible.end.saturating_sub(1) + step).min(rows.saturating_sub(1)),
            Page::Up => visible.start.saturating_sub(step),
        };
        if rows == 0 || visible.contains(&target) && visible.len() >= rows {
            return false;
        }
        grid.scroll_to_row(target, cx);
        true
    })
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        self.table.columns.len() + 1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn column(&self, ix: usize, _: &App) -> Column {
        if ix == 0 {
            return Column::new("row", "#")
                .width(px(56.))
                .text_right()
                .resizable(false)
                .movable(false);
        }
        let column = &self.table.columns[ix - 1];
        Column::new(format!("column-{ix}"), column.name.clone())
            .width(self.widths.get(ix - 1).copied().unwrap_or(px(120.)))
            .movable(false)
            .sortable()
            .when(column.kind == ColumnKind::Number, Column::text_right)
    }

    fn perform_sort(
        &mut self,
        ix: usize,
        sort: component::table::ColumnSort,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) {
        use gpui_kit::component::table::ColumnSort;
        self.sort(match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((ix - 1, false)),
            ColumnSort::Descending => Some((ix - 1, true)),
        });
    }

    fn render_th(&mut self, ix: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        if ix == 0 {
            return div()
                .w_full()
                .text_color(t.muted_foreground)
                .child("#")
                .into_any_element();
        }
        let column = &self.table.columns[ix - 1];
        let (glyph, tone) = match column.kind {
            ColumnKind::Number => (IconName::Hash, Tailwind::Amber500),
            ColumnKind::Boolean => (IconName::ToggleLeft, Tailwind::Emerald500),
            ColumnKind::Text => (IconName::Type, Tailwind::Sky500),
        };
        let title: SharedString = column.name.clone().into();
        row_start()
            .id(("table-th", ix))
            .w_full()
            .min_w_0()
            .gap(space(1.5))
            .tooltip(move |window, cx| tooltip(title.clone(), window, cx))
            .child(icon(glyph).size_3().flex_none().text_color(tone.hsla()))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(isolate(column.name.clone())),
            )
            .into_any_element()
    }

    fn render_td(
        &mut self,
        row: usize,
        ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        if ix == 0 {
            return div()
                .w_full()
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child((row + 1).to_string())
                .into_any_element();
        }
        let value = self.cell(row, ix - 1).to_string();
        let tone = match self.table.columns[ix - 1].kind {
            ColumnKind::Number => Some(if t.dark { Tailwind::Amber400 } else { Tailwind::Amber700 }.hsla()),
            ColumnKind::Boolean => Some(
                if t.dark {
                    Tailwind::Emerald400
                } else {
                    Tailwind::Emerald600
                }
                .hsla(),
            ),
            ColumnKind::Text => None,
        };
        div()
            .w_full()
            .truncate()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .when_some(tone, Styled::text_color)
            .child(value)
            .into_any_element()
    }

    fn cell_label(&self, row: usize, ix: usize, _: &App) -> Option<SharedString> {
        if ix == 0 {
            return Some((row + 1).to_string().into());
        }
        Some(self.cell(row, ix - 1).to_string().into())
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let t = theme::tokens(cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
            .child(t!("No rows match."))
    }
}
