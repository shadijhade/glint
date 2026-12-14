//! A table's rows and columns as the kit's `DataTable` asks for them: which rows are shown, in which order, how wide
//! the columns are, and what a cell looks like.

use super::rows;
use crate::kit::one_line;
use crate::kit::prelude::*;
use crate::theme::{Tailwind, Tone};
use crate::{t, theme};
use glint_core::data_lens::{ColumnKind, TablePreview};
use glint_model::num::nearest_f32;
use gpui_kit::component::table::ColumnSort;

/// The table, with a column of the rows' numbers before its own.
pub(super) struct Grid {
    table: TablePreview,
    /// The column it is sorted by, and whether the largest comes first.
    sort: Option<(usize, bool)>,
    /// All the rows in that order, as indices into the table's, so a key typed in the filter sorts nothing again.
    sorted: Vec<usize>,
    /// Those of them the filter leaves, which are the ones shown.
    shown: Vec<usize>,
    /// What the filter box says.
    query: String,
    widths: Vec<Pixels>,
}

impl Grid {
    /// All the rows of `table`, in the file's order.
    pub(super) fn new(table: TablePreview, rem: Pixels) -> Self {
        let mut grid = Self {
            widths: widths_of(&table, rem),
            table,
            sort: None,
            sorted: Vec::new(),
            shown: Vec::new(),
            query: String::new(),
        };
        grid.order();
        grid
    }

    /// Takes `table` for the one before, which is read again from the same file, and filters it as that was. If it has
    /// the same columns, they stay sorted, and as wide as they are now, which is `widths`.
    pub(super) fn renew(&mut self, table: TablePreview, widths: Option<Vec<Pixels>>, rem: Pixels) {
        let names = |table: &TablePreview| Vec::from_iter(table.columns.iter().map(|column| column.name.clone()));
        match widths {
            Some(widths) if names(&table) == names(&self.table) => self.widths = widths,
            _ => {
                self.widths = widths_of(&table, rem);
                self.sort = None;
            }
        }
        self.table = table;
        self.order();
    }

    pub(super) fn table(&self) -> &TablePreview {
        &self.table
    }

    /// The rows shown, in order, as indices into the table's.
    pub(super) fn shown(&self) -> &[usize] {
        &self.shown
    }

    /// Shows the rows with `query` in a cell, in the order they have.
    pub(super) fn filter(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.shown = rows::matching(&self.table, &self.sorted, query);
    }

    /// Sorts the rows, and filters them.
    fn order(&mut self) {
        self.sorted = rows::sorted(&self.table, self.sort);
        self.shown = rows::matching(&self.table, &self.sorted, &self.query);
    }

    /// The number of a row shown in the table, from 1.
    fn number(&self, row: usize) -> String {
        self.shown
            .get(row)
            .map_or_else(String::new, |row| (row + 1).to_string())
    }

    fn cell(&self, row: usize, column: usize) -> &str {
        let cells = self.shown.get(row).and_then(|&row| self.table.rows.get(row));
        cells.and_then(|cells| cells.get(column)).map_or("", String::as_str)
    }
}

/// How wide each column is: as wide as its widest cell, and its name with an icon, between 3 and 16 rems.
fn widths_of(table: &TablePreview, rem: Pixels) -> Vec<Pixels> {
    /// The most characters there is room for.
    const MOST: usize = 40;
    let length = |text: &str| text.chars().take(MOST).count();
    let columns = table.columns.iter().enumerate().map(|(at, column)| {
        let cells = table.rows.iter().filter_map(|row| row.get(at));
        let widest = cells
            .map(|cell| length(cell))
            .fold(length(&column.name) + 4, usize::max);
        rem * (nearest_f32(widest) * 0.42 + 1.75).clamp(3., 16.)
    });
    columns.collect()
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        self.table.columns.len() + 1
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    fn column(&self, ix: usize, _: &App) -> Column {
        let Some(at) = ix.checked_sub(1) else {
            return Column::new("row", "#")
                .width(px(56.))
                .text_right()
                .resizable(false)
                .movable(false);
        };
        let column = &self.table.columns[at];
        let sort = match self.sort {
            Some((sorted, descending)) if sorted == at => {
                if descending {
                    ColumnSort::Descending
                } else {
                    ColumnSort::Ascending
                }
            }
            _ => ColumnSort::Default,
        };
        Column::new(format!("column-{ix}"), column.name.clone())
            .width(self.widths[at])
            .movable(false)
            .sort(sort)
            .when(column.kind == ColumnKind::Number, Column::text_right)
    }

    fn perform_sort(&mut self, ix: usize, sort: ColumnSort, window: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((ix - 1, false)),
            ColumnSort::Descending => Some((ix - 1, true)),
        };
        self.order();
        // The row that was selected is elsewhere now. The table, which is asking, can be told once it has its answer.
        cx.defer_in(window, |state, _, cx| state.clear_selection(cx));
    }

    fn render_th(&mut self, ix: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let Some(column) = ix.checked_sub(1).map(|at| &self.table.columns[at]) else {
            return div()
                .w_full()
                .text_color(theme::tokens(cx).muted_foreground)
                .child("#")
                .into_any_element();
        };
        let (glyph, tone) = match column.kind {
            ColumnKind::Number => (IconName::Hash, Tailwind::Amber500),
            ColumnKind::Boolean => (IconName::ToggleLeft, Tailwind::Emerald500),
            ColumnKind::Text => (IconName::Type, Tailwind::Sky500),
        };
        let name = SharedString::from(column.name.clone());
        row_start()
            .w_full()
            .min_w_0()
            .gap(space(1.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon(glyph).size_3().flex_none().text_color(tone.hsla()))
            .child(one_line("name", isolate(name)))
            .into_any_element()
    }

    fn render_td(
        &mut self,
        row: usize,
        ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let t = theme::tokens(cx);
        let Some(at) = ix.checked_sub(1) else {
            return div()
                .w_full()
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child(self.number(row))
                .into_any_element();
        };
        let tone = match self.table.columns[at].kind {
            ColumnKind::Number => Some(Tone::Amber),
            ColumnKind::Boolean => Some(Tone::Emerald),
            ColumnKind::Text => None,
        };
        div()
            .w_full()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .when_some(tone, |cell, tone| cell.text_color(tone.bar_text(t.dark)))
            .child(one_line("text", self.cell(row, at).to_owned().into()))
            .into_any_element()
    }

    fn cell_label(&self, row: usize, ix: usize, _: &App) -> Option<SharedString> {
        Some(match ix.checked_sub(1) {
            Some(at) => self.cell(row, at).to_owned().into(),
            None => self.number(row).into(),
        })
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let why = if self.table.rows.is_empty() {
            t!("No rows")
        } else {
            t!("No rows match.")
        };
        div()
            .id("table-no-rows")
            .role(Role::Status)
            .aria_label(why.clone())
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme::size::SM)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(why)
    }
}
