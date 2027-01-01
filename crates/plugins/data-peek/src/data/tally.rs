//! Facts about the columns of a table: how much of each is empty, which values there are, and how often.

use super::memory::left;
use super::piece::Piece;
use super::table::Column;
use super::values::{Cell, Keyed, compare, key_of, weight_of_cell, weight_of_key};
use glint_num::nearest_f64;
use std::cmp::Reverse;

/// What there is to say of a column after the rows that were counted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tally {
    /// The column.
    pub column: Column,
    /// How many rows have nothing there. An empty text is nothing to see, too.
    pub empty: u64,
    /// How many different values it has. If they were too many to count, it has more than this.
    pub different: usize,
    /// Whether they were.
    pub is_more: bool,
    /// The first of its values in their order, or nothing where they have none that tells the person something.
    pub least: Cell,
    /// The last one.
    pub greatest: Cell,
    /// The mean of its numbers, if it has any.
    pub mean: Option<f64>,
    /// The most frequent of the values that are there more than once, and how often each is.
    pub frequent: Vec<(Cell, u64)>,
}

/// How many of the most frequent values there can be.
const MOST_FREQUENT: usize = 12;

/// About how many bytes all different values can take that are kept apart. They leave room for what reads the rows.
fn most_bytes() -> usize {
    (200 << 20).min(left() / 2)
}

/// About how many bytes a value takes in the lists besides itself, while they grow.
const LISTED: usize = 2 * size_of::<(Cell, u64)>() + 2 * size_of::<usize>();

/// The different values of a column, and how often each of them came, with their places in that list.
#[derive(Default)]
struct Different {
    values: Vec<(Cell, u64)>,
    places: Keyed<usize>,
}

/// What is kept of a column while its values are counted.
#[derive(Default)]
struct Counted {
    empty: u64,
    least: Cell,
    greatest: Cell,
    sum: f64,
    numbers: u64,
    /// There is nothing when they were too many.
    found: Option<Different>,
    different: usize,
    bytes: usize,
}

/// Counts the values of columns, piece by piece.
pub struct Counter {
    columns: Vec<(Column, Counted)>,
    rows: u64,
}

impl Counter {
    /// Nothing is counted yet.
    #[must_use]
    pub fn new(columns: &[Column]) -> Self {
        let counted = || Counted {
            found: Some(Different::default()),
            ..Counted::default()
        };
        Self {
            columns: columns.iter().map(|column| (column.clone(), counted())).collect(),
            rows: 0,
        }
    }

    /// Counts the values of these rows too.
    pub fn add(&mut self, piece: &Piece) {
        for (place, (_, counted)) in self.columns.iter_mut().enumerate() {
            for row in piece.rows() {
                if let Some(cell) = row.get(place) {
                    counted.add(cell);
                }
            }
        }
        self.rows += piece.len() as u64;
        self.make_room();
    }

    /// The column that needs the most memory has almost another value in each row, and nobody misses what is frequent.
    fn make_room(&mut self) {
        let most = most_bytes();
        while self.columns.iter().map(|(_, counted)| counted.bytes).sum::<usize>() > most {
            let greediest = self.columns.iter_mut().rev().max_by_key(|(_, counted)| counted.bytes);
            let Some((_, counted)) = greediest else { return };
            counted.found = None;
            counted.bytes = 0;
        }
    }

    /// How many rows were counted.
    #[must_use]
    pub const fn rows(&self) -> u64 {
        self.rows
    }

    /// What there is to say of each column now.
    #[must_use]
    pub fn tallies(&self) -> Vec<Tally> {
        let tally = |(column, counted): &(Column, Counted)| Tally {
            column: column.clone(),
            empty: counted.empty,
            different: counted.different,
            is_more: counted.found.is_none(),
            least: counted.least.clone(),
            greatest: counted.greatest.clone(),
            mean: (counted.numbers > 0).then(|| counted.sum / nearest_f64(counted.numbers)),
            frequent: counted
                .found
                .as_ref()
                .map(|found| frequent_of(&found.values))
                .unwrap_or_default(),
        };
        self.columns.iter().map(tally).collect()
    }
}

impl Counted {
    fn add(&mut self, cell: &Cell) {
        let is_empty = match cell {
            Cell::Nothing => true,
            Cell::Text(text) => text.is_empty(),
            _ => false,
        };
        if is_empty {
            self.empty += 1;
            return;
        }
        // Of bytes and JSON, no one is less than another in a way that tells the person something.
        if !matches!(cell, Cell::Bytes(_) | Cell::Json(_)) {
            if self.least.is_nothing() || compare(cell, &self.least).is_lt() {
                self.least = cell.clone();
            }
            if self.greatest.is_nothing() || compare(cell, &self.greatest).is_gt() {
                self.greatest = cell.clone();
            }
            if let Some(number) = number_of(cell) {
                self.sum += number;
                self.numbers += 1;
            }
        }
        let Some(Different { values, places }) = &mut self.found else {
            return;
        };
        let key = key_of(cell);
        if let Some((_, times)) = places.get(&key).and_then(|place| values.get_mut(*place)) {
            *times += 1;
            return;
        }
        self.different += 1;
        self.bytes += LISTED + weight_of_cell(cell) + weight_of_key(&key);
        places.insert(key, values.len());
        values.push((cell.clone(), 1));
    }
}

/// A value as a number that a mean can be made of. Yes and no are none.
fn number_of(cell: &Cell) -> Option<f64> {
    match cell.plain().in_sql() {
        _ if matches!(cell, Cell::Bool(_)) => None,
        Cell::Whole(number) => Some(nearest_f64(number)),
        Cell::Real(number) => Some(number),
        _ => None,
    }
}

/// The values that came most often. Of those that came as often, the first ones.
fn frequent_of(values: &[(Cell, u64)]) -> Vec<(Cell, u64)> {
    let mut frequent: Vec<&(Cell, u64)> = Vec::new();
    // How often one has to be there to be frequent, or more.
    let mut least = 2;
    for value in values {
        if value.1 < least {
            continue;
        }
        frequent.push(value);
        frequent.sort_by_key(|(_, times)| Reverse(*times));
        frequent.truncate(MOST_FREQUENT);
        if let Some((_, times)) = frequent.get(MOST_FREQUENT - 1) {
            least = times + 1;
        }
    }
    frequent.into_iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counted(cells: &[Cell]) -> Tally {
        let mut counter = Counter::new(&[Column::default()]);
        for cells in cells.chunks(3) {
            counter.add(&Piece::of(1, cells.len(), cells.to_vec()));
        }
        assert_eq!(counter.rows(), cells.len() as u64);
        counter.tallies().remove(0)
    }

    #[test]
    fn a_column_has_empty_places_limits_and_a_mean() {
        let tally = counted(&[
            Cell::Whole(3),
            Cell::Nothing,
            Cell::text(""),
            Cell::Real(0.5),
            Cell::Decimal("2.50".into()),
            Cell::Whole(3),
            Cell::Bool(true),
        ]);
        assert_eq!((tally.empty, tally.different, tally.is_more), (2, 4, false));
        assert_eq!((tally.least, tally.greatest), (Cell::Real(0.5), Cell::Whole(3)));
        assert_eq!(tally.mean, Some(2.25));
        assert_eq!(tally.frequent, [(Cell::Whole(3), 2)]);
        let tally = counted(&[Cell::Bytes([1].into()), Cell::Json("[]".into())]);
        assert_eq!((tally.least, tally.mean, tally.different), (Cell::Nothing, None, 2));
    }

    #[test]
    fn the_most_frequent_values_come_first() {
        // The value 1 comes once, 2 twice, and so on; 20 is there as often as 19.
        let mut cells: Vec<Cell> = (1..20)
            .flat_map(|value| (0..value).map(move |_| Cell::Whole(value)))
            .collect();
        cells.extend((0..19).map(|_| Cell::Whole(20)));
        let frequent = counted(&cells).frequent;
        let first: Vec<(Cell, u64)> = [(19, 19), (20, 19), (18, 18)]
            .map(|(value, times)| (Cell::Whole(value), times))
            .into();
        assert_eq!(frequent.len(), MOST_FREQUENT);
        assert_eq!(frequent[..3], first);
    }

    #[test]
    fn values_that_are_too_many_are_let_go_where_they_take_the_most() {
        let columns = [Column::default(), Column::default()];
        let mut counter = Counter::new(&columns);
        let long = "x".repeat(1 << 20);
        for at in 0..210 {
            counter.add(&Piece::of(
                2,
                1,
                vec![Cell::text(format!("{at}{long}")), Cell::Whole(at % 2)],
            ));
        }
        let [many, few] = &counter.tallies()[..] else {
            panic!("there are two")
        };
        assert!(many.is_more && many.different < 210 && many.frequent.is_empty());
        assert!(!few.is_more && few.different == 2);
    }
}
