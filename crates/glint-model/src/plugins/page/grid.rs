//! How the tiles of a page stand: in rows, from the start of the line on, each as large as the others.

use crate::num::{nearest_f32, saturating_usize};
use std::collections::BTreeSet;

/// The tiles.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// How many there are.
    pub count: usize,
    /// How many stand in a row.
    pub across: usize,
    /// How wide each is, and how tall.
    pub wide: f32,
    /// See [`Self::wide`].
    pub tall: f32,
}

/// Which way a key goes among them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// To the next one.
    Next,
    /// To the one before.
    Back,
    /// So many rows up.
    Up(usize),
    /// So many rows down.
    Down(usize),
    /// To the first one.
    First,
    /// To the last one.
    Last,
}

/// Where a tile that is dropped goes: beside another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Landing {
    /// The number of that one.
    pub beside: usize,
    /// Whether it goes after it, and not before it.
    pub is_after: bool,
}

impl Landing {
    /// The number of the tile that it goes before, or how many there are.
    #[must_use]
    pub fn before(self) -> usize {
        self.beside + usize::from(self.is_after)
    }
}

impl Grid {
    /// As many of `count` tiles in a row as there is `room` for where each has to be `least` wide. They fill the room.
    #[must_use]
    pub fn within(room: f32, least: f32, tall: f32, count: usize) -> Self {
        let across = saturating_usize((room / least).floor()).max(1);
        Self {
            count,
            across,
            wide: room / nearest_f32(across),
            tall,
        }
    }

    /// How many rows there are.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.count.div_ceil(self.across)
    }

    /// Where the tile of the number `number` is: how far from the start of the rows, and how far below the top of the first.
    #[must_use]
    pub fn place(&self, number: usize) -> (f32, f32) {
        let (row, place) = (number / self.across, number % self.across);
        (nearest_f32(place) * self.wide, nearest_f32(row) * self.tall)
    }

    /// Where a tile goes that is dropped `along` from the start of the rows and `down` from the top of the first. `None`
    /// where there are no tiles.
    #[must_use]
    pub fn landing(&self, along: f32, down: f32) -> Option<Landing> {
        let last = self.count.checked_sub(1)?;
        let row = saturating_usize((down / self.tall).floor()).min(self.rows() - 1);
        let along = (along / self.wide).max(0.);
        let place = saturating_usize(along.floor()).min(self.across - 1);
        let beside = row * self.across + place;
        Some(if beside > last {
            Landing {
                beside: last,
                is_after: true,
            }
        } else {
            Landing {
                beside,
                is_after: along - nearest_f32(place) >= 0.5,
            }
        })
    }

    /// The number of the tile that a key goes to from the one of the number `from`. Up and down it stays in its place in
    /// the row, but for a last row that has none there.
    #[must_use]
    pub fn gone(&self, from: usize, way: Way) -> usize {
        let last = self.count.saturating_sub(1);
        let row = from / self.across;
        let to = match way {
            Way::Next => from + 1,
            Way::Back => from.saturating_sub(1),
            Way::Up(rows) => from - rows.min(row) * self.across,
            Way::Down(rows) => from + rows.min((last / self.across).saturating_sub(row)) * self.across,
            Way::First => 0,
            Way::Last => last,
        };
        to.min(last)
    }

    /// Before which tile those that are `moving` have to go for all of them to come past others that `way`.
    #[must_use]
    pub fn beyond(&self, moving: &BTreeSet<usize>, way: Way) -> usize {
        let first = moving.first().copied().unwrap_or_default();
        let after = moving.last().map_or(0, |last| last + 1);
        let to = match way {
            Way::Next => after + 1,
            Way::Back => first.saturating_sub(1),
            Way::Up(rows) => first.saturating_sub(rows.saturating_mul(self.across)),
            Way::Down(rows) => after.saturating_add(rows.saturating_mul(self.across)),
            Way::First => 0,
            Way::Last => self.count,
        };
        to.min(self.count)
    }
}

#[cfg(test)]
mod tests {
    use super::super::moved;
    use super::*;

    /// 7 tiles in rows of 3, each 100 wide and 50 tall.
    fn grid() -> Grid {
        let grid = Grid::within(300., 90., 50., 7);
        assert_eq!((grid.across, grid.rows()), (3, 3));
        assert_eq!(nearest_f32(grid.wide).to_bits(), 100_f32.to_bits());
        grid
    }

    #[test]
    fn a_row_has_at_least_one() {
        let grid = Grid::within(50., 90., 50., 7);
        assert_eq!((grid.across, grid.rows()), (1, 7));
        assert_eq!(Grid::within(300., 90., 50., 0).rows(), 0);
    }

    #[test]
    fn each_has_its_place() {
        let places = [0, 2, 4].map(|number| grid().place(number));
        assert_eq!(places, [(0., 0.), (200., 0.), (100., 50.)]);
    }

    #[test]
    fn what_is_dropped_goes_beside_the_nearest() {
        let lands = |along, down| {
            let landing = grid().landing(along, down).expect("there are tiles");
            (landing.beside, landing.is_after, landing.before())
        };
        assert_eq!(lands(10., 10.), (0, false, 0));
        assert_eq!(lands(60., 10.), (0, true, 1));
        assert_eq!(lands(140., 60.), (4, false, 4));
        assert_eq!(lands(299., 60.), (5, true, 6));
        assert_eq!(lands(500., 60.), (5, true, 6), "past the end of the row");
        assert_eq!(lands(-5., -5.), (0, false, 0));
        assert_eq!(lands(250., 140.), (6, true, 7), "where the last row has none");
        assert_eq!(lands(10., 900.), (6, false, 6));
        assert_eq!(Grid { count: 0, ..grid() }.landing(0., 0.), None);
    }

    #[test]
    fn a_key_goes_from_one_to_another() {
        let gone = |from, way| grid().gone(from, way);
        assert_eq!([gone(2, Way::Next), gone(6, Way::Next)], [3, 6]);
        assert_eq!([gone(3, Way::Back), gone(0, Way::Back)], [2, 0]);
        assert_eq!(
            [gone(4, Way::Up(1)), gone(2, Way::Up(1)), gone(6, Way::Up(9))],
            [1, 2, 0]
        );
        assert_eq!([gone(1, Way::Down(1)), gone(3, Way::Down(1))], [4, 6]);
        assert_eq!(gone(5, Way::Down(1)), 6, "the last row is shorter");
        assert_eq!([gone(1, Way::Down(9)), gone(6, Way::Down(1))], [6, 6]);
        assert_eq!([gone(4, Way::First), gone(4, Way::Last)], [0, 6]);
        assert_eq!(Grid { count: 0, ..grid() }.gone(0, Way::Last), 0);
    }

    #[test]
    fn a_step_takes_all_that_move_past_others() {
        let step = |moving: &[usize], way| {
            let moving = moving.iter().copied().collect();
            moved(7, &moving, grid().beyond(&moving, way))
        };
        assert_eq!(step(&[2], Way::Next), Some(vec![0, 1, 3, 2, 4, 5, 6]));
        assert_eq!(step(&[2], Way::Back), Some(vec![0, 2, 1, 3, 4, 5, 6]));
        assert_eq!(step(&[1, 2], Way::Down(1)), Some(vec![0, 3, 4, 5, 1, 2, 6]));
        assert_eq!(step(&[4], Way::Up(1)), Some(vec![0, 4, 1, 2, 3, 5, 6]));
        assert_eq!(step(&[4], Way::First), Some(vec![4, 0, 1, 2, 3, 5, 6]));
        assert_eq!(step(&[0, 3], Way::Last), Some(vec![1, 2, 4, 5, 6, 0, 3]));
        assert_eq!(step(&[6], Way::Next), None);
        assert_eq!(step(&[0], Way::Up(1)), None);
        assert_eq!(step(&[], Way::Next), None);
    }
}
