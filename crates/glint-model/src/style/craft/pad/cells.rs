//! Drawing in pixels: the cells of a grid over a drawing. All cells of one color are one shape, whose outline goes along
//! the lines of the grid and stays sharp however large it is drawn.

use crate::num::{saturating_i32, saturating_u16};
use crate::style::drawing::{Area, Board, Ends, Loop, Paint, Shape, Spot, Way};
use std::collections::{BTreeMap, BTreeSet};

/// A cell of a grid: how many are before it, and how many over it.
pub type Cell = (u16, u16);

/// A grid over a drawing, whose cells are squares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// Its upper left corner.
    corner: Spot,
    /// How long a side of a cell is.
    side: f64,
    /// How many cells there are across.
    across: u16,
    /// How many there are down.
    down: u16,
}

impl Grid {
    /// How many cells there can be along the longer side of a drawing.
    pub const COUNTS: [u8; 6] = [8, 12, 16, 24, 32, 48];
    /// How far a place can be from a line of the grid and still be on it, in cells.
    const ON: f64 = 0.02;

    /// The one over `view` with `count` cells along its longer side.
    #[must_use]
    pub fn of(view: Area, count: u8) -> Self {
        let side = view.wide.max(view.high) / f64::from(count.max(1));
        let cells = |long: f64| saturating_u16((long / side - Self::ON).ceil().max(1.));
        Self {
            corner: (view.left, view.top),
            side,
            across: cells(view.wide),
            down: cells(view.high),
        }
    }

    /// How many cells there are across, and how many down.
    #[must_use]
    pub const fn sides(self) -> (u16, u16) {
        (self.across, self.down)
    }

    /// The cell that `spot` is on.
    #[must_use]
    pub fn cell(self, spot: Spot) -> Option<Cell> {
        let at = |at: f64, corner: f64, count: u16| {
            let nth = ((at - corner) / self.side).floor();
            (nth >= 0. && nth < f64::from(count)).then(|| saturating_u16(nth))
        };
        at(spot.0, self.corner.0, self.across).zip(at(spot.1, self.corner.1, self.down))
    }

    /// Where the middle of `cell` is.
    #[must_use]
    pub fn middle(self, cell: Cell) -> Spot {
        let at = |nth: u16, corner: f64| corner + (f64::from(nth) + 0.5) * self.side;
        (at(cell.0, self.corner.0), at(cell.1, self.corner.1))
    }

    /// The box of `cell`.
    #[must_use]
    pub fn area(self, cell: Cell) -> Area {
        let middle = self.middle(cell);
        Area {
            left: middle.0 - self.side / 2.,
            top: middle.1 - self.side / 2.,
            wide: self.side,
            high: self.side,
        }
    }

    /// The cells that a hand goes over on its way from one place to the other, however fast it goes.
    #[must_use]
    pub fn on_the_way(self, from: Spot, to: Spot) -> BTreeSet<Cell> {
        let long = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        let steps = (long / self.side * 2.).ceil().clamp(1., 1000.);
        let at = |step: u16| {
            let share = f64::from(step) / steps;
            self.cell((from.0 + (to.0 - from.0) * share, from.1 + (to.1 - from.1) * share))
        };
        (0..=saturating_u16(steps)).filter_map(at).collect()
    }

    /// The nth line of the grid that a place is on, each way. `None` where it is on none.
    fn line(self, spot: Spot) -> Option<(i32, i32)> {
        let on = |at: f64, corner: f64| {
            let cells = (at - corner) / self.side;
            let line = cells.round();
            ((cells - line).abs() <= Self::ON).then(|| saturating_i32(line))
        };
        on(spot.0, self.corner.0).zip(on(spot.1, self.corner.1))
    }

    /// The cells that `shape` is made of. `None` for one that isn't made of any: one with a line, or a corner that is on
    /// no line of the grid, or a side that goes aslant.
    #[must_use]
    pub fn cells(self, shape: &Shape) -> Option<BTreeSet<Cell>> {
        if !shape.is_crisp || shape.line.is_some() || shape.fill.is_none() {
            return None;
        }
        let across = usize::from(self.across);
        // How often what is right of a line goes round, and how often it is crossed, for each line of each row.
        let mut turns = vec![(0_i32, 0_i32); (across + 1) * usize::from(self.down)];
        for one in shape.places.iter().flatten() {
            let mut lines = Vec::with_capacity(one.ways.len() + 2);
            lines.push(self.line(one.from)?);
            for way in &one.ways {
                match way {
                    Way::Straight(to) => lines.push(self.line(*to)?),
                    Way::Bent(..) => return None,
                }
            }
            lines.push(lines[0]);
            for (from, to) in lines.iter().zip(lines.iter().skip(1)) {
                if from.0 != to.0 && from.1 != to.1 {
                    return None;
                }
                let line = usize::from(saturating_u16(from.0)).min(across);
                let sign = if to.1 > from.1 { 1 } else { -1 };
                for row in from.1.min(to.1).max(0)..from.1.max(to.1).min(self.down.into()) {
                    let row = usize::from(saturating_u16(row));
                    let turn = &mut turns[row * (across + 1) + line];
                    *turn = (turn.0 + sign, turn.1 + 1);
                }
            }
        }
        let mut cells = BTreeSet::new();
        for row in 0..self.down {
            let mut all = (0, 0);
            for column in 0..self.across {
                let turn = turns[usize::from(row) * (across + 1) + usize::from(column)];
                all = (all.0 + turn.0, all.1 + turn.1);
                if if shape.has_holes { all.1 % 2 != 0 } else { all.0 != 0 } {
                    cells.insert((column, row));
                }
            }
        }
        Some(cells)
    }

    /// The shape that is `cells` in `paint`.
    #[must_use]
    pub fn shape(self, cells: &BTreeSet<Cell>, paint: Paint) -> Shape {
        Shape {
            fill: Some(paint),
            ends: Ends::Flat,
            is_crisp: true,
            ..Shape::new(self.outlines(cells))
        }
    }

    /// The outlines of `cells`: round the clock where they end, and the other way round where there is a hole in them.
    fn outlines(self, cells: &BTreeSet<Cell>) -> Vec<Loop> {
        // Each side between a cell and what is none, by where it begins: a cell is at the right of its sides.
        let mut sides: BTreeMap<(i32, i32), Vec<(i32, i32)>> = BTreeMap::new();
        let has = |x: i32, y: i32| {
            let cell = u16::try_from(x).ok().zip(u16::try_from(y).ok());
            cell.is_some_and(|cell| cells.contains(&cell))
        };
        for (x, y) in cells.iter().map(|(x, y)| (i32::from(*x), i32::from(*y))) {
            let round = [
                ((0, -1), (x, y), (1, 0)),
                ((1, 0), (x + 1, y), (0, 1)),
                ((0, 1), (x + 1, y + 1), (-1, 0)),
                ((-1, 0), (x, y + 1), (0, -1)),
            ];
            for (beside, from, way) in round {
                if !has(x + beside.0, y + beside.1) {
                    sides.entry(from).or_default().push(way);
                }
            }
        }
        let spot = |(x, y): (i32, i32)| {
            let at = |line: i32, corner: f64| corner + f64::from(line) * self.side;
            (at(x, self.corner.0), at(y, self.corner.1))
        };
        let mut all = Vec::new();
        while let Some((start, first)) = sides.iter().find_map(|(at, ways)| Some((*at, *ways.first()?))) {
            let (mut at, mut way) = (start, first);
            let mut corners = Vec::new();
            loop {
                if let Some(ways) = sides.get_mut(&at) {
                    // Where two cells meet at a corner alone, it turns to the right, and stays on the one it is on.
                    let right = (-way.1, way.0);
                    let turns = ways.iter().position(|next| *next == right).unwrap_or(0);
                    let next = ways.swap_remove(turns);
                    if ways.is_empty() {
                        sides.remove(&at);
                    }
                    if next != way || corners.is_empty() {
                        corners.push(spot(at));
                    }
                    way = next;
                }
                at = (at.0 + way.0, at.1 + way.1);
                if at == start || !sides.contains_key(&at) {
                    break;
                }
            }
            let mut corners = corners.into_iter();
            all.extend(corners.next().map(|from| Loop {
                from,
                ways: corners.map(Way::Straight).collect(),
                is_closed: true,
            }));
        }
        all
    }
}

impl Board {
    /// What `cell` of `grid` is painted in, where it is a pixel.
    #[must_use]
    pub fn pixel(&self, grid: Grid, cell: Cell) -> Option<Paint> {
        let middle = grid.middle(cell);
        let mut here = self.shapes.iter().rev().filter(|shape| shape.is_at(middle, 0.));
        here.find_map(|shape| grid.cells(shape)?.contains(&cell).then_some(shape.fill)?)
    }

    /// The cells round `cell` that are painted in the same as it, or in nothing as it is, as far as they lie side by side.
    #[must_use]
    pub fn alike(&self, grid: Grid, cell: Cell) -> BTreeSet<Cell> {
        let mut paints: BTreeMap<Cell, Option<Paint>> = BTreeMap::new();
        for shape in &self.shapes {
            for cell in grid.cells(shape).into_iter().flatten() {
                paints.insert(cell, shape.fill);
            }
        }
        let paint = |cell: &Cell| paints.get(cell).copied().flatten();
        let wanted = paint(&cell);
        let (across, down) = grid.sides();
        let mut found = BTreeSet::from([cell]);
        let mut left = vec![cell];
        while let Some((x, y)) = left.pop() {
            let beside = [
                x.checked_sub(1).map(|x| (x, y)),
                y.checked_sub(1).map(|y| (x, y)),
                (x + 1 < across).then_some((x + 1, y)),
                (y + 1 < down).then_some((x, y + 1)),
            ];
            for next in beside.into_iter().flatten() {
                if paint(&next) == wanted && found.insert(next) {
                    left.push(next);
                }
            }
        }
        found
    }

    /// Has `cells` of `grid` painted in `paint`, and in nothing else that is made of its cells. Without a paint they are
    /// rubbed out. Whether anything is another now.
    pub fn paint(&mut self, grid: Grid, cells: &BTreeSet<Cell>, paint: Option<Paint>) -> bool {
        let mut is_changed = false;
        let mut is_painted = false;
        // As long as only pixels are over it, what is painted in the same color takes the cells.
        let mut is_top = true;
        for nth in (0..self.shapes.len()).rev() {
            let Some(mut own) = grid.cells(&self.shapes[nth]) else {
                is_top = false;
                continue;
            };
            let count = own.len();
            if is_top && !is_painted && paint.is_some() && self.shapes[nth].fill == paint {
                own.extend(cells);
                is_painted = true;
            } else {
                own.retain(|cell| !cells.contains(cell));
            }
            if own.len() == count {
                continue;
            }
            is_changed = true;
            match self.shapes[nth].fill.filter(|_| !own.is_empty()) {
                Some(fill) => self.shapes[nth] = grid.shape(&own, fill),
                None => _ = self.take(nth),
            }
        }
        if let Some(paint) = paint.filter(|_| !is_painted && !cells.is_empty()) {
            self.put(grid.shape(cells, paint));
            is_changed = true;
        }
        is_changed
    }
}

/// How many cells a drawing of pixels has along its longer side, by the lengths of the sides of its shapes. `None` for
/// one without pixels.
#[must_use]
pub fn count_in(board: &Board) -> Option<u8> {
    let mut pixels = board
        .shapes
        .iter()
        .filter(|shape| shape.is_crisp && shape.fill.is_some())
        .peekable();
    pixels.peek()?;
    let pixels: Vec<&Shape> = pixels.collect();
    let fits = |count: &&u8| {
        pixels
            .iter()
            .all(|shape| Grid::of(board.view, **count).cells(shape).is_some())
    };
    Grid::COUNTS.iter().find(fits).copied()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::nearest_f64;
    use crate::style::Role;
    use crate::style::drawing::Dye;

    const VIEW: Area = Area {
        left: 0.,
        top: 0.,
        wide: 32.,
        high: 16.,
    };

    fn cells(rows: &[&str]) -> BTreeSet<Cell> {
        let row = |(y, row): (usize, &&str)| {
            let columns = row.chars().enumerate().filter(|(_, sign)| *sign == '#');
            columns
                .map(|(x, _)| (saturating_u16(nearest_f64(x)), saturating_u16(nearest_f64(y))))
                .collect::<Vec<_>>()
        };
        rows.iter().enumerate().flat_map(row).collect()
    }

    #[test]
    fn a_grid_has_square_cells_and_says_which_a_place_is_on() {
        let grid = Grid::of(VIEW, 16);
        assert_eq!(grid.sides(), (16, 8));
        assert_eq!(
            (grid.cell((5., 3.9)), grid.cell((32., 3.)), grid.cell((-0.1, 3.))),
            (Some((2, 1)), None, None)
        );
        assert_eq!(
            (grid.middle((2, 1)), grid.area((2, 1))),
            ((5., 3.), Area::between((4., 2.), (6., 4.)))
        );
        // A hand that goes fast leaves out none.
        let way = grid.on_the_way((1., 1.), (31., 15.));
        assert!(way.contains(&(0, 0)) && way.contains(&(15, 7)) && way.len() >= 16);
        let beside = |one: &Cell, other: &Cell| one.0.abs_diff(other.0) <= 1 && one.1.abs_diff(other.1) <= 1;
        assert!(
            way.iter()
                .zip(way.iter().skip(1))
                .all(|(one, other)| beside(one, other))
        );
    }

    #[test]
    fn cells_are_one_outline_with_its_holes_and_are_found_in_it_again() {
        let grid = Grid::of(VIEW, 16);
        for (rows, loops, corners) in [
            (&["##", "##"][..], 1, 4),
            (&["###", "# #", "###"], 2, 8),
            (&["# ", " #"], 2, 8),
            (&["#  #", "    ", "####"], 3, 12),
            (&[" # ", "###", " # "], 1, 12),
        ] {
            let cells = cells(rows);
            let shape = grid.shape(&cells, Dye::OWN.into());
            let outlines = &shape.places[0];
            assert_eq!(outlines.len(), loops, "{rows:?}");
            assert_eq!(
                outlines.iter().map(|one| one.ways.len() + 1).sum::<usize>(),
                corners,
                "{rows:?}"
            );
            assert_eq!(grid.cells(&shape).as_ref(), Some(&cells), "{rows:?}");
            // It goes for the same in another rule of what is inside.
            let other = Shape {
                has_holes: true,
                ..shape.clone()
            };
            assert_eq!(grid.cells(&other).as_ref(), Some(&cells), "{rows:?}");
        }
    }

    #[test]
    fn what_isnt_made_of_cells_is_none() {
        let grid = Grid::of(VIEW, 16);
        let shape = grid.shape(&cells(&["##"]), Dye::OWN.into());
        let lined = Shape {
            line: Some(Dye::OWN.into()),
            ..shape.clone()
        };
        let smooth = Shape {
            is_crisp: false,
            ..shape.clone()
        };
        let moved = shape.brought(&|(x, y)| (x + 0.5, y));
        let aslant = shape.brought(&|(x, y)| (x, y + x));
        assert!(
            [lined, smooth, moved, aslant]
                .iter()
                .all(|shape| grid.cells(shape).is_none())
        );
        // One that goes over the edge has the cells that are there.
        let over = shape.brought(&|(x, y)| (x - 2., y));
        assert_eq!(grid.cells(&over), Some(cells(&["#"])));
    }

    #[test]
    fn a_cell_has_one_paint_and_takes_it_from_what_is_beside_it() {
        let grid = Grid::of(VIEW, 16);
        let (red, blue) = (Paint::from(Dye::of(Role::Red)), Paint::from(Dye::of(Role::Blue)));
        let mut board = Board::sized(32., 16.);
        assert!(board.paint(grid, &cells(&["###", "###"]), Some(red)));
        assert!(board.paint(grid, &cells(&["   ", " ##"]), Some(blue)));
        assert_eq!(board.shapes.len(), 2);
        assert!(board.paint(grid, &cells(&[" #"]), Some(blue)));
        assert_eq!(board.shapes.len(), 2);
        assert_eq!(
            (
                board.pixel(grid, (1, 0)),
                board.pixel(grid, (0, 0)),
                board.pixel(grid, (9, 0))
            ),
            (Some(blue), Some(red), None)
        );
        // Painted again as it is, nothing is another.
        assert!(!board.paint(grid, &cells(&["#"]), Some(red)));
        assert_eq!(board.alike(grid, (1, 0)), cells(&[" #", " ##"]));
        assert_eq!(board.alike(grid, (0, 0)), cells(&["#", "#"]));
        assert_eq!(board.alike(grid, (9, 0)).len(), 16 * 8 - 6);
        // The last cell of a color takes the shape with it.
        assert!(board.paint(grid, &cells(&["###", "###"]), None));
        assert!(board.shapes.is_empty() && !board.paint(grid, &cells(&["#"]), None));
    }

    #[test]
    fn pixels_over_another_shape_are_painted_over_it_and_those_under_it_stay_there() {
        let grid = Grid::of(VIEW, 16);
        let red = Paint::from(Dye::of(Role::Red));
        let mut board = Board::sized(32., 16.);
        board.paint(grid, &cells(&["#"]), Some(red));
        board.put(Shape::new(vec![Loop {
            from: (0., 0.),
            ways: vec![Way::Straight((9., 9.))],
            is_closed: false,
        }]));
        board.paint(grid, &cells(&["  #"]), Some(red));
        assert_eq!(board.shapes.len(), 3);
        assert_eq!(count_in(&board), Some(16));
        assert_eq!(count_in(&Board::sized(32., 16.)), None);
    }
}
