//! A table of cells with a filter and sorting: what the data preview (CSV, TSV, JSON lines) and the workbook
//! preview show in the kit's `DataTable`.

use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_core::data_lens::{ColumnKind, TablePreview};
use std::cmp::Ordering;
use std::sync::Arc;

/// The number a cell reads as: zero for an empty or blank one, none for text that isn't a number.
fn cell_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Some(0.);
    }
    trimmed.parse::<f64>().ok().filter(|n| !n.is_nan())
}

/// The rows of a table to show, as indices: the ones with `query` in a cell (any case), sorted by a column when one is
/// chosen. In a column of numbers, the numbers come first by value and any text after them. Core calls a column one of
/// numbers from its first hundred rows, so text can follow. Anything else is sorted in the user's language with digits
/// read as numbers.
pub(super) fn shown_rows(table: &TablePreview, query: &str, sort: Option<(usize, bool)>) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut rows: Vec<usize> = (0..table.rows.len())
        .filter(|&i| q.is_empty() || table.rows[i].iter().any(|cell| cell.to_lowercase().contains(&q)))
        .collect();
    if let Some((column, descending)) = sort {
        let numeric = table.columns.get(column).is_some_and(|c| c.kind == ColumnKind::Number);
        let cell = |row: usize| table.rows[row].get(column).map_or("", String::as_str);
        let text = |a: usize, b: usize| glint_model::collate::compare_base_numeric(cell(a), cell(b));
        rows.sort_by(|&a, &b| {
            // Numbers apart from text, as comparing a number with text by the language ("1e3" before "5x" before
            // "999") would make a cycle with the numbers' own order.
            let ordering = if numeric {
                match (cell_number(cell(a)), cell_number(cell(b))) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (Some(_), None) => Ordering::Less,
                    (None, Some(_)) => Ordering::Greater,
                    (None, None) => text(a, b),
                }
            } else {
                text(a, b)
            };
            if descending { ordering.reverse() } else { ordering }
        });
    }
    rows
}

/// The grid's columns and rows for the kit's `DataTable`.
pub(super) struct Grid {
    pub table: Arc<TablePreview>,
    /// The rows shown, as indices into the table's.
    pub order: Vec<usize>,
    pub query: String,
    /// The sorted column (the table's, without the # column) and whether it is descending.
    pub sort: Option<(usize, bool)>,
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
        let order = shown_rows(&table, "", None);
        Self {
            table,
            order,
            query: String::new(),
            sort: None,
            widths,
        }
    }

    fn cell(&self, row: usize, column: usize) -> &str {
        self.order
            .get(row)
            .and_then(|&i| self.table.rows.get(i))
            .and_then(|cells| cells.get(column))
            .map_or("", String::as_str)
    }
}

/// The filter box changed: the grid shows the rows with `query` in a cell, in the sort it had.
pub(super) fn filter_rows(grid: &Entity<TableState<Grid>>, query: &str, cx: &mut App) {
    grid.update(cx, |grid, cx| {
        let delegate = grid.delegate_mut();
        query.clone_into(&mut delegate.query);
        delegate.order = shown_rows(&delegate.table, query, delegate.sort);
        grid.refresh(cx);
        cx.notify();
    });
}

/// Scrolls the grid's rows a page (Page Down and Page Up in Quick Look). Returns whether it moved.
pub(super) fn page_rows(grid: &Entity<TableState<Grid>>, page: Page, cx: &mut App) -> bool {
    grid.update(cx, |grid, cx| {
        let rows = grid.delegate().order.len();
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
        self.order.len()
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
        let sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((ix - 1, false)),
            ColumnSort::Descending => Some((ix - 1, true)),
        };
        self.sort = sort;
        self.order = shown_rows(&self.table, &self.query, sort);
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
