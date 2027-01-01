//! Rows in the pieces in which they come.

use super::values::{Cell, Row};
use glint_plugin::fault::Done;

/// How many rows a piece has at most, so that a calculation can be stopped between two of them.
pub const PIECE: usize = 2048;

/// How many bytes of rows make a piece, if they are long. There can be a picture in each, or thousands of numbers.
pub const HEAVY: usize = 1 << 22;

/// Some rows, one behind the other. All have as many values.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Piece {
    width: usize,
    /// How many rows there are, which the values don't say where a row has none.
    count: usize,
    cells: Vec<Cell>,
}

impl Piece {
    /// No rows yet. Each will have so many values.
    #[must_use]
    pub const fn new(width: usize) -> Self {
        Self {
            width,
            count: 0,
            cells: Vec::new(),
        }
    }

    /// The same, with room for so many rows.
    #[must_use]
    pub fn with_room(width: usize, rows: usize) -> Self {
        Self {
            width,
            count: 0,
            cells: Vec::with_capacity(width * rows),
        }
    }

    /// Rows whose values stand one behind the other.
    #[must_use]
    pub fn of(width: usize, count: usize, cells: Vec<Cell>) -> Self {
        debug_assert_eq!(width * count, cells.len());
        Self { width, count, cells }
    }

    /// How many values each row has.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// How many rows there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.count
    }

    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Adds a row.
    pub fn push(&mut self, row: impl IntoIterator<Item = Cell>) {
        self.cells.extend(row);
        self.count += 1;
        debug_assert_eq!(self.width * self.count, self.cells.len());
    }

    /// Adds a row whose values can come to nothing.
    ///
    /// # Errors
    ///
    /// That of the first value that fails.
    pub fn try_push(&mut self, row: impl IntoIterator<Item = Done<Cell>>) -> Done {
        for cell in row {
            self.cells.push(cell?);
        }
        self.count += 1;
        Ok(())
    }

    /// The row in this place, which is there.
    #[must_use]
    pub fn row(&self, at: usize) -> &Row {
        self.cells
            .get(at * self.width..(at + 1) * self.width)
            .unwrap_or_default()
    }

    /// All rows.
    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Row> {
        (0..self.count).map(|at| self.row(at))
    }

    /// Only the rows that `is_kept` says yes to.
    ///
    /// # Errors
    ///
    /// That of the first row for which it fails.
    pub fn keep(&mut self, mut is_kept: impl FnMut(&Row) -> Done<bool>) -> Done {
        let mut kept = 0;
        for at in 0..self.count {
            if !is_kept(self.row(at))? {
                continue;
            }
            if kept != at {
                for column in 0..self.width {
                    self.cells.swap(kept * self.width + column, at * self.width + column);
                }
            }
            kept += 1;
        }
        self.cells.truncate(kept * self.width);
        self.count = kept;
        Ok(())
    }

    /// So many rows from the place `from` on, or as many as there are.
    #[must_use]
    pub fn part(mut self, from: usize, most: usize) -> Self {
        let from = from.min(self.count);
        let count = most.min(self.count - from);
        self.cells.truncate((from + count) * self.width);
        self.cells.drain(..from * self.width);
        self.count = count;
        self
    }

    /// The same rows, each with so many values, of which those that there are stand at these `slots`. The others are nothing.
    #[must_use]
    pub fn spread(self, slots: &[usize], width: usize) -> Self {
        let is_same = slots.len() == width && slots.iter().enumerate().all(|(at, slot)| at == *slot);
        if is_same {
            return self;
        }
        let mut cells = vec![Cell::Nothing; self.count * width];
        let mut values = self.cells.into_iter();
        for at in 0..self.count {
            for (slot, value) in slots.iter().zip(values.by_ref().take(self.width)) {
                if let Some(to) = cells.get_mut(at * width + slot) {
                    *to = value;
                }
            }
        }
        Self::of(width, self.count, cells)
    }

    /// Takes the value at a place of a row away.
    pub fn take(&mut self, row: usize, place: usize) -> Cell {
        self.cells
            .get_mut(row * self.width + place)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// The same rows, each with only the values in these `places`.
    #[must_use]
    pub fn with_only(self, places: &[usize]) -> Self {
        let is_same = places.len() == self.width && places.iter().enumerate().all(|(at, place)| at == *place);
        if is_same {
            return self;
        }
        let mut seen = vec![false; self.width];
        let is_once = places
            .iter()
            .all(|place| seen.get_mut(*place).is_some_and(|seen| !std::mem::replace(seen, true)));
        let mut picked = Self::with_room(places.len(), self.count);
        let mut own = self;
        for row in 0..own.count {
            picked.cells.extend(places.iter().map(|place| {
                if is_once {
                    own.take(row, *place)
                } else {
                    own.row(row).get(*place).cloned().unwrap_or_default()
                }
            }));
        }
        picked.count = own.count;
        picked
    }
}

/// What gives rows, one piece after another.
pub trait Gives {
    /// The next piece, until there is none. It can be empty.
    ///
    /// # Errors
    ///
    /// Why there are no more, though there could be.
    fn next(&mut self) -> Done<Option<Piece>>;
}

impl<F: FnMut() -> Done<Option<Piece>>> Gives for F {
    fn next(&mut self) -> Done<Option<Piece>> {
        self()
    }
}

/// Rows that come in pieces.
pub type Rows = Box<dyn Gives>;

/// Rows that are in memory, in pieces.
#[must_use]
pub fn in_pieces(rows: Piece) -> Rows {
    let (width, count) = (rows.width, rows.count);
    let mut cells = rows.cells.into_iter();
    let mut left = count;
    Box::new(move || {
        if left == 0 {
            return Ok(None);
        }
        let count = left.min(PIECE);
        left -= count;
        Ok(Some(Piece::of(
            width,
            count,
            cells.by_ref().take(count * width).collect(),
        )))
    })
}

/// All rows at once.
///
/// # Errors
///
/// Why they don't come to an end.
pub fn all_of(mut rows: Rows, width: usize) -> Done<Piece> {
    let mut all = Piece::new(width);
    while let Some(piece) = rows.next()? {
        all.count += piece.count;
        all.cells.extend(piece.cells);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbers(piece: &Piece) -> Vec<Vec<i64>> {
        let number = |cell: &Cell| if let Cell::Whole(number) = cell { *number } else { -1 };
        piece.rows().map(|row| row.iter().map(number).collect()).collect()
    }

    fn two_wide(count: i64) -> Piece {
        let mut piece = Piece::new(2);
        (0..count).for_each(|at| piece.push([Cell::Whole(at), Cell::Whole(at * 10)]));
        piece
    }

    #[test]
    fn rows_are_picked_kept_and_cut() {
        let mut piece = two_wide(6);
        piece
            .keep(|row| Ok(row[0] != Cell::Whole(0) && row[0] != Cell::Whole(3)))
            .expect("it never fails");
        assert_eq!(numbers(&piece), [[1, 10], [2, 20], [4, 40], [5, 50]]);
        assert_eq!(numbers(&piece.clone().part(1, 2)), [[2, 20], [4, 40]]);
        assert_eq!(numbers(&piece.clone().part(3, 9)), [[5, 50]]);
        assert!(piece.clone().part(9, 9).is_empty());
        assert_eq!(
            numbers(&piece.clone().with_only(&[1, 1, 0])),
            [[10, 10, 1], [20, 20, 2], [40, 40, 4], [50, 50, 5]]
        );
        assert_eq!(numbers(&piece.clone().with_only(&[1])), [[10], [20], [40], [50]]);
        assert_eq!(
            numbers(&piece.clone().part(0, 2).spread(&[2, 0], 3)),
            [[10, -1, 1], [20, -1, 2]]
        );
        // Where no value is wanted, there are still as many rows.
        assert_eq!(piece.with_only(&[]).len(), 4);
    }

    #[test]
    fn many_rows_come_in_pieces() {
        let mut rows = in_pieces(two_wide(5_000));
        let lengths: Vec<usize> =
            std::iter::from_fn(|| rows.next().expect("it never fails").map(|piece| piece.len())).collect();
        assert_eq!(lengths, [2048, 2048, 904]);
        let all = all_of(in_pieces(two_wide(5_000)), 2).expect("it never fails");
        assert_eq!(all, two_wide(5_000));
        assert_eq!(
            all_of(in_pieces(Piece::of(0, 3_000, Vec::new())), 0).map(|all| all.len()),
            Ok(3_000)
        );
    }
}
