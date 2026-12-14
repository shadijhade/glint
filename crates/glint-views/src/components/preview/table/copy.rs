//! What is copied of a table: the cells selected in it, as text that a spreadsheet takes apart into cells again.

use super::grid::Grid;
use crate::kit::{TableSelection, TableState};
use glint_model::delimited::{Delimiter, push_record};
use gpui_kit::App;

/// The cells selected in `grid`: a line for each row, with tabs between the cells. Whole columns have their names over
/// them, if the file gives them some. One cell alone is its text as it is. None when nothing is selected.
pub(super) fn selected_text(grid: &TableState<Grid>, cx: &App) -> Option<String> {
    let (rows, columns) = grid.selected_range(cx)?;
    let cells = grid.delegate();
    let table = cells.table();
    let named = table.named && matches!(grid.selection(), TableSelection::Column(_));
    if !named && rows.start() == rows.end() && columns.start() == columns.end() {
        return Some(cells.cell(*rows.start(), *columns.start()).to_owned());
    }
    let mut text = String::new();
    if named {
        let header = table.columns[columns.clone()].iter().map(|column| column.name.as_str());
        push_record(&mut text, header, Delimiter::Tab);
    }
    for row in rows {
        // Not before the first line: each has something in it, if only a pair of quotes.
        if !text.is_empty() {
            text.push_str("\r\n");
        }
        let cells = columns.clone().map(|column| cells.cell(row, column));
        push_record(&mut text, cells, Delimiter::Tab);
    }
    Some(text)
}
