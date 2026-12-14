//! Which rows of a table are shown, and in which order: all of them sorted, and of those the ones the filter matches.

use glint_core::data_lens::{ColumnKind, TablePreview};
use glint_model::collate::sort_key;
use std::cmp::Ordering;

/// A table's rows, as indices, sorted by a column when one is chosen (and whether it is descending). In a column of
/// numbers, the numbers come first by value and any text after them: core calls a column one of numbers from its first
/// hundred rows, so text can follow. Anything else is sorted in the user's language with digits read as numbers.
pub(super) fn sorted(table: &TablePreview, sort: Option<(usize, bool)>) -> Vec<usize> {
    let rows = 0..table.rows.len();
    let Some((column, descending)) = sort else {
        return rows.collect();
    };
    let numeric = table.columns.get(column).is_some_and(|c| c.kind == ColumnKind::Number);
    // A key a row, so Windows is asked about each text once and not at every comparison.
    let mut keyed: Vec<(Key, usize)> = rows
        .map(|row| {
            let cell = table.rows[row].get(column).map_or("", String::as_str);
            (Key::of(cell, numeric), row)
        })
        .collect();
    keyed.sort_by(|(a, _), (b, _)| if descending { b.order(a) } else { a.order(b) });
    keyed.into_iter().map(|(_, row)| row).collect()
}

/// Those of `rows` with `query` in a cell, in any case, in the order they came. All of them for a blank query.
pub(super) fn matching(table: &TablePreview, rows: &[usize], query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return rows.to_vec();
    }
    rows.iter()
        .copied()
        .filter(|&row| table.rows[row].iter().any(|cell| holds(cell, &query)))
        .collect()
}

/// Whether `cell` has `query`, which is in lower case, in it in any case. Nearly every cell is plain ASCII and is
/// compared as it is, with no copy of it in lower case.
fn holds(cell: &str, query: &str) -> bool {
    if !cell.is_ascii() {
        return cell.to_lowercase().contains(query);
    }
    let (cell, query) = (cell.as_bytes(), query.as_bytes());
    let Some((first, rest)) = query.split_first() else {
        return true;
    };
    // A query that isn't ASCII has a first byte no cell here has, or fails on a later one.
    cell.iter().enumerate().any(|(at, byte)| {
        byte.to_ascii_lowercase() == *first
            && cell[at + 1..]
                .get(..rest.len())
                .is_some_and(|there| there.eq_ignore_ascii_case(rest))
    })
}

/// What a cell is sorted by.
enum Key {
    /// Its value, in a column of numbers.
    Number(f64),
    /// Its text's place in the user's language.
    Text(Vec<u8>),
}

impl Key {
    fn of(cell: &str, numeric: bool) -> Key {
        match number(cell) {
            Some(value) if numeric => Key::Number(value),
            _ => Key::Text(sort_key(cell)),
        }
    }

    /// Numbers before text: a number compared with text by the language ("1e3" before "5x" before "999") would make a
    /// cycle with the numbers' own order.
    fn order(&self, other: &Key) -> Ordering {
        match (self, other) {
            (Key::Number(a), Key::Number(b)) => a.total_cmp(b),
            (Key::Number(_), Key::Text(_)) => Ordering::Less,
            (Key::Text(_), Key::Number(_)) => Ordering::Greater,
            (Key::Text(a), Key::Text(b)) => a.cmp(b),
        }
    }
}

/// The number a cell reads as: zero for an empty or blank one, none for text that isn't a number.
fn number(cell: &str) -> Option<f64> {
    let cell = cell.trim();
    if cell.is_empty() {
        return Some(0.);
    }
    cell.parse::<f64>().ok().filter(|n| !n.is_nan())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::allocations::allocations_of;
    use glint_core::data_lens::TableColumn;

    fn table<'a>(kinds: &[ColumnKind], rows: impl IntoIterator<Item = Vec<&'a str>>) -> TablePreview {
        let rows: Vec<Vec<String>> = rows
            .into_iter()
            .map(|cells| cells.into_iter().map(str::to_string).collect())
            .collect();
        TablePreview {
            format: "CSV".into(),
            delimiter: ",".into(),
            columns: kinds
                .iter()
                .map(|&kind| TableColumn {
                    name: "column".into(),
                    kind,
                })
                .collect(),
            total_rows_sampled: rows.len(),
            rows,
            truncated: false,
            elapsed_ms: 0.,
        }
    }

    fn with(table: &TablePreview, query: &str) -> Vec<usize> {
        matching(table, &sorted(table, None), query)
    }

    #[test]
    fn rows_are_filtered_by_any_cell_and_sorted_by_value_or_by_language() {
        let table = table(
            &[ColumnKind::Text, ColumnKind::Number],
            [
                vec!["b10", "100"],
                vec!["a2", "9"],
                vec!["B1", "1000"],
                vec!["ملف", ""],
                vec!["a10", "x"],
            ],
        );
        assert_eq!(with(&table, ""), [0, 1, 2, 3, 4]);
        assert_eq!(with(&table, "  B1 "), [0, 2], "b10 has b1 in it too");
        assert_eq!(with(&table, "1000"), [2]);
        assert_eq!(with(&table, "ملف"), [3]);
        assert_eq!(with(&table, "zzz"), Vec::<usize>::new());
        // Text: case ignored, digits as numbers (a2 before a10).
        let by_name = sorted(&table, Some((0, false)));
        let names: Vec<_> = by_name.iter().map(|&i| table.rows[i][0].as_str()).collect();
        assert_eq!(&names[..4], ["a2", "a10", "B1", "b10"]);
        // Numbers by value (9 before 100), an empty cell counting as zero.
        let by_size = sorted(&table, Some((1, false)));
        assert_eq!(by_size, [3, 1, 0, 2, 4], "the empty cell is 0, the text last");
        assert_eq!(sorted(&table, Some((1, true))), [4, 2, 0, 1, 3]);
        assert_eq!(matching(&table, &by_size, "1"), [0, 2, 4], "the sort's order is kept");
    }

    /// What is looked for matches in every place of a cell and in any case, in letters with and without ASCII ones.
    #[test]
    fn a_filter_finds_its_text_anywhere_in_a_cell_in_any_case() {
        let cells = [
            ("Straße 5", "STRASSE", false),
            ("Straße 5", "straße", true),
            ("ÉCOLE", "école", true),
            ("ecole", "É", false),
            ("aaab", "AAB", true),
            ("ab", "abc", false),
            ("abc", "BC", true),
            ("", "a", false),
            // The sign for kelvins is a K in lower case.
            ("5 K", "\u{212a}", true),
            ("5 \u{212a}", "k", true),
            ("[x]", "{X}", false),
        ];
        for (cell, query, found) in cells {
            let rows = table(&[ColumnKind::Text], [vec![cell]]);
            assert_eq!(with(&rows, query).len(), usize::from(found), "{query:?} in {cell:?}");
        }
    }

    /// In a column of numbers, every number comes before any text. Text that starts with a digit ("5x") can be there
    /// past the first hundred rows, which are all core reads to call a column one of numbers, and the order stays total.
    #[test]
    fn a_column_of_numbers_with_text_in_it_sorts_its_numbers_first() {
        let small = table(&[ColumnKind::Number], [vec!["5x"], vec!["999"], vec!["1e3"]]);
        assert_eq!(sorted(&small, Some((0, false))), [1, 2, 0]);
        assert_eq!(sorted(&small, Some((0, true))), [0, 2, 1]);
        let cells: Vec<String> = (0..400)
            .map(|i| match i % 3 {
                0 => format!("{}x", i % 10),
                1 => format!("{}", 900 + i),
                _ => format!("{}e3", i % 7),
            })
            .collect();
        let big = table(&[ColumnKind::Number], cells.iter().map(|cell| vec![cell.as_str()]));
        let order = sorted(&big, Some((0, false)));
        let sorted: Vec<&str> = order.into_iter().map(|i| cells[i].as_str()).collect();
        let numbers = sorted.iter().take_while(|cell| cell.parse::<f64>().is_ok()).count();
        assert_eq!(numbers, 400 - 134, "every number before any text");
        let values: Vec<f64> = sorted[..numbers].iter().filter_map(|cell| cell.parse().ok()).collect();
        assert!(values.is_sorted(), "the numbers by value");
        assert!(
            sorted[numbers..].is_sorted_by(|a, b| glint_model::collate::compare_base_numeric(a, b).is_le()),
            "then the text in the language's order"
        );
    }

    /// Rows that are the same in the column stay in the file's order, whichever way it is sorted.
    #[test]
    fn rows_that_sort_alike_keep_the_files_order() {
        let table = table(
            &[ColumnKind::Text],
            [vec!["b"], vec!["A"], vec!["a"], vec![], vec!["B"], vec![""]],
        );
        assert_eq!(sorted(&table, Some((0, false))), [3, 5, 1, 2, 0, 4]);
        assert_eq!(sorted(&table, Some((0, true))), [0, 4, 1, 2, 3, 5]);
        assert_eq!(sorted(&table, Some((9, false))), [0, 1, 2, 3, 4, 5], "no such column");
    }

    /// A key typed in the filter of the largest sheet read makes no copy of its cells.
    #[test]
    fn filtering_a_whole_sheet_allocates_next_to_nothing() {
        let cells: Vec<String> = (0..200).map(|i| format!("Cell {i}")).collect();
        let row: Vec<&str> = cells.iter().map(String::as_str).collect();
        let sheet = table(&[ColumnKind::Text; 200], (0..1000).map(|_| row.clone()));
        let rows = sorted(&sheet, None);
        let (allocations, found) = allocations_of(|| matching(&sheet, &rows, "Nowhere"));
        assert_eq!(found, Vec::<usize>::new());
        assert!(allocations <= 2, "{allocations} allocations for 200,000 cells");
    }
}
