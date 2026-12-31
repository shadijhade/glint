//! Where the tiles of a view are, for all that asks (the pointer, the keys, the scroll): all alike in columns, as the grid
//! has them ([`grid`](crate::grid)), or each as wide as its picture, as in the Photos view ([`wall`](crate::wall)).
//!
//! In groups, either has titles between ([`parts`](crate::parts)).
//!
//! What is along a row is counted from where the rows begin, without the space before the first tile.

use crate::grid::{GridFit, Move, Point, grid_move, marquee_hits};
use crate::groups::GroupHeader;
use crate::num::{nearest_f32, nearest_f64, saturating_usize};
use crate::parts::Parts;
use crate::wall::{Cell, Wall};
use std::ops::Range;
use std::sync::Arc;

/// Tiles as they are laid out.
#[derive(Clone, Debug)]
pub enum Tiling {
    /// All alike, in columns.
    Even {
        /// One of them, and how many stand in a row.
        fit: GridFit,
        /// How many there are.
        count: usize,
    },
    /// Each in the shape of its picture.
    Wall(Arc<Wall>),
    /// Either of these in groups, each under its title.
    Parts(Arc<Parts>),
}

impl Default for Tiling {
    /// Nothing at all.
    fn default() -> Self {
        Tiling::Wall(Arc::default())
    }
}

/// Items that are drawn, in order: runs of them, with those left out between that are in folded groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Items(Vec<Range<usize>>);

impl Items {
    /// The items in `pieces`, which follow one another.
    #[must_use]
    pub fn of(pieces: impl IntoIterator<Item = Range<usize>>) -> Items {
        Items(pieces.into_iter().filter(|piece| !piece.is_empty()).collect())
    }

    /// The runs that they are in.
    #[must_use]
    pub fn pieces(&self) -> &[Range<usize>] {
        &self.0
    }

    /// Each of them.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = usize> + Clone + '_ {
        self.0.iter().flat_map(Range::clone)
    }

    /// How many there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.iter().map(ExactSizeIterator::len).sum()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What stays where it is in the view while the tiles are laid out anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Held {
    /// The row that an item is in, by its middle: how far down the view that is.
    Middle(usize, f32),
    /// The first item of the row at the top of the view, and how far into that row the top is, as a share of its height.
    Top(usize, f32),
}

impl Held {
    /// What was at the top of a view that was left at `place` ([`Tiling::place_of`]).
    #[must_use]
    pub fn at(place: f32) -> Held {
        Held::Top(saturating_usize(place.floor()), place - place.floor())
    }
}

impl Tiling {
    /// These in the groups that `headers` head, each under a title that is `title` high ([`Parts::of`]); as they are where
    /// there are none.
    #[must_use]
    pub fn in_groups(self, headers: &[GroupHeader], title: f32) -> Tiling {
        if headers.is_empty() {
            return self;
        }
        Tiling::Parts(Arc::new(Parts::of(self, headers, title)))
    }

    /// Whether every tile is where it is in `other`, as far as both have it.
    #[must_use]
    pub fn is_laid_as(&self, other: &Tiling) -> bool {
        match (self, other) {
            (Tiling::Even { fit: one, .. }, Tiling::Even { fit: two, .. }) => {
                (one.cols, one.tile.height) == (two.cols, two.tile.height)
            }
            (Tiling::Wall(one), Tiling::Wall(two)) => Arc::ptr_eq(one, two),
            (Tiling::Parts(one), Tiling::Parts(two)) => one.is_laid_as(two),
            _ => false,
        }
    }

    /// These with `count` tiles, laid out as they are. A wall and groups stay as they are: there is no telling where one
    /// more would be.
    #[must_use]
    pub fn counting(&self, count: usize) -> Tiling {
        match self {
            Tiling::Even { fit, .. } => Tiling::Even { fit: *fit, count },
            Tiling::Wall(wall) => Tiling::Wall(wall.clone()),
            Tiling::Parts(parts) => Tiling::Parts(parts.clone()),
        }
    }

    /// How many tiles there are.
    #[must_use]
    pub fn count(&self) -> usize {
        match self {
            Tiling::Even { count, .. } => *count,
            Tiling::Wall(wall) => wall.count(),
            Tiling::Parts(parts) => parts.count(),
        }
    }

    /// How many rows there are, with the titles.
    #[must_use]
    pub fn rows(&self) -> usize {
        match self {
            Tiling::Even { fit, count } => count.div_ceil(fit.cols.max(1)),
            Tiling::Wall(wall) => wall.rows(),
            Tiling::Parts(parts) => parts.rows(),
        }
    }

    /// How high they are in all.
    #[must_use]
    pub fn height(&self) -> f32 {
        match self {
            Tiling::Even { fit, .. } => nearest_f32(self.rows()) * fit.tile.height,
            Tiling::Wall(wall) => wall.height(),
            Tiling::Parts(parts) => parts.height(),
        }
    }

    /// How high a row of tiles is; where they differ, about how high.
    #[must_use]
    pub fn row_height(&self) -> f32 {
        match self {
            Tiling::Even { fit, .. } => fit.tile.height,
            Tiling::Wall(wall) => wall.room().row_height(),
            Tiling::Parts(parts) => parts.tiles().row_height(),
        }
    }

    /// The rows in a view that is `view` high and scrolled to `top`.
    #[must_use]
    pub fn lines_in(&self, top: f32, view: f32) -> Range<usize> {
        match self {
            Tiling::Even { fit, .. } => {
                let (rows, row) = (self.rows(), fit.tile.height.max(1.0));
                let line = |y: f32| saturating_usize(y.max(0.0)).min(rows);
                line((top / row).floor())..line(((top + view) / row).ceil())
            }
            Tiling::Wall(wall) => wall.lines_in(top, view),
            Tiling::Parts(parts) => parts.lines_in(top, view),
        }
    }

    /// The items in the rows `lines`, as far as there are that many.
    #[must_use]
    pub fn items_in(&self, lines: Range<usize>) -> Items {
        match self {
            Tiling::Even { fit, count } => {
                let item = |line: usize| line.saturating_mul(fit.cols.max(1)).min(*count);
                Items::of(std::iter::once(item(lines.start)..item(lines.end)))
            }
            Tiling::Wall(wall) => Items::of([wall.items_in(lines.start..lines.end.min(wall.rows()))]),
            Tiling::Parts(parts) => parts.items_in(lines),
        }
    }

    /// The first item of the row at the top of a view that is scrolled to `top`.
    #[must_use]
    pub fn first_at(&self, top: f32) -> usize {
        match self {
            Tiling::Parts(parts) => parts.first_at(top),
            Tiling::Even { .. } | Tiling::Wall(_) => {
                let items = self.items_in(self.lines_in(top, 1.0));
                items.iter().next().unwrap_or_default()
            }
        }
    }

    /// The square that the thumbnail of `item` is asked for at, where the tiles that are all alike have `even`.
    #[must_use]
    pub fn square(&self, item: usize, even: f32) -> f32 {
        match self {
            Tiling::Even { .. } => even,
            Tiling::Wall(wall) => wall.cell(item).map_or(even, |cell| wall.room().square(&cell)),
            Tiling::Parts(parts) => match parts.tiles() {
                Tiling::Wall(wall) => wall.cell(item).map_or(even, |cell| wall.room().square(&cell)),
                _ => even,
            },
        }
    }

    /// The wall that the tiles are, in groups or not.
    #[must_use]
    pub fn wall(&self) -> Option<&Arc<Wall>> {
        match self {
            Tiling::Even { .. } => None,
            Tiling::Wall(wall) => Some(wall),
            Tiling::Parts(parts) => parts.tiles().wall(),
        }
    }

    /// Where the tile of `item` is, with what is between it and the next at every side. None in a folded group.
    #[must_use]
    pub fn cell(&self, item: usize) -> Option<Cell> {
        match self {
            Tiling::Even { fit, count } => (item < *count).then(|| {
                let (row, col) = (item / fit.cols.max(1), item % fit.cols.max(1));
                Cell {
                    along: nearest_f32(col) * fit.tile.width,
                    top: nearest_f64(row) * nearest_f64(fit.tile.height),
                    width: fit.tile.width,
                    height: fit.tile.height,
                }
            }),
            Tiling::Wall(wall) => wall.cell(item),
            Tiling::Parts(parts) => parts.cell(item),
        }
    }

    /// What of the view is about `item`: how far down that begins and how high it is. The row that its tile is in, with the
    /// group's title where it is the first one, and in a folded group the title.
    #[must_use]
    pub fn band(&self, item: usize) -> Option<(f64, f32)> {
        match self {
            Tiling::Parts(parts) => parts.band(item),
            Tiling::Even { .. } | Tiling::Wall(_) => self.cell(item).map(|cell| (cell.top, cell.height)),
        }
    }

    /// Where `item` is seen: its tile, or in a folded group the title, by how far down that begins and how high it is.
    fn seen_at(&self, item: usize) -> Option<(f64, f32)> {
        let folded = match self {
            Tiling::Parts(parts) => parts.folded_title(item),
            Tiling::Even { .. } | Tiling::Wall(_) => None,
        };
        folded.or_else(|| self.cell(item).map(|cell| (cell.top, cell.height)))
    }

    /// The item whose tile is at a point: how far along the rows, and how far down.
    #[must_use]
    pub fn at(&self, point: Point) -> Option<usize> {
        match self {
            Tiling::Even { fit, count } => {
                let (col, row) = ((point.x / fit.tile.width).floor(), (point.y / fit.tile.height).floor());
                // Also none where there is no tile to divide by.
                if !(col >= 0.0 && row >= 0.0 && col < nearest_f32(fit.cols)) {
                    return None;
                }
                let item = saturating_usize(row)
                    .checked_mul(fit.cols)?
                    .checked_add(saturating_usize(col))?;
                (item < *count).then_some(item)
            }
            Tiling::Wall(wall) => wall.at(point),
            Tiling::Parts(parts) => parts.at(point),
        }
    }

    /// The items that a rectangle with its corners at `a` and `b` touches, in order.
    #[must_use]
    pub fn hits(&self, a: Point, b: Point) -> Vec<usize> {
        match self {
            Tiling::Even { fit, count } => {
                let width = nearest_f32(fit.cols) * fit.tile.width;
                marquee_hits(a, b, *count, fit.tile.height, fit.cols, width, 0.0)
            }
            Tiling::Wall(wall) => wall.hits(a, b),
            Tiling::Parts(parts) => parts.hits(a, b),
        }
    }

    /// Where `step` moves the cursor from item `at` in a view `view` high, and how far along the rows it stays while it goes
    /// on up or down, which is `along` once it does. None when it moves nowhere.
    #[must_use]
    pub fn step(&self, step: Move, at: Option<usize>, view: f32, along: Option<f32>) -> Option<(usize, Option<f32>)> {
        match self {
            Tiling::Even { fit, count } => {
                // One row less than the view holds, so that one stays to go on from.
                let whole = saturating_usize((view / fit.tile.height.max(1.0)).floor());
                let page = whole.saturating_sub(1).max(1);
                Some((grid_move(step, at, *count, fit.cols, page)?, None))
            }
            Tiling::Wall(wall) => wall.step(step, at, view, along),
            Tiling::Parts(parts) => parts.step(step, at, view, along),
        }
    }

    /// Whether the row of `item` is in a view `view` high and scrolled to `top` with all its height, but for less than
    /// a pixel: that much is off where the scroll is by the screen's own pixels.
    #[must_use]
    pub fn is_whole(&self, item: usize, top: f32, view: f32) -> bool {
        self.seen_at(item).is_some_and(|(begins, height)| {
            let from = nearest_f32(begins - nearest_f64(top));
            from > -1.0 && from + height < view + 1.0
        })
    }

    /// The first item of the row at `top`, and how far into that row it is, as a share of the row's height.
    fn at_top(&self, top: f32) -> (usize, f32) {
        let item = self.first_at(top);
        let share = self.band(item).filter(|(_, height)| *height > 0.0);
        let share = share.map_or(0.0, |(begins, height)| {
            nearest_f32((nearest_f64(top) - begins) / nearest_f64(height))
        });
        (item, share.clamp(0.0, 0.999))
    }

    /// Where a view is scrolled to that has the row of `item` at its top, but for `share` of it that is above.
    fn top_at(&self, item: usize, share: f32) -> f32 {
        let last = self.count().saturating_sub(1);
        self.band(item.min(last)).map_or(0.0, |(begins, height)| {
            nearest_f32(begins + nearest_f64(share) * nearest_f64(height))
        })
    }

    /// Where a view is scrolled to, as a place that outlasts how the tiles are laid out: the first item of the row at the
    /// top, and how far into that row. A tab keeps it for when it is shown again.
    #[must_use]
    pub fn place_of(&self, top: f32) -> f32 {
        let (item, share) = self.at_top(top);
        nearest_f32(item) + share
    }

    /// Where a view `view` high goes from `top` for the row of `item` to be in it: no further than it has to.
    #[must_use]
    pub fn top_to_show(&self, item: usize, top: f32, view: f32) -> f32 {
        self.band(item).map_or(top, |(begins, height)| {
            let (from, end) = (nearest_f32(begins), nearest_f32(begins + nearest_f64(height)));
            top.min(from).max((end - view).min(from))
        })
    }

    /// What to keep where it is, in a view `view` high and scrolled to `top`, while the tiles are laid out anew (they zoom,
    /// their pane narrows): the item `keep`, which is the focused one, if any of it is in view, or else what is at the top.
    #[must_use]
    pub fn held(&self, top: f32, view: f32, keep: Option<usize>) -> Held {
        let kept = keep.and_then(|kept| {
            let (begins, height) = self.seen_at(kept)?;
            let from = nearest_f32(begins - nearest_f64(top));
            (from < view && from + height > 0.0).then_some(Held::Middle(kept, from + height / 2.0))
        });
        kept.unwrap_or_else(|| {
            let (item, share) = self.at_top(top);
            Held::Top(item, share)
        })
    }

    /// Where a view `view` high is scrolled to for `held` to be where it was, as far as the whole of its row fits and the
    /// ends let it.
    #[must_use]
    pub fn top_with(&self, held: Held, view: f32) -> f32 {
        let top = match held {
            Held::Top(item, share) => self.top_at(item, share),
            Held::Middle(item, middle) => self.seen_at(item).map_or(0.0, |(begins, height)| {
                let from = (middle - height / 2.0).min(view - height).max(0.0);
                nearest_f32(begins - nearest_f64(from))
            }),
        };
        top.min(self.height() - view).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{GridRoom, GridTile, TileSize};
    use crate::wall::Shape;

    /// Tiles 100 wide, `cols` to a row that is `row_height` high.
    fn even(cols: usize, row_height: f32, count: usize) -> Tiling {
        let tile = GridTile {
            width: 100.0,
            height: row_height,
            thumb: 80.0,
        };
        Tiling::Even {
            fit: GridFit { cols, tile },
            count,
        }
    }

    /// Photos that lie and stand by turns, in a pane `width` wide and 800 high.
    fn wall(width: f32, count: usize) -> Tiling {
        let room = GridRoom {
            width,
            height: Some(800.0),
            rem: 16.0,
            scale: 1.0,
            names: false,
            photos: true,
        };
        let sizes = [(3.0, 2.0), (2.0, 3.0), (4.0, 3.0), (16.0, 9.0), (1.0, 1.0)];
        let shapes: Vec<Shape> = (0..count)
            .filter_map(|item| {
                let (width, height) = sizes[item * item % sizes.len()];
                Shape::of(width, height)
            })
            .collect();
        Tiling::Wall(Arc::new(Wall::of(&shapes, &[], room.wall(TileSize::Medium), None)))
    }

    /// Where a view `height` high at `top` goes when `was` becomes `now`, with the item `keep` focused.
    fn kept(was: &Tiling, now: &Tiling, top: f32, height: f32, keep: Option<usize>) -> f32 {
        now.top_with(was.held(top, height, keep), height)
    }

    #[test]
    fn the_focused_tile_stays_where_it_is() {
        let (small, big) = (|count| even(4, 100.0, count), |count| even(2, 200.0, count));
        assert_eq!(kept(&small(20), &big(20), 0.0, 300.0, Some(5)), 2.0 * 200.0 - 50.0);
        assert_eq!(kept(&big(12), &small(12), 350.0, 300.0, Some(5)), 0.0);
        // Out of view, or with none, what is at the top stays there.
        assert_eq!(kept(&small(80), &big(80), 250.0, 300.0, Some(40)), (4.0 + 0.5) * 200.0);
        assert_eq!(kept(&small(80), &big(80), 250.0, 300.0, None), 900.0);
        // Tiles higher than the view begin at its top, and the ends are the ends.
        assert_eq!(kept(&small(40), &even(1, 500.0, 40), 0.0, 300.0, Some(2)), 2.0 * 500.0);
        assert_eq!(kept(&small(4), &big(4), 0.0, 300.0, Some(3)), 100.0);
        assert_eq!(kept(&big(12), &small(12), 900.0, 300.0, None), 0.0);
    }

    #[test]
    fn a_row_is_whole_in_the_view_until_a_pixel_of_it_is_out() {
        let tiles = even(4, 100.0, 40);
        // The second row, in a view as high as two and a half.
        let is_whole = |top: f32| tiles.is_whole(5, top, 250.0);
        assert!(is_whole(0.0) && is_whole(60.0) && is_whole(100.0));
        assert!(is_whole(100.5) && !is_whole(101.0) && !is_whole(150.0) && !is_whole(300.0));
        assert!(tiles.is_whole(9, 50.0, 250.0) && !tiles.is_whole(9, 49.0, 250.0) && !tiles.is_whole(9, 0.0, 250.0));
        // One that is higher than the view never is, and one that isn't there neither.
        assert!(!tiles.is_whole(5, 100.0, 80.0) && !tiles.is_whole(40, 1000.0, 250.0));
    }

    #[test]
    fn between_the_grid_and_photos_what_is_in_view_stays() {
        let (grid, photos) = (even(9, 130.0, 400), wall(1000.0, 400));
        for (was, now) in [(&grid, &photos), (&photos, &grid)] {
            // The first item of the row at the top is in the row at the top.
            let top = was.top_with(Held::at(180.0), 700.0);
            let there = kept(was, now, top, 700.0, None);
            let first = was.first_at(top);
            assert!(
                now.items_in(now.lines_in(there, 1.0)).iter().any(|item| item == first),
                "{first}"
            );
            // The focused one stays by its middle.
            let focused = was.first_at(top + 300.0);
            let middle = |tiling: &Tiling, top: f32| {
                let cell = tiling.cell(focused).expect("a cell");
                nearest_f32(cell.top) + cell.height / 2.0 - top
            };
            let there = kept(was, now, top, 700.0, Some(focused));
            assert!((middle(now, there) - middle(was, top)).abs() < 1.0);
        }
    }

    #[test]
    fn what_is_held_is_the_same_after_other_layouts() {
        // Held once, and not from one layout to the next: that would lose a little of its place at every one.
        let tilings: Vec<Tiling> = (0u16..40)
            .map(|step| wall(700.0 + 30.0 * f32::from(step), 600))
            .collect();
        let top = tilings[0].top_with(Held::at(301.4), 800.0);
        let first = tilings[0].first_at(top);
        let held = tilings[0].held(top, 800.0, None);
        for tiling in &tilings {
            let top = tiling.top_with(held, 800.0);
            let items = tiling.items_in(tiling.lines_in(top, 1.0));
            assert!(items.iter().any(|item| item == first), "{top}");
        }
        assert_eq!(tilings[0].top_with(held, 800.0), top);
    }

    #[test]
    fn an_even_grid_answers_for_its_tiles() {
        let grid = even(4, 100.0, 10);
        assert_eq!((grid.rows(), grid.height(), grid.row_height()), (3, 300.0, 100.0));
        assert_eq!((grid.lines_in(50.0, 100.0), grid.lines_in(100.0, 100.0)), (0..2, 1..2));
        assert_eq!(
            (grid.lines_in(250.0, 900.0), grid.items_in(1..3)),
            (2..3, Items::of(std::iter::once(4..10)))
        );
        let last = grid.cell(9).expect("a cell");
        assert_eq!(
            (last.along, last.top, last.width, last.height),
            (100.0, 200.0, 100.0, 100.0)
        );
        assert_eq!(grid.cell(10), None);
        for item in 0..10 {
            let cell = grid.cell(item).expect("a cell");
            let middle = Point {
                x: cell.along + 50.0,
                y: nearest_f32(cell.top) + 50.0,
            };
            assert_eq!((grid.at(middle), grid.hits(middle, middle)), (Some(item), vec![item]));
        }
        // Beside the tiles, and in the last row behind its last one.
        for (x, y) in [(-1.0, 50.0), (400.0, 50.0), (50.0, -1.0), (250.0, 250.0), (50.0, 300.0)] {
            assert_eq!(grid.at(Point { x, y }), None, "{x} {y}");
        }
        assert_eq!(even(4, 0.0, 10).at(Point { x: 5.0, y: 5.0 }), None);
        // A page is a row less than the view holds.
        assert_eq!(grid.step(Move::PageDown, Some(0), 300.0, None), Some((8, None)));
        assert_eq!(grid.step(Move::PageDown, Some(0), 150.0, None), Some((4, None)));
        assert_eq!(even(4, 100.0, 0).step(Move::Next, None, 300.0, None), None);
    }

    #[test]
    fn a_place_outlasts_a_zoom() {
        let top = |tiling: &Tiling, place: f32| tiling.top_with(Held::at(place), 300.0);
        let (small, big) = (even(4, 100.0, 80), even(2, 200.0, 80));
        assert_eq!((small.place_of(250.0), top(&small, 8.5)), (8.5, 250.0));
        assert_eq!((top(&big, 8.5), top(&even(5, 100.0, 80), 8.5)), (900.0, 150.0));
        assert_eq!((big.place_of(0.0), top(&big, 0.0)), (0.0, 0.0));
        // One past the last item is the end, and where there is nothing there is no place.
        assert_eq!(top(&small, 900.0), 1700.0);
        for none in [even(4, 0.0, 80), even(4, 100.0, 0), Tiling::Wall(Arc::default())] {
            assert_eq!((none.place_of(120.0).fract(), top(&none, 7.5)), (0.0, 0.0));
        }
        let photos = wall(900.0, 400);
        let there = top(&photos, 120.25);
        assert!((top(&photos, photos.place_of(there)) - there).abs() < 0.5);
    }

    #[test]
    fn a_view_goes_no_further_than_it_has_to_for_a_row() {
        let grid = even(4, 100.0, 80);
        for (item, top, there) in [(5, 0.0, 0.0), (17, 0.0, 200.0), (17, 450.0, 400.0), (17, 300.0, 300.0)] {
            assert_eq!(grid.top_to_show(item, top, 300.0), there, "{item} from {top}");
        }
        // One that is higher than the view begins at its top.
        assert_eq!(even(1, 500.0, 9).top_to_show(2, 0.0, 300.0), 1000.0);
        assert_eq!(grid.top_to_show(80, 120.0, 300.0), 120.0, "there is none");
        for tiling in [grid, wall(900.0, 60)] {
            let end = |items: Items| items.iter().next_back();
            let (rows, last_of_all) = (tiling.rows(), end(tiling.items_in(0..usize::MAX)));
            assert_eq!(end(tiling.items_in(rows.saturating_sub(1)..rows + 3)), last_of_all);
            assert_eq!(tiling.first_at(0.0), 0);
            let last = tiling.first_at(tiling.height() - 2.0);
            assert_eq!(tiling.items_in(rows - 1..rows).iter().next(), Some(last));
        }
    }

    #[test]
    fn a_picture_is_asked_for_as_large_as_it_is_drawn() {
        assert_eq!(even(4, 100.0, 80).square(3, 64.0), 64.0);
        let photos = wall(1000.0, 60);
        let cell = photos.cell(1).expect("a cell");
        assert!(photos.square(1, 64.0) * 1.11 >= cell.width.max(cell.height) - 4.0);
        assert_eq!(photos.square(60, 64.0), 64.0);
    }

    #[test]
    fn tiles_are_laid_as_before_until_they_change_their_places() {
        assert!(
            even(4, 100.0, 10).is_laid_as(&even(4, 100.0, 11)),
            "one more moves none"
        );
        assert!(!even(4, 100.0, 10).is_laid_as(&even(5, 100.0, 10)));
        let photos = wall(900.0, 50);
        assert!(photos.is_laid_as(&photos.clone()) && !photos.is_laid_as(&wall(900.0, 50)));
        assert!(!photos.is_laid_as(&even(4, 100.0, 50)));
    }
}
