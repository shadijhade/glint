//! The buttons that copy a document's code and its tables. Each is over the corner of its block, and shows while the
//! pointer is on the block or the keyboard on the button.

use crate::clipboard::CopyButton;
use crate::kit::prelude::*;
use crate::kit::{CODE_BLOCK_GROUP, CodeBlock, TABLE_GROUP, TableData};
use crate::{t, theme};
use std::sync::Arc;

/// The button over a block of code.
pub(super) fn code(block: &CodeBlock, _: &mut Window, cx: &mut App) -> AnyElement {
    let code = block.code();
    let copy = CopyButton::new("copy", t!("Copy code"), t!("Couldn't copy the code"), move |_| {
        code.to_string()
    });
    shown_over(CODE_BLOCK_GROUP, copy, cx)
}

/// The button over a table, which is copied as spreadsheets take one.
pub(super) fn table(table: &Arc<TableData>, _: &mut Window, cx: &mut App) -> AnyElement {
    let table = table.clone();
    let copy = CopyButton::new("copy", t!("Copy table"), t!("Couldn't copy the table"), move |_| {
        tab_separated(&table)
    });
    shown_over(TABLE_GROUP, copy, cx)
}

/// `copy`, while the pointer is on its block, the hover group `block`.
fn shown_over(block: &'static str, copy: CopyButton, cx: &App) -> AnyElement {
    div()
        .id("copy-place")
        .opacity(0.)
        .group_hover(block, |shown| shown.opacity(1.))
        // Never an invisible button with the keyboard on it.
        .focus_within(|shown| shown.opacity(1.))
        .rounded(theme::size::RADIUS)
        // It hides what it is over.
        .bg(theme::tokens(cx).muted)
        .child(copy.small())
        .into_any_element()
}

/// A line for each row, with a tab between its cells. What a cell holds of either becomes a blank.
fn tab_separated(table: &TableData) -> String {
    let rows = std::iter::once(&table.headers).chain(&table.rows);
    let lines = rows.map(|row| {
        let cells = row.iter().map(|cell| cell.replace(['\t', '\r', '\n'], " "));
        cells.collect::<Vec<_>>().join("\t")
    });
    lines.collect::<Vec<_>>().join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_copied_with_tabs_between_its_cells() {
        let cells = |row: &[&str]| row.iter().copied().map(str::to_owned).collect::<Vec<_>>();
        let table = TableData {
            headers: cells(&["Name", "النوع"]),
            rows: vec![cells(&["a\tb", "one\ntwo"]), cells(&["last"])],
            ..TableData::default()
        };
        assert_eq!(tab_separated(&table), "Name\tالنوع\r\na b\tone two\r\nlast");
    }
}
