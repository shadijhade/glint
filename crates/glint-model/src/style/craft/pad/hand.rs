//! What a hand does to a board with each of its tools: which shape a stroke makes, what a press fills, and what is rubbed
//! out.

use super::{Cell, Corner, Ends, Figure, Grid, Paint, Shape, Symmetry, path, smooth};
use crate::english;
use crate::num::saturating_u8;
use crate::style::drawing::{Area, Board, Dye, Loop, Spot};
use crate::style::{Role, choice};
use crate::wallpaper::Percent;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How many times as long the longer side of a drawing is as the thickest line on it.
const THICKEST: f64 = 4.;

choice! {
    /// What is drawn with.
    Tool {
        /// Takes hold of what is there: moves it, sizes it and turns it.
        // For translators: a tool of a drawing pad: it takes hold of shapes that are there, to move and to change them.
        Select "select" english!("Choose and move"),
        /// Goes where the hand goes.
        // For translators: a tool of a drawing pad: lines drawn by hand.
        Brush "brush" english!("Brush"),
        /// Goes from corner to corner, which are set one by one.
        // For translators: a tool of a drawing pad: a line from corner to corner, each of which can be round.
        Pen "pen" english!("Path from corner to corner"),
        /// A straight line.
        // For translators: a tool of a drawing pad.
        Line "line" english!("Straight line"),
        /// A rectangle, whose corners can be round.
        // For translators: a tool of a drawing pad.
        Box "box" english!("Rectangle"),
        /// An oval.
        // For translators: a tool of a drawing pad: circles and ovals.
        Oval "oval" english!("Oval"),
        /// One with a few corners.
        // For translators: a tool of a drawing pad: a triangle, a hexagon and so on.
        Corners "corners" english!("Polygon"),
        /// A star.
        // For translators: a tool of a drawing pad.
        Star "star" english!("Star"),
        /// The cells of a grid.
        // For translators: a tool of a drawing pad: it colors small squares one by one.
        Pixels "pixels" english!("Pixels"),
        /// Fills a shape, or cells of a grid that are alike.
        // For translators: a tool of a drawing pad: a press fills a shape with color.
        Fill "fill" english!("Fill with color"),
        /// Takes off what it goes over.
        // For translators: a tool of a drawing pad.
        Rubber "rubber" english!("Eraser"),
    } default Brush
}

impl Tool {
    /// Whether it goes by the cells of a grid.
    #[must_use]
    pub const fn is_of_cells(self) -> bool {
        matches!(self, Self::Pixels)
    }

    /// Whether what it makes is there several times where that is chosen.
    #[must_use]
    pub const fn makes(self) -> bool {
        !matches!(self, Self::Select | Self::Fill | Self::Rubber)
    }

    /// Whether it draws a figure out from one place to another.
    #[must_use]
    pub const fn draws_out(self) -> bool {
        matches!(self, Self::Line | Self::Box | Self::Oval | Self::Corners | Self::Star)
    }
}

/// What a hand draws in, and how.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hand {
    /// What shapes are filled with.
    pub fill: Option<Paint>,
    /// What lines are drawn in.
    pub line: Option<Paint>,
    /// How thick lines are: all of it is a quarter of the longer side of the drawing.
    pub thick: Percent,
    /// How lines end.
    pub ends: Ends,
    /// How often what is drawn is there.
    pub symmetry: Symmetry,
    /// How many times round the middle, where the symmetry goes by that.
    pub times: u8,
    /// How many corners a polygon has, and how many points a star.
    pub corners: u8,
    /// How round the corners of a rectangle are.
    pub round: Percent,
    /// How many cells there are along the longer side.
    pub count: u8,
}

impl Hand {
    /// The one that begins to draw in `view`.
    #[must_use]
    pub fn usual(view: Area) -> Self {
        // The thick line of a sign would be a beam in a picture as large as the window.
        let is_scene = view.wide.max(view.high) >= 1000.;
        Self {
            fill: Some(Dye::of(Role::Accent).into()),
            line: None,
            thick: Percent::new(if is_scene { 4 } else { 16 }),
            ends: Ends::Round,
            symmetry: Symmetry::Off,
            times: 6,
            corners: 5,
            round: Percent::NONE,
            count: 16,
        }
    }

    /// How thick its lines are in `view`.
    #[must_use]
    pub fn thick_in(&self, view: Area) -> f64 {
        view.wide.max(view.high) / THICKEST * f64::from(self.thick.get().max(1)) / 100.
    }

    /// What [`Self::thick`] is for lines that are so `thick` in `view`.
    #[must_use]
    pub fn share_of(thick: f64, view: Area) -> Percent {
        let share = thick / (view.wide.max(view.high) / THICKEST) * 100.;
        Percent::new(saturating_u8(share.round().clamp(1., 100.)))
    }

    /// What lines are drawn in that are nothing but a line: in the color of shapes where none is chosen for lines, for
    /// there to be something to see.
    fn alone(&self) -> Paint {
        let of_shapes = self.line.or(self.fill);
        of_shapes.unwrap_or_else(|| Dye::of(Role::Text).into())
    }

    /// The shape of `one` on `board`, in all of its places.
    fn made(&self, board: &Board, one: Loop) -> Shape {
        let is_filled = one.is_closed && (self.fill.is_some() || self.line.is_some());
        let (fill, line) = if is_filled {
            (self.fill, self.line)
        } else {
            (None, Some(self.alone()))
        };
        let mut shape = Shape {
            fill,
            line,
            thick: self.thick_in(board.view),
            ends: self.ends,
            ..Shape::new(vec![one])
        };
        let reach = shape.reach();
        shape.places = self
            .symmetry
            .places(board.view, self.times, &shape.places.concat(), reach);
        shape
    }

    /// What `tool` draws out on `board` from one place to the other, which is `even` on all sides if that is wanted. `None`
    /// where there is nothing between the two, and with another tool.
    #[must_use]
    pub fn figure(&self, tool: Tool, board: &Board, (from, to): (Spot, Spot), even: bool) -> Option<Shape> {
        let figure = match tool {
            Tool::Line => Figure::Line,
            Tool::Box => Figure::Box(self.round),
            Tool::Oval => Figure::Oval,
            Tool::Corners => Figure::Corners(self.corners),
            Tool::Star => Figure::Star(self.corners),
            _ => return None,
        };
        Some(self.made(board, figure.drawn_out(from, to, even)?))
    }

    /// What `tool` draws in the middle of `board` where nobody says from where to where: half as large as that.
    #[must_use]
    pub fn figure_in_middle(&self, tool: Tool, board: &Board) -> Option<Shape> {
        let (view, side) = (board.view, board.view.wide.min(board.view.high) / 4.);
        let (x, y) = view.middle();
        self.figure(tool, board, ((x - side, y - side), (x + side, y + side)), false)
    }

    /// What the brush leaves along `spots`, where a pixel is as large as `dot`. `None` of none.
    #[must_use]
    pub fn stroke(&self, board: &Board, spots: &[Spot], dot: f64) -> Option<Shape> {
        let line = Self {
            fill: None,
            line: Some(self.alone()),
            ends: Ends::Round,
            ..*self
        };
        Some(line.made(board, smooth(spots, dot)?))
    }

    /// The path of the pen from corner to corner, which goes back to the first where it is closed. `None` of fewer than two.
    #[must_use]
    pub fn path(&self, board: &Board, corners: &[Corner], is_closed: bool) -> Option<Shape> {
        (corners.len() > 1)
            .then(|| path(corners, is_closed))?
            .map(|one| self.made(board, one))
    }

    /// The grid that it draws pixels in on `board`.
    #[must_use]
    pub fn grid(&self, board: &Board) -> Grid {
        Grid::of(board.view, self.count)
    }

    /// `cells` in all the places that the symmetry has them in.
    fn cells(&self, board: &Board, cells: &BTreeSet<Cell>) -> BTreeSet<Cell> {
        let grid = self.grid(board);
        let copies = self.symmetry.copies(board.view, self.times);
        let each = cells.iter().flat_map(|cell| {
            let middle = grid.middle(*cell);
            copies.iter().filter_map(move |copy| grid.cell(copy.bring(middle)))
        });
        each.collect()
    }

    /// Paints the pixels that it goes over on its way from one place to the other. Whether anything is another then.
    pub fn paints(&self, board: &mut Board, from: Spot, to: Spot) -> bool {
        let grid = self.grid(board);
        let cells = self.cells(board, &grid.on_the_way(from, to));
        board.paint(grid, &cells, Some(self.color()))
    }

    /// What pixels are painted in, and what shapes are filled with by a press.
    #[must_use]
    pub fn color(&self) -> Paint {
        self.fill.unwrap_or_else(|| self.alone())
    }

    /// Fills what is at `at`, or so `near` to it: the pixels there that are alike, or a shape. On nothing, it fills the cells
    /// that are free there if there are pixels on `board` at all. Whether anything is another then.
    pub fn fills(&self, board: &mut Board, at: Spot, near: f64) -> bool {
        let grid = self.grid(board);
        let color = self.color();
        let nth = board.at(at, near);
        let has_pixels = |shape: &Shape| grid.cells(shape).is_some();
        let is_of_cells = match nth.and_then(|nth| board.shapes.get(nth)) {
            Some(shape) => has_pixels(shape),
            None => board.shapes.iter().any(has_pixels),
        };
        if is_of_cells {
            let Some(cell) = grid.cell(at) else {
                return false;
            };
            let cells = board.alike(grid, cell);
            return board.paint(grid, &cells, Some(color));
        }
        let Some(shape) = nth.and_then(|nth| board.shapes.get_mut(nth)) else {
            return false;
        };
        // What is only a line is drawn in it.
        let paint = if shape.fill.is_none() && shape.places.iter().flatten().all(|one| !one.is_closed) {
            &mut shape.line
        } else {
            &mut shape.fill
        };
        let before = paint.replace(color);
        before != Some(color)
    }

    /// Takes off what it goes over on its way from one place to the other: the cells of what is made of pixels, and any other
    /// shape that it comes so `near` to as a whole. Whether there was anything.
    pub fn rubs(&self, board: &mut Board, from: Spot, to: Spot, near: f64) -> bool {
        let grid = self.grid(board);
        let way = grid.on_the_way(from, to);
        let spots: Vec<Spot> = way.iter().map(|cell| grid.middle(*cell)).chain([from, to]).collect();
        let mut is_changed = board.paint(grid, &self.cells(board, &way), None);
        for nth in (0..board.shapes.len()).rev() {
            let shape = &board.shapes[nth];
            // The middle of a cell can be off the way by half of one.
            let is_on = |spot: &Spot| off_the_way(*spot, from, to) <= near && shape.is_at(*spot, near);
            if grid.cells(shape).is_none() && spots.iter().any(is_on) {
                board.take(nth);
                is_changed = true;
            }
        }
        is_changed
    }
}

/// How far `spot` is from the way between two places.
fn off_the_way(spot: Spot, from: Spot, to: Spot) -> f64 {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let long = across * across + down * down;
    let share = if long > 0. {
        (((spot.0 - from.0) * across + (spot.1 - from.1) * down) / long).clamp(0., 1.)
    } else {
        0.
    };
    (spot.0 - from.0 - share * across).hypot(spot.1 - from.1 - share * down)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::Color;

    fn board() -> Board {
        Board::sized(48., 48.)
    }

    fn color(red: u8) -> Paint {
        Dye::Is(Color([red, 0, 0])).into()
    }

    #[test]
    fn a_figure_is_there_as_often_as_the_symmetry_says() {
        let mut hand = Hand::usual(board().view);
        let of = |hand: &Hand, tool| hand.figure(tool, &board(), ((4., 4.), (14., 12.)), false);
        assert_eq!(of(&hand, Tool::Oval).map(|shape| shape.places.len()), Some(1));
        hand.symmetry = Symmetry::Mirror;
        assert_eq!(of(&hand, Tool::Oval).map(|shape| shape.places.len()), Some(2));
        hand.symmetry = Symmetry::Kaleidoscope;
        assert_eq!(of(&hand, Tool::Star).map(|shape| shape.places.len()), Some(12));
        assert_eq!(of(&hand, Tool::Brush), None);
        for tool in Tool::ALL {
            let made = hand.figure_in_middle(*tool, &board());
            assert_eq!(made.is_some(), tool.draws_out(), "{tool:?}");
        }
    }

    #[test]
    fn a_line_is_always_seen_and_what_is_closed_has_both_paints() {
        let mut hand = Hand::usual(board().view);
        let look = |hand: &Hand, tool| {
            let shape = hand.figure(tool, &board(), ((4., 4.), (14., 12.)), false);
            shape.map(|shape| (shape.fill, shape.line))
        };
        let accent = hand.fill;
        assert_eq!(look(&hand, Tool::Line), Some((None, accent)));
        assert_eq!(look(&hand, Tool::Box), Some((accent, None)));
        hand.line = Some(color(9));
        assert_eq!(look(&hand, Tool::Line), Some((None, Some(color(9)))));
        assert_eq!(look(&hand, Tool::Box), Some((accent, Some(color(9)))));
        (hand.fill, hand.line) = (None, None);
        let text = Some(Dye::of(Role::Text).into());
        assert_eq!(look(&hand, Tool::Box), Some((None, text)));
        let corners = [Corner::at((1., 1.)), Corner::at((9., 1.)), Corner::at((9., 9.))];
        hand.fill = accent;
        let path = |is_closed: bool| {
            let path = hand.path(&board(), &corners, is_closed).expect("a path");
            (path.fill, path.line)
        };
        assert_eq!((path(true), path(false)), ((accent, None), (None, accent)));
        assert_eq!(hand.path(&board(), &corners[..1], false), None);
        let stroke = hand.stroke(&board(), &[(4., 4.), (20., 9.)], 0.2).expect("a stroke");
        assert_eq!((stroke.fill, stroke.line), (None, accent));
    }

    #[test]
    fn how_thick_a_line_is_goes_by_the_size_of_the_drawing_and_back() {
        for view in [board().view, Board::sized(1600., 1000.).view] {
            for thick in [1, 7, 40, 100] {
                let hand = Hand {
                    thick: Percent::new(thick),
                    ..Hand::usual(view)
                };
                assert_eq!(Hand::share_of(hand.thick_in(view), view), hand.thick);
            }
        }
        assert!((Hand::usual(board().view).thick_in(board().view) - 1.92).abs() < 1e-9);
    }

    #[test]
    fn a_press_fills_a_shape_or_the_pixels_that_are_alike() {
        let mut hand = Hand::usual(board().view);
        let mut board = board();
        // On an empty board there is nothing to fill.
        assert!(!hand.fills(&mut board, (5., 5.), 1.));
        let shape = hand
            .figure(Tool::Oval, &board, ((4., 4.), (20., 20.)), false)
            .expect("one");
        board.put(shape);
        hand.fill = Some(color(7));
        assert!(hand.fills(&mut board, (12., 12.), 1.) && !hand.fills(&mut board, (12., 12.), 1.));
        assert_eq!(board.shapes[0].fill, Some(color(7)));
        assert!(!hand.fills(&mut board, (40., 40.), 1.));
        // A line has nothing in it to be filled: it takes the color itself.
        let line = hand
            .figure(Tool::Line, &board, ((30., 4.), (40., 4.)), false)
            .expect("one");
        let nth = board.put(line);
        hand.fill = Some(color(8));
        assert!(hand.fills(&mut board, (35., 4.), 1.));
        assert_eq!((board.shapes[nth].fill, board.shapes[nth].line), (None, Some(color(8))));
        // Pixels: the cells round one that are as it is.
        let mut board = Board::sized(48., 48.);
        assert!(hand.paints(&mut board, (1., 1.), (47., 1.)));
        assert!(hand.fills(&mut board, (10., 40.), 1.));
        assert_eq!(board.shapes.len(), 1);
        assert_eq!(board.shapes[0].area(), Some(board.view));
    }

    #[test]
    fn pixels_are_painted_in_all_places_and_rubbed_out_again() {
        let mut hand = Hand::usual(board().view);
        hand.symmetry = Symmetry::Mirror;
        let mut board = board();
        assert!(hand.paints(&mut board, (1., 1.), (4., 1.)));
        let grid = hand.grid(&board);
        let cells = |board: &Board| board.shapes.first().and_then(|shape| grid.cells(shape));
        assert_eq!(cells(&board), Some(BTreeSet::from([(0, 0), (1, 0), (14, 0), (15, 0)])));
        assert!(!hand.paints(&mut board, (1., 1.), (4., 1.)));
        assert!(hand.rubs(&mut board, (1., 1.), (1., 1.), 1.));
        assert_eq!(cells(&board), Some(BTreeSet::from([(1, 0), (14, 0)])));
        assert!(hand.rubs(&mut board, (1., 1.), (5., 1.), 1.) && board.is_empty());
        // Any other shape goes as a whole, where the rubber comes to it.
        let star = hand
            .figure(Tool::Star, &board, ((4., 4.), (20., 20.)), false)
            .expect("one");
        board.put(star);
        assert!(!hand.rubs(&mut board, (1., 40.), (3., 40.), 1.));
        assert!(hand.rubs(&mut board, (1., 13.), (24., 13.), 1.) && board.is_empty());
    }
}
