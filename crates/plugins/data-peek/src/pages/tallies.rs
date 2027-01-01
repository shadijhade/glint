//! How the facts about the columns of a table look on a page.

use super::cells::{Kept, Style, kept_of, shortened};
use crate::data::bytes::hex_of;
use crate::data::tally::Tally;
use crate::data::values::Cell;
use glint_num::saturating_usize;
use glint_plugin::page::{Block, Cell as Value, ui};
use glint_plugin::{does, format, js, say};
use std::rc::Rc;

/// The most letters of a value beside its bar.
const MOST_BESIDE: usize = 60;

/// Chooses the column with this number.
pub type Choose = Rc<dyn Fn(usize)>;

/// The number of the column whose frequent values say the most: the fewest different ones, but more than one.
#[must_use]
pub fn telling_of(tallies: &[Tally]) -> Option<usize> {
    let different = |tally: &Tally| {
        if tally.different > 1 && !tally.is_more {
            tally.different
        } else {
            usize::MAX
        }
    };
    let all = tallies.iter().enumerate();
    all.min_by_key(|(_, tally)| different(tally)).map(|(at, _)| at)
}

/// All values of a column lie between the least and the greatest one, so these tell how the others are shown.
fn style_in(tally: &Tally) -> (Style, [Kept; 2]) {
    let ends = [&tally.least, &tally.greatest].map(kept_of);
    (Style::of(&tally.column.name, ends.iter()), ends)
}

/// A table with the facts about each column of the table that is called `name`. A double click on one chooses it.
#[must_use]
pub fn tallies_of(tallies: &[Tally], name: &str, choose: &Choose) -> Block {
    let rows = tallies.iter().enumerate().map(|(at, tally)| {
        let (style, [least, greatest]) = style_in(tally);
        let different: Value = if tally.is_more {
            say!("over {n}", n = tally.different).into()
        } else {
            tally.different.into()
        };
        let cells = [
            (&tally.column.name).into(),
            (&tally.column.type_name).into(),
            tally.empty.into(),
            different,
            style.in_line(&least),
            style.in_line(&greatest),
            mean_of(tally, style),
        ];
        (at, cells)
    });
    let open = does!([choose] | row: (usize, [Value; 7]) | {
        choose(row.0);
        Ok(())
    });
    let heads = [
        (say!("Column"), false),
        (say!("Type"), false),
        (say!("Empty"), true),
        (say!("Different"), true),
        (say!("Least"), false),
        (say!("Greatest"), false),
        (say!("Mean"), true),
    ];
    let mut table = ui::table(rows.collect()).id(format!("facts about {name}"));
    for (place, (title, is_number)) in heads.into_iter().enumerate() {
        let value = |row: &(usize, [Value; 7])| row.1.get(place).cloned();
        table = if is_number {
            table.column_of("number", title, value)
        } else {
            table.column(title, value)
        };
    }
    table.on_open(open).into()
}

/// The mean of a column with six digits or more. That of numbers that only name something says nothing.
fn mean_of(tally: &Tally, style: Style) -> Value {
    let Some(mean) = tally.mean.filter(|mean| mean.is_finite() && !style.are_names) else {
        return Value::default();
    };
    let size = if mean == 0.0 { 1.0 } else { mean.abs() };
    let digits = saturating_usize((size.log10().ceil() + 2.0).clamp(6.0, 17.0));
    js::precise(mean, digits).into()
}

/// The most frequent values of the column that is `chosen`. Another one can be chosen here.
#[must_use]
pub fn bars_of(tallies: &[Tally], chosen: usize, choose: &Choose) -> Block {
    let Some(tally) = tallies.get(chosen) else {
        return Block::Nothing;
    };
    let names = tallies
        .iter()
        .enumerate()
        .map(|(at, tally)| (at, tally.column.name.clone()));
    let field = ui::choices(say!("Most frequent values of"), &chosen, names);
    let changed = does!([choose] | at: usize | {
        choose(at);
        Ok(())
    });
    let (style, _) = style_in(tally);
    let below = if !tally.frequent.is_empty() {
        ui::bars(
            tally
                .frequent
                .iter()
                .map(|(value, count)| (name_of(value, style), (*count).into()))
                .collect(),
            None,
        )
    } else if tally.is_more {
        ui::note(say!("It has too many different values to count each of them"))
    } else {
        ui::note(say!("No value is in it more than once"))
    };
    vec![field.on_change(changed).into(), below].into()
}

fn name_of(cell: &Cell, style: Style) -> String {
    if let Cell::Bytes(bytes) = cell {
        return hex_of(bytes.get(..MOST_BESIDE / 2).unwrap_or(bytes));
    }
    let kept = kept_of(cell);
    if let Some(number) = style.number(&kept) {
        return format::number(number, 10);
    }
    let text = match &kept {
        Kept::Text(text) => shortened(text, MOST_BESIDE),
        Kept::Bool(is) => is.to_string().into(),
        other => other.digits().unwrap_or_default(),
    };
    shortened(&text, MOST_BESIDE).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::table::Column;
    use crate::data::values::number_in;

    fn tally(different: usize, is_more: bool, mean: Option<f64>) -> Tally {
        Tally {
            column: Column {
                name: "amount".into(),
                ..Column::default()
            },
            different,
            is_more,
            mean,
            least: Cell::Real(0.5),
            greatest: Cell::Whole(7),
            ..Tally::default()
        }
    }

    #[test]
    fn the_column_with_the_fewest_values_says_the_most() {
        let all = |different: &[(usize, bool)]| {
            let tallies: Vec<Tally> = different
                .iter()
                .map(|(count, is_more)| tally(*count, *is_more, None))
                .collect();
            telling_of(&tallies)
        };
        assert_eq!(
            all(&[(9, false), (1, false), (3, false), (2, true), (3, false)]),
            Some(2)
        );
        assert_eq!(all(&[(1, false), (5, true)]), Some(0));
        assert_eq!(all(&[]), None);
    }

    #[test]
    fn a_mean_has_as_many_digits_as_it_needs() {
        let mean = |mean: &str| {
            let tally = tally(2, false, Some(number_in(mean)));
            let (style, _) = style_in(&tally);
            mean_of(&tally, style).written().to_string()
        };
        assert_eq!(mean("35.333333333"), "35.3333");
        assert_eq!(mean("-1234567.891234"), "-1234567.89");
        assert_eq!(mean("0"), "0");
        assert_eq!(mean("0.000012345678"), "0.0000123457");
        assert_eq!(mean("inf"), "null");
    }

    #[test]
    fn values_beside_their_bars_are_short() {
        let style = Style {
            is_number: false,
            are_names: false,
        };
        let name = |cell: Cell| name_of(&cell, style);
        assert_eq!(name(Cell::Whole(12_345)), "12,345");
        assert_eq!(name(Cell::Bool(true)), "true");
        assert_eq!(name(Cell::Bytes([0xab; 40].into())), "AB".repeat(30));
        assert_eq!(name(Cell::text("x".repeat(61))), format!("{}…", "x".repeat(60)));
        assert_eq!(name(Cell::Whole(1_234_567_890_123_456)), "1234567890123456");
    }
}
