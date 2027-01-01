//! The first rows of a table on a page, and all of a row that the person opens.

use super::cells::{Kept, KeptRow, MOST_COLUMNS, Style};
use crate::data::table::Column;
use glint_num::usize_from_u64;
use glint_plugin::page::{Block, ui};
use glint_plugin::{does, say};
use std::cell::RefCell;
use std::rc::Rc;

/// The rows that a page has of a table.
#[derive(Debug, Clone, Default)]
pub struct Shown {
    /// The columns of the table.
    pub columns: Vec<Column>,
    /// Its first rows.
    pub rows: Vec<KeptRow>,
}

/// The row that the person has opened.
pub type OpenRow = Rc<RefCell<Option<KeptRow>>>;

/// A table of the first rows with this `id`. `total` is how many there are in all, if that is known.
#[must_use]
pub fn rows_of(shown: &Shown, opened: &OpenRow, id: String, total: Option<u64>) -> Block {
    let rows = &shown.rows;
    // Where a column can't be read, the rows only have those before it.
    let n = rows.first().map_or(MOST_COLUMNS, |row| row.len());
    let all = shown.columns.len();
    let columns = shown.columns.get(..n.min(all)).unwrap_or_default();
    let in_place = |at: usize| rows.iter().filter_map(move |row| row.get(at));
    let styles: Vec<Style> = columns
        .iter()
        .enumerate()
        .map(|(at, column)| Style::of(&column.name, in_place(at)))
        .collect();
    let mut table = ui::table(rows.clone()).id(id);
    for (at, (column, style)) in columns.iter().zip(&styles).enumerate() {
        let value = |row: &KeptRow| row.get(at).map(|kept| style.in_line(kept));
        table = if style.is_number {
            table.column_of("number", &column.name, value)
        } else {
            table.column(&column.name, value)
        };
    }
    if let Some(total) = total {
        table = table.total(usize_from_u64(total));
    }
    let open = does!([opened] | row: KeptRow | {
        *opened.borrow_mut() = Some(row);
        Ok(())
    });
    let below = match &*opened.borrow() {
        Some(row) => in_full(columns, &styles, row),
        None if rows.is_empty() => Block::Nothing,
        None => ui::text(say!("Double-click a row to see all of it.")),
    };
    let note = (all > n).then(|| ui::note(say!("These are the first {n} of {all} columns", n = n, all = all)));
    vec![note.into(), table.on_open(open).into(), below].into()
}

/// All values of a row under one another.
fn in_full(columns: &[Column], styles: &[Style], row: &KeptRow) -> Block {
    let values = columns.iter().zip(styles).zip(row.iter());
    let facts = values
        .clone()
        .map(|((column, style), kept)| (column.name.clone(), style.in_full(kept)));
    let empty = values
        .filter(|(_, kept)| **kept == Kept::Nothing)
        .map(|((column, _), _)| &*column.name);
    let empty: Vec<&str> = empty.collect();
    let without = || ui::text(ui::put(&say!("Without a value: {names}", names = empty.join(", "))));
    vec![ui::facts(facts.collect()), (!empty.is_empty()).then(without).into()].into()
}
