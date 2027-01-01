//! Rows that are held in memory, and found there by a key.

use super::index::Once;
use super::order::Sorting;
use super::plan::Question;
use crate::data::memory::Memory;
use crate::data::piece::{PIECE, Piece, Rows};
use crate::data::values::{Cell, Row, weight_of};
use glint_plugin::fault::Done;
use std::borrow::Cow;

/// How many rows are sorted at once. What is longer is put together of such parts, and can be stopped in between.
const PART: usize = 1 << 18;

/// About how many bytes a row takes in the lists that it goes through while it is sorted.
const SORTED: usize = 16;

/// Rows that are held in memory.
#[derive(Default)]
pub struct Heap {
    pieces: Vec<Piece>,
    /// For each row its piece and its place there, in the order of the rows.
    places: Vec<(u32, u32)>,
    memory: Memory,
}

impl Heap {
    /// Adds rows at the end.
    pub fn add(&mut self, piece: Piece) -> Done {
        let number = u32::try_from(self.pieces.len()).unwrap_or(u32::MAX);
        let weight = piece.rows().map(weight_of).sum::<usize>() + piece.len() * size_of::<(u32, u32)>();
        self.places.extend((0_u32..).take(piece.len()).map(|at| (number, at)));
        self.pieces.push(piece);
        self.memory.grow(weight)
    }

    /// How many rows there are.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.places.len()
    }

    /// Whether there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.places.is_empty()
    }

    /// About how many bytes they take.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.memory.size()
    }

    fn at(pieces: &[Piece], (piece, at): (u32, u32)) -> &Row {
        pieces.get(piece as usize).map_or(&[], |piece| piece.row(at as usize))
    }

    /// The row with this number.
    #[must_use]
    pub fn row(&self, number: usize) -> &Row {
        self.places
            .get(number)
            .map_or(&[], |place| Self::at(&self.pieces, *place))
    }

    /// Puts the rows in order. Those that are equal in it stay as they were.
    pub fn sort(&mut self, sorting: &Sorting, question: &Question) -> Done {
        self.memory.grow(self.places.len() * SORTED)?;
        let pieces = &self.pieces;
        let order = |a: &(u32, u32), b: &(u32, u32)| sorting.compare(Self::at(pieces, *a), Self::at(pieces, *b));
        for part in self.places.chunks_mut(PART) {
            part.sort_by(order);
            question.pause()?;
        }
        // What is in order already is only put together.
        if self.places.len() > PART {
            self.places.sort_by(order);
        }
        Ok(())
    }

    /// Lets go of all rows but the first ones.
    pub fn cut(&mut self, most: usize) -> Done {
        if self.places.len() <= most {
            return Ok(());
        }
        self.places.truncate(most);
        let mut old = std::mem::take(self);
        while let Some(piece) = old.piece(PIECE) {
            self.add(piece)?;
        }
        Ok(())
    }

    /// Takes the next rows away, as many as there are of so many.
    fn piece(&mut self, most: usize) -> Option<Piece> {
        let count = most.min(self.places.len());
        if count == 0 {
            return None;
        }
        let width = self.pieces.first().map_or(0, Piece::width);
        let mut cells = Vec::with_capacity(count * width);
        for (piece, at) in self.places.drain(..count) {
            if let Some(piece) = self.pieces.get_mut(piece as usize) {
                cells.extend((0..width).map(|place| piece.take(at as usize, place)));
            }
        }
        Some(Piece::of(width, count, cells))
    }

    /// The rows in pieces.
    #[must_use]
    pub fn into_rows(mut self) -> Rows {
        // They are taken from the end of the list, so that it gets shorter and nothing moves.
        self.places.reverse();
        Box::new(move || {
            let count = PIECE.min(self.places.len());
            if count == 0 {
                return Ok(None);
            }
            let rest = self.places.len() - count;
            let mut some = self.places.split_off(rest);
            some.reverse();
            let rest = std::mem::replace(&mut self.places, some);
            let piece = self.piece(count);
            self.places = rest;
            Ok(piece)
        })
    }
}

/// What ends a chain.
const NONE: u32 = u32::MAX;

/// Finds rows by the values that they have in common. Rows with the same ones are found in their order.
#[derive(Default)]
pub struct Chains {
    width: usize,
    keys: Once,
    /// For each list of values the first row that has it, and for each row the next one with the same.
    first: Vec<u32>,
    next: Vec<u32>,
    memory: Memory,
}

impl Chains {
    /// Finds so many rows. `key_of` puts the values of a row that they are found by into a list, each as it is compared, of which
    /// there are `width`. Where one is nothing, the row isn't found: nothing is equal to that.
    pub fn new(count: usize, width: usize, mut key_of: impl FnMut(usize, &mut Vec<Cell>) -> Done) -> Done<Self> {
        let mut chains = Self {
            width,
            next: vec![NONE; count],
            ..Self::default()
        };
        chains.memory.grow(count * size_of::<u32>())?;
        let mut key = Vec::with_capacity(width);
        // It begins with the last one, so that the first one is the first to be found.
        for number in (0..count).rev() {
            key.clear();
            key_of(number, &mut key)?;
            if key.iter().any(Cell::is_nothing) {
                continue;
            }
            let value = |place: usize| key.get(place).map_or(Cow::Owned(Cell::Nothing), Cow::Borrowed);
            let (place, is_new) = chains.keys.place(width, value, &chains.memory)?;
            let own = u32::try_from(number).unwrap_or(NONE);
            if is_new {
                chains.first.push(own);
            } else if let (Some(first), Some(next)) = (chains.first.get_mut(place), chains.next.get_mut(number)) {
                *next = std::mem::replace(first, own);
            }
        }
        Ok(chains)
    }

    /// The first row with these values.
    #[must_use]
    pub fn first(&self, key: &[Cell]) -> Option<usize> {
        if key.iter().any(Cell::is_nothing) {
            return None;
        }
        let value = |place: usize| key.get(place).map_or(Cow::Owned(Cell::Nothing), Cow::Borrowed);
        let place = self.keys.find(self.width, value)?;
        self.first.get(place).map(|first| *first as usize)
    }

    /// The next row with the same values.
    #[must_use]
    pub fn next(&self, number: usize) -> Option<usize> {
        self.next
            .get(number)
            .filter(|next| **next != NONE)
            .map(|next| *next as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::super::order::Term;
    use super::*;
    use crate::data::table::Collation;
    use std::rc::Rc;

    fn question() -> Question {
        Question {
            files: Vec::new(),
            has_long_numbers: false,
            watch: Rc::new(|_| Ok(())),
        }
    }

    fn numbers(mut rows: Rows) -> Vec<Vec<Cell>> {
        let mut all = Vec::new();
        while let Some(piece) = rows.next().expect("it never fails") {
            all.extend(piece.rows().map(<[Cell]>::to_vec));
        }
        all
    }

    fn heap() -> Heap {
        let mut heap = Heap::default();
        for from in [0, 3_000] {
            let mut piece = Piece::new(2);
            (from..from + 3_000).for_each(|number| piece.push([Cell::Whole(number * 7 % 10), Cell::Whole(number)]));
            heap.add(piece).expect("there is room");
        }
        heap
    }

    #[test]
    fn rows_are_sorted_and_stay_as_they_were_where_they_are_equal() {
        let term = Term {
            place: 0,
            collation: Collation::Binary,
            is_descending: true,
            nothing_first: None,
        };
        let sorting = Sorting([term].into());
        let mut first = heap();
        assert_eq!(first.sort(&sorting, &question()), Ok(()));
        let all = numbers(first.into_rows());
        assert_eq!(all.len(), 6_000);
        assert!(
            all.windows(2)
                .all(|two| two[0][0] != two[1][0] || crate::data::values::compare(&two[0][1], &two[1][1]).is_lt())
        );
        let mut cut = heap();
        assert_eq!((cut.sort(&sorting, &question()), cut.cut(5)), (Ok(()), Ok(())));
        assert_eq!(numbers(cut.into_rows()), all[..5]);
    }

    #[test]
    fn rows_are_found_by_what_they_have_in_common() {
        let heap = heap();
        let chains = Chains::new(heap.len(), 1, |number, key| {
            key.push(if number == 0 {
                Cell::Nothing
            } else {
                heap.row(number)[0].clone()
            });
            Ok(())
        });
        let chains = chains.expect("there is room");
        let found: Vec<usize> =
            std::iter::successors(chains.first(&[Cell::Real(7.0)]), |number| chains.next(*number)).collect();
        assert_eq!((found.len(), &found[..3]), (600, &[1, 11, 21][..]));
        assert_eq!(chains.first(&[Cell::Whole(0)]), Some(10));
        assert_eq!(
            [chains.first(&[Cell::Nothing]), chains.first(&[Cell::text("7")])],
            [None, None]
        );
    }
}
