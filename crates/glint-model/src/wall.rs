//! The Photos view's arithmetic, kept free of the app as the grid's is ([`grid`](crate::grid)): pictures of any shape side
//! by side in rows that go from one edge of the view to the other, each row just as high as makes its pictures fill it.
//! None is cropped, and nothing is left empty beside one.
//!
//! The items are laid out a chunk at a time, each chunk by itself. What shape a picture has can become known after it was
//! laid out: its chunk alone is then laid out again, and all that is after it only moves up or down.

use crate::grid::{GridRoom, LARGEST_THUMB, Move, Point, TileSize};
use crate::num::{nearest_f32, nearest_f64, saturating_u16, saturating_usize};
use std::ops::Range;
use std::sync::Arc;

/// The shape of a tile: how wide it is for a height of one, in thousandths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shape(u16);

impl Shape {
    /// That of what isn't known by a picture of its own: a folder, a file with an icon.
    pub const SQUARE: Shape = Shape(1000);
    /// What a photo is taken for while its shape isn't known.
    pub const USUAL: Shape = Shape(1500);
    /// The narrowest and the widest. A picture beyond stands whole in a tile of the nearest.
    const BOUNDS: (f32, f32) = (0.4, 6.0);

    /// That of a picture `width` by `height`; None for one that has no size.
    #[must_use]
    pub fn of(width: f32, height: f32) -> Option<Shape> {
        let across = width / height;
        (width > 0.0 && height > 0.0 && across.is_finite()).then(|| {
            Shape(saturating_u16(
                (across.clamp(Self::BOUNDS.0, Self::BOUNDS.1) * 1000.0).round(),
            ))
        })
    }

    /// Whether the two differ by no more than the size of a small thumbnail is off by.
    #[must_use]
    pub fn is_near(self, other: Shape) -> bool {
        let (one, two) = (f32::from(self.0), f32::from(other.0));
        (one - two).abs() <= one.max(two) * 0.03
    }
}

/// How wide `shapes` are side by side, for a height of one.
fn across(shapes: &[Shape]) -> f32 {
    let thousandths: u32 = shapes.iter().map(|shape| u32::from(shape.0)).sum();
    nearest_f32(thousandths) / 1000.0
}

/// The room there is for a wall, and how large its pictures are to be, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WallRoom {
    /// How wide a row is.
    width: f32,
    /// How high pictures are to be. A row comes as near to it as what is in it lets it.
    height: f32,
    /// The highest that they can be.
    most: f32,
    /// What is between two pictures, half of it at the side of each.
    gap: f32,
    /// The screen's pixels to one of these.
    scale: f32,
}

/// How much higher than a grid's thumbnail of the same size a picture is: side by side, pictures need no margins, and one
/// that is upright is no smaller than the others.
const HIGHER: f32 = 1.5;

/// More than any other row is off: one that leaves something empty beside it.
const EMPTY: f32 = 100.0;

/// How many rows are laid out at a time, and how many items at the least.
const CHUNK_ROWS: usize = 6;
const CHUNK_ITEMS: usize = 24;

impl GridRoom {
    /// This room for pictures in their own shapes, of `size`.
    #[must_use]
    pub fn wall(&self, size: TileSize) -> WallRoom {
        // Half of it is a whole number of the screen's pixels.
        let gap = 2.0 * (self.rem * 0.125 * self.scale).round().max(1.0) / self.scale;
        let in_view = self.height.map_or(f32::MAX, |height| height - gap);
        // No larger than there are thumbnails for: the long side of a usual photo is as long as the largest.
        let sharp = nearest_f32(LARGEST_THUMB) / self.scale / across(&[Shape::USUAL]);
        let most = in_view.min(sharp).max(self.rem * 2.0);
        WallRoom {
            width: (self.width - 2.0 * self.pad()).max(0.0),
            height: (self.rem * size.rem() * HIGHER).min(most),
            most,
            gap,
            scale: self.scale,
        }
    }
}

impl WallRoom {
    /// What is between a picture and the edge of its cell ([`Cell`]).
    #[must_use]
    pub fn inset(&self) -> f32 {
        self.gap / 2.0
    }

    /// How high the rows are to be, with what is between two of them.
    #[must_use]
    pub fn row_height(&self) -> f32 {
        self.height + self.gap
    }

    /// The square to ask for the thumbnail of the picture in `cell` at. There are few of them, so that a picture mostly keeps
    /// the one it has when its row gets another height, and none is so small that one would see it.
    #[must_use]
    pub fn square(&self, cell: &Cell) -> f32 {
        /// How much larger than its thumbnail a picture is drawn at the most.
        const GROWN: f32 = 1.1;
        let long = cell.width.max(cell.height) - self.gap;
        let steps = [1.0, 1.5, 2.25, 3.375, 5.0625].map(|times| times * self.height);
        let fits = steps.into_iter().find(|square| square * GROWN >= long);
        fits.unwrap_or(long).min(nearest_f32(LARGEST_THUMB) / self.scale)
    }

    /// The square that most photos have, which lie on their long side.
    #[must_use]
    pub fn usual_square(&self) -> f32 {
        let long = self.height * across(&[Shape::USUAL]);
        long.min(nearest_f32(LARGEST_THUMB) / self.scale)
    }

    /// How high the pictures of a row are that fill it: `count` of them, `across` wide in all for a height of one.
    fn filled(&self, count: usize, across: f32) -> f32 {
        ((self.width - nearest_f32(count) * self.gap) / across).max(1.0)
    }

    /// How far off a row of pictures `height` high is. What a wall is broken into rows by: the less in all, the better.
    fn off(&self, height: f32) -> f32 {
        if height > self.most {
            return EMPTY + height / self.most;
        }
        let times = if height > self.height {
            height / self.height
        } else {
            self.height / height
        };
        (times - 1.0).powi(2)
    }

    /// How many pictures of `shape` go to a row, and how high they are in it.
    fn in_a_row(&self, shape: Shape) -> (usize, f32) {
        let one = across(&[shape]);
        let filled = |count: usize| self.filled(count, nearest_f32(count) * one);
        let count = saturating_usize((self.width / (self.height * one + self.gap)).floor()).max(1);
        let count = if self.off(filled(count + 1)) < self.off(filled(count)) {
            count + 1
        } else {
            count
        };
        (count, filled(count).min(self.most))
    }

    /// Whether usual photos look the same in this room as in `other`.
    pub(crate) fn looks_like(&self, other: &WallRoom) -> bool {
        (self.in_a_row(Shape::USUAL).1 - other.in_a_row(Shape::USUAL).1).abs() < 1.0
    }

    /// `length` as the nearest whole number of the screen's pixels.
    fn on_screen(&self, length: f32) -> f32 {
        (length * self.scale).round() / self.scale
    }
}

/// A row within its chunk.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// Its first item and the one after its last, counted from the chunk's first.
    first: usize,
    end: usize,
    /// How far below the chunk's top it begins.
    top: f64,
    /// How high its pictures are to fill it, and as they are drawn: a whole number of the screen's pixels.
    filled: f32,
    height: f32,
}

/// A chunk of items as it is laid out, wherever it is.
#[derive(Debug)]
struct Laid {
    shapes: Vec<Shape>,
    /// What the items after them are, mostly ([`Wall::add`]).
    usual: Shape,
    /// Nothing is laid out after it: its last row can be short.
    open: bool,
    rows: Vec<Row>,
    height: f64,
}

impl Laid {
    fn of(shapes: &[Shape], usual: Shape, open: bool, room: &WallRoom) -> Laid {
        let (mut first, mut top) = (0, 0.0);
        let mut above = room.in_a_row(usual).1;
        let mut rows = Vec::new();
        for end in ends(shapes, open, room) {
            let mut filled = room.filled(end - first, across(&shapes[first..end])).min(room.most);
            // What is left over isn't made larger than the row above it only to fill the last one.
            if open && end == shapes.len() {
                filled = filled.min(above);
            }
            // Down to a whole one, so that no picture is higher than the view.
            let height = ((filled * room.scale + 0.01).floor().max(1.0)) / room.scale;
            rows.push(Row {
                first,
                end,
                top,
                filled,
                height,
            });
            top += nearest_f64(height + room.gap);
            (first, above) = (end, filled);
        }
        Laid {
            shapes: shapes.to_vec(),
            usual,
            open,
            rows,
            height: top,
        }
    }

    /// How far along its row the item `at` begins; for the one after the row's last, where the row ends.
    fn along(&self, row: &Row, at: usize, room: &WallRoom) -> f32 {
        let before = across(&self.shapes[row.first..at]);
        room.on_screen(row.filled * before + nearest_f32(at - row.first) * room.gap)
    }
}

/// Where each row of `shapes` ends, for the rows to be the least off in all. The last one is `open` where nothing comes
/// after it: it can be short.
fn ends(shapes: &[Shape], open: bool, room: &WallRoom) -> Vec<usize> {
    let count = shapes.len();
    // How far off the rows before an item are at the least, and where the last of them begins.
    let mut least = vec![f32::INFINITY; count + 1];
    let mut begins = vec![0; count + 1];
    least[0] = 0.0;
    for first in 0..count {
        for end in first + 1..=count {
            let height = room.filled(end - first, across(&shapes[first..end]));
            let short = open && end == count && height > room.height;
            let off = least[first] + if short { 0.0 } else { room.off(height) };
            if off < least[end] {
                (least[end], begins[end]) = (off, first);
            }
            // With one more it would only be flatter still.
            if height < room.height / 2.0 {
                break;
            }
        }
    }
    let mut ends: Vec<usize> = std::iter::successors((count > 0).then_some(count), |end| {
        (begins[*end] > 0).then_some(begins[*end])
    })
    .collect();
    ends.reverse();
    ends
}

/// A chunk where it is.
#[derive(Clone, Debug)]
struct Chunk {
    /// Its first item, its first row, and how far down the wall it begins.
    first: usize,
    row: usize,
    top: f64,
    laid: Arc<Laid>,
}

/// Items of any shape, laid out.
#[derive(Clone, Debug, Default)]
pub struct Wall {
    room: WallRoom,
    chunks: Vec<Chunk>,
    items: usize,
    rows: usize,
    height: f64,
}

/// A row of a [`Wall`].
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Which one it is.
    pub number: usize,
    /// What is in it.
    pub items: Range<usize>,
    /// How far down it begins.
    pub top: f64,
    /// How high it is, with what is between it and the next.
    pub height: f32,
}

/// Where an item is: its picture, with half of what is between it and the next at every side ([`WallRoom::inset`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// How far it begins from the edge where the rows begin, the right one in Arabic.
    pub along: f32,
    /// How far down it begins.
    pub top: f64,
    /// How wide it is.
    pub width: f32,
    /// How high it is.
    pub height: f32,
}

impl Wall {
    /// `shapes` in `room`, with a new row at each of `breaks`, which are in order. What `before` has the same is taken from
    /// it.
    #[must_use]
    pub fn of(shapes: &[Shape], breaks: &[usize], room: WallRoom, before: Option<&Wall>) -> Wall {
        let before = before.filter(|before| before.room == room);
        let mut wall = Wall {
            room,
            ..Wall::default()
        };
        let (mut rest, mut from) = (shapes, 0);
        for &at in breaks {
            let (run, after) = rest.split_at(at.saturating_sub(from).min(rest.len()));
            wall.add(run, before);
            (rest, from) = (after, from + run.len());
        }
        wall.add(rest, before);
        wall
    }

    /// Lays `run` out under what there is, from a new row on.
    fn add(&mut self, run: &[Shape], before: Option<&Wall>) {
        let Some(first) = run.first().copied() else { return };
        // Items that are all alike stand under one another: a chunk is a whole number of their rows.
        let usual = if run.iter().all(|shape| *shape == first) {
            first
        } else {
            Shape::USUAL
        };
        let in_a_row = self.room.in_a_row(usual).0;
        let size = in_a_row * CHUNK_ROWS.max(CHUNK_ITEMS.div_ceil(in_a_row));
        let last = run.len().div_ceil(size) - 1;
        for (nth, shapes) in run.chunks(size).enumerate() {
            let open = nth == last;
            let same = |laid: &&Arc<Laid>| laid.open == open && laid.usual == usual && laid.shapes == shapes;
            let laid = before
                .and_then(|before| before.chunk_of(self.items))
                .filter(|chunk| chunk.first == self.items)
                .map(|chunk| &chunk.laid)
                .filter(same)
                .or_else(|| self.chunks.last().map(|chunk| &chunk.laid).filter(same))
                .cloned()
                .unwrap_or_else(|| Arc::new(Laid::of(shapes, usual, open, &self.room)));
            let (rows, height) = (laid.rows.len(), laid.height);
            self.chunks.push(Chunk {
                first: self.items,
                row: self.rows,
                top: self.height,
                laid,
            });
            self.items += shapes.len();
            self.rows += rows;
            self.height += height;
        }
    }

    /// What it is laid out in.
    #[must_use]
    pub fn room(&self) -> &WallRoom {
        &self.room
    }

    /// How many items it has.
    #[must_use]
    pub fn count(&self) -> usize {
        self.items
    }

    /// How many rows it has.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// How high it is in all.
    #[must_use]
    pub fn height(&self) -> f32 {
        nearest_f32(self.height)
    }

    /// The chunk that `item` is in.
    fn chunk_of(&self, item: usize) -> Option<&Chunk> {
        let after = self.chunks.partition_point(|chunk| chunk.first <= item);
        self.chunks.get(after.checked_sub(1)?).filter(|_| item < self.items)
    }

    /// The items that are laid out with the ones in `items`: when the shape of one becomes known, they all move.
    #[must_use]
    pub fn laid_with(&self, items: Range<usize>) -> Range<usize> {
        let (Some(first), Some(last)) = (
            self.chunk_of(items.start),
            items.end.checked_sub(1).and_then(|last| self.chunk_of(last)),
        ) else {
            return items;
        };
        first.first..last.first + last.laid.shapes.len()
    }

    /// The row `number`.
    #[must_use]
    pub fn line(&self, number: usize) -> Option<Line> {
        let after = self.chunks.partition_point(|chunk| chunk.row <= number);
        let chunk = self.chunks.get(after.checked_sub(1)?)?;
        self.line_in(chunk, number - chunk.row)
    }

    fn line_in(&self, chunk: &Chunk, number: usize) -> Option<Line> {
        let row = chunk.laid.rows.get(number)?;
        Some(Line {
            number: chunk.row + number,
            items: chunk.first + row.first..chunk.first + row.end,
            top: chunk.top + row.top,
            height: row.height + self.room.gap,
        })
    }

    /// The row that `item` is in.
    #[must_use]
    pub fn line_of(&self, item: usize) -> Option<Line> {
        let chunk = self.chunk_of(item)?;
        let after = chunk.laid.rows.partition_point(|row| chunk.first + row.first <= item);
        self.line_in(chunk, after.checked_sub(1)?)
    }

    /// The row at `y`, how far down the wall. The first above it, the last below it.
    fn line_at(&self, y: f64) -> Option<Line> {
        let after = self.chunks.partition_point(|chunk| chunk.top <= y);
        let chunk = self.chunks.get(after.saturating_sub(1))?;
        let after = chunk.laid.rows.partition_point(|row| chunk.top + row.top <= y);
        self.line_in(chunk, after.saturating_sub(1))
    }

    /// The rows in a view that is `view` high and scrolled to `top`.
    #[must_use]
    pub fn lines_in(&self, top: f32, view: f32) -> Range<usize> {
        let (top, bottom) = (nearest_f64(top), nearest_f64(top) + nearest_f64(view));
        let Some(first) = self.line_at(top).filter(|_| view > 0.0) else {
            return 0..0;
        };
        let last = self.line_at(bottom).map_or(first.number, |last| {
            // One that begins where the view ends isn't in it.
            if last.top >= bottom && last.number > first.number {
                last.number - 1
            } else {
                last.number
            }
        });
        first.number..last + 1
    }

    /// The items in the rows `lines`.
    #[must_use]
    pub fn items_in(&self, lines: Range<usize>) -> Range<usize> {
        let (first, last) = (self.line(lines.start), lines.end.checked_sub(1));
        match (first, last.and_then(|last| self.line(last))) {
            (Some(first), Some(last)) if !lines.is_empty() => first.items.start..last.items.end,
            _ => 0..0,
        }
    }

    /// Where `item` is.
    #[must_use]
    pub fn cell(&self, item: usize) -> Option<Cell> {
        let chunk = self.chunk_of(item)?;
        let at = item - chunk.first;
        let row = chunk.laid.rows.iter().find(|row| at < row.end)?;
        let along = chunk.laid.along(row, at, &self.room);
        Some(Cell {
            along,
            top: chunk.top + row.top,
            width: chunk.laid.along(row, at + 1, &self.room) - along,
            height: row.height + self.room.gap,
        })
    }

    /// The item at a point: how far along the rows, and how far down.
    #[must_use]
    pub fn at(&self, point: Point) -> Option<usize> {
        if point.x < 0.0 || point.y < 0.0 || nearest_f64(point.y) >= self.height {
            return None;
        }
        let line = self.line_at(nearest_f64(point.y))?;
        let (item, cell) = self.nearest(&line, point.x)?;
        (point.x < cell.along + cell.width).then_some(item)
    }

    /// The item of `line` that is `along` it, or else its last.
    fn nearest(&self, line: &Line, along: f32) -> Option<(usize, Cell)> {
        let cell = |item: usize| self.cell(item).map(|cell| (item, cell));
        let reaches = |(_, cell): &(usize, Cell)| along < cell.along + cell.width;
        let mut items = line.items.clone().filter_map(cell);
        items.find(reaches).or_else(|| cell(line.items.end.checked_sub(1)?))
    }

    /// The items that a rectangle with its corners at `a` and `b` touches, in order.
    #[must_use]
    pub fn hits(&self, a: Point, b: Point) -> Vec<usize> {
        let (left, right) = (a.x.min(b.x), a.x.max(b.x));
        let (top, bottom) = (a.y.min(b.y).max(0.0), a.y.max(b.y));
        // Below the last row there is nothing.
        if bottom < 0.0 || nearest_f64(top) >= self.height {
            return Vec::new();
        }
        self.lines_in(top, (bottom - top).max(0.01))
            .filter_map(|number| self.line(number))
            .flat_map(|line| line.items)
            .filter(|item| {
                self.cell(*item)
                    .is_some_and(|cell| cell.along <= right && left < cell.along + cell.width)
            })
            .collect()
    }

    /// Where `step` moves the cursor from item `at` in a view `view` high, and how far along the rows it stays while it goes
    /// on up or down: `along`, or the middle of what it leaves. None when there are no items.
    #[must_use]
    pub fn step(&self, step: Move, at: Option<usize>, view: f32, along: Option<f32>) -> Option<(usize, Option<f32>)> {
        let last = self.items.checked_sub(1)?;
        let Some((at, from)) = at.and_then(|at| Some((at, self.line_of(at)?))) else {
            // With nothing focused, a step lands on the first item, and a page down on the last one in view.
            let to = match step {
                Move::End => last,
                Move::PageDown => self.page_from(&self.line(0)?, view).items.end - 1,
                _ => 0,
            };
            return Some((to, None));
        };
        let line = match step {
            Move::Home => return Some((0, None)),
            Move::End => return Some((last, None)),
            Move::Next => return Some(((at + 1).min(last), None)),
            Move::Previous => return Some((at.saturating_sub(1), None)),
            Move::Up => from.number.checked_sub(1).and_then(|above| self.line(above)),
            Move::Down => self.line(from.number + 1),
            Move::PageUp if from.number == 0 => return Some((0, None)),
            Move::PageDown if from.items.end > last => return Some((last, None)),
            Move::PageUp => {
                // The furthest up from which a page down comes back here.
                let bottom = from.top + nearest_f64(from.height);
                let top = (bottom - nearest_f64(view)).max(0.0);
                let first = self.line_at(top)?;
                let whole = first.top >= top || first.number + 1 >= from.number;
                let number = if whole { first.number } else { first.number + 1 };
                self.line(number.min(from.number - 1))
            }
            Move::PageDown => Some(self.page_from(&from, view)),
        };
        let cell = self.cell(at)?;
        let along = along.unwrap_or(cell.along + cell.width / 2.0);
        let to = line
            .and_then(|line| self.nearest(&line, along))
            .map_or(at, |(to, _)| to);
        Some((to, Some(along)))
    }

    /// The last row that is whole in a view `view` high with `from` at its top; the next one where none is.
    fn page_from(&self, from: &Line, view: f32) -> Line {
        let bottom = from.top + nearest_f64(view);
        let mut to = from.clone();
        while let Some(next) = self.line(to.number + 1) {
            let fits = next.top + nearest_f64(next.height) <= bottom;
            if !fits && to.number > from.number {
                break;
            }
            to = next;
            if !fits {
                break;
            }
        }
        to
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::TILE_SIZES;

    /// A pane `width` wide and 800 high, at 16 px text on a screen of `scale`.
    fn room(width: f32, scale: f32) -> GridRoom {
        GridRoom {
            width,
            height: Some(800.0),
            rem: 16.0,
            scale,
            names: false,
            photos: true,
        }
    }

    /// `count` photos as they come: most lie, some stand, a few are square or very wide.
    fn photos(count: usize) -> Vec<Shape> {
        let sizes = [
            (3, 2),
            (3, 2),
            (4, 3),
            (2, 3),
            (16, 9),
            (1, 1),
            (9, 16),
            (3, 2),
            (3, 1),
            (3, 4),
        ];
        let mut at = 7usize;
        let next = std::iter::repeat_with(|| {
            at = at * 31 % 1009;
            let (width, height) = sizes[at % sizes.len()];
            Shape::of(nearest_f32(width), nearest_f32(height)).expect("a size")
        });
        next.take(count).collect()
    }

    fn lines(wall: &Wall) -> Vec<Line> {
        (0..wall.rows()).filter_map(|number| wall.line(number)).collect()
    }

    fn off_by(a: f32, b: f32, most: f32) -> bool {
        (a - b).abs() <= most
    }

    #[test]
    fn every_row_is_filled_and_no_picture_loses_its_shape() {
        for scale in [1.0, 1.25, 2.0] {
            for width in [420.0, 900.0, 1600.0, 2560.0] {
                for spec in TILE_SIZES {
                    let (shapes, room) = (photos(500), room(width, scale).wall(spec.size));
                    let wall = Wall::of(&shapes, &[], room, None);
                    let lines = lines(&wall);
                    let mut next = (0, 0.0);
                    for line in &lines {
                        assert_eq!((line.items.start, line.top), next, "the rows follow one another");
                        next = (line.items.end, line.top + nearest_f64(line.height));
                        let cells: Vec<Cell> = line.items.clone().filter_map(|item| wall.cell(item)).collect();
                        for (item, cell) in line.items.clone().zip(&cells) {
                            let (wide, high) = (cell.width - room.gap, cell.height - room.gap);
                            let meant = across(&shapes[item..=item]) * high;
                            // A pixel of the screen at either edge, and one that its height was rounded by.
                            assert!(
                                off_by(wide, meant, (1.0 + across(&shapes[item..=item])) / scale),
                                "{wide} {meant}"
                            );
                            assert!(high <= room.most + 0.01, "{high} in {room:?}");
                        }
                        let end = cells.last().map_or(0.0, |cell| cell.along + cell.width);
                        // The last one can be short, and one that is as high as the view lets it be.
                        let short = line.items.end == shapes.len() || line.height - room.gap > room.most - 1.0;
                        assert!(short || off_by(end, room.width, 1.0 / scale), "{end} of {}", room.width);
                    }
                    assert_eq!(next.0, shapes.len());
                    assert!((next.1 - nearest_f64(wall.height())).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn rows_come_near_to_the_height_wanted() {
        for width in [900.0, 1600.0, 2560.0] {
            let room = room(width, 1.0).wall(TileSize::Medium);
            let wall = Wall::of(&photos(600), &[], room, None);
            let lines = lines(&wall);
            let times = |line: &Line| (line.height - room.gap) / room.height;
            assert!(lines.iter().all(|line| (0.6..1.7).contains(&times(line))), "{lines:?}");
            let mean = lines.iter().map(times).sum::<f32>() / nearest_f32(lines.len());
            assert!((0.9..1.1).contains(&mean), "{mean}");
        }
    }

    #[test]
    fn a_shape_that_becomes_known_lays_out_its_own_chunk_alone() {
        let room = room(1200.0, 1.0).wall(TileSize::Medium);
        let mut shapes = vec![Shape::USUAL; 400];
        let before = Wall::of(&shapes, &[], room, None);
        // While nothing is known they are as even as a grid's tiles.
        let (cols, _) = room.in_a_row(Shape::USUAL);
        assert!(lines(&before).iter().all(|line| line.items.len() == cols));
        shapes[100] = Shape::of(2.0, 3.0).expect("a size");
        let now = Wall::of(&shapes, &[], room, Some(&before));
        let chunk = now.laid_with(100..101);
        assert!(chunk.contains(&100) && chunk.len() < 60, "{chunk:?}");
        let down = nearest_f64(now.height()) - nearest_f64(before.height());
        for item in (0..shapes.len()).filter(|item| !chunk.contains(item)) {
            let (was, is) = (before.cell(item).expect("a cell"), now.cell(item).expect("a cell"));
            let moves = if item < chunk.start { 0.0 } else { down };
            assert_eq!((is.along, is.width, is.height), (was.along, was.width, was.height));
            assert!((is.top - was.top - moves).abs() < 0.01);
        }
    }

    #[test]
    fn folders_stand_as_in_a_grid_and_files_begin_a_row_of_their_own() {
        let mut shapes = vec![Shape::SQUARE; 45];
        shapes.extend(photos(30));
        let wall = Wall::of(&shapes, &[45], room(1200.0, 1.0).wall(TileSize::Medium), None);
        let lines = lines(&wall);
        let folders: Vec<&Line> = lines.iter().filter(|line| line.items.start < 45).collect();
        assert!(
            folders
                .iter()
                .all(|line| line.height.to_bits() == lines[0].height.to_bits())
        );
        let (last, full) = folders.split_last().expect("rows of folders");
        assert!(full.iter().all(|line| line.items.len() == lines[0].items.len()));
        assert_eq!(last.items.end, 45, "no photo stands beside a folder");
        assert!(last.items.len() < lines[0].items.len());
    }

    #[test]
    fn an_item_is_found_where_it_is_and_nothing_where_there_is_none() {
        let wall = Wall::of(&photos(100), &[], room(1000.0, 1.25).wall(TileSize::Large), None);
        let middle = |cell: Cell| Point {
            x: cell.along + cell.width / 2.0,
            y: nearest_f32(cell.top) + cell.height / 2.0,
        };
        for item in 0..100 {
            let at = middle(wall.cell(item).expect("a cell"));
            assert_eq!(wall.at(at), Some(item));
            assert_eq!(wall.hits(at, at), [item]);
        }
        assert_eq!(wall.at(Point { x: -1.0, y: 5.0 }), None);
        assert_eq!(wall.at(Point { x: 5000.0, y: 5.0 }), None);
        let below = Point {
            x: 5.0,
            y: wall.height() + 1.0,
        };
        assert_eq!((wall.at(below), wall.hits(below, below)), (None, Vec::new()));
        // From the middle of one row to the middle of the next: what is between them in both, in order.
        let (first, second) = (wall.line(0).expect("a row"), wall.line(1).expect("a row"));
        let from = middle(wall.cell(first.items.start).expect("a cell"));
        let to = middle(wall.cell(second.items.end - 1).expect("a cell"));
        let all: Vec<usize> = (first.items.start..second.items.end).collect();
        assert_eq!(wall.hits(from, to), all);
        assert_eq!(wall.hits(to, from), all);
    }

    #[test]
    fn up_and_down_keep_to_one_line_and_pages_to_the_view() {
        let wall = Wall::of(&photos(300), &[], room(1200.0, 1.0).wall(TileSize::Medium), None);
        let start = wall.line(3).expect("a row").items.start + 1;
        // Down five rows and up again is where it began, whatever stands between.
        let (mut at, mut along) = (start, None);
        for step in [Move::Down; 5].into_iter().chain([Move::Up; 5]) {
            let row = wall.line_of(at).expect("a row").number;
            (at, along) = wall.step(step, Some(at), 600.0, along).expect("a step");
            let to = wall.line_of(at).expect("a row").number;
            assert_eq!(to, if step == Move::Down { row + 1 } else { row - 1 });
        }
        assert_eq!(at, start);
        let go = |step, at| wall.step(step, at, 600.0, None).map(|(to, _)| to);
        assert_eq!(go(Move::Next, Some(299)), Some(299));
        assert_eq!(go(Move::Previous, Some(0)), Some(0));
        assert_eq!((go(Move::Up, Some(0)), go(Move::Down, Some(299))), (Some(0), Some(299)));
        assert_eq!((go(Move::Home, Some(50)), go(Move::End, None)), (Some(0), Some(299)));
        assert_eq!((go(Move::Down, None), go(Move::PageUp, Some(2))), (Some(0), Some(0)));
        assert_eq!(go(Move::PageDown, Some(299)), Some(299));
        // A page down leaves the row it began in at the top, and the one it comes to whole in view.
        let from = wall.line_of(start).expect("a row");
        let to = wall
            .line_of(go(Move::PageDown, Some(start)).expect("a page"))
            .expect("a row");
        assert!(to.top + nearest_f64(to.height) <= from.top + 600.0 && to.number > from.number + 1);
        let back = wall
            .line_of(go(Move::PageUp, Some(to.items.start)).expect("a page"))
            .expect("a row");
        assert_eq!(back.number, from.number);
        assert_eq!(Wall::default().step(Move::Next, None, 600.0, None), None);
    }

    #[test]
    fn pictures_are_asked_for_at_few_sizes_and_none_too_small() {
        for scale in [1.0, 1.5] {
            let room = room(1600.0, scale).wall(TileSize::Medium);
            let wall = Wall::of(&photos(600), &[], room, None);
            let largest = nearest_f32(LARGEST_THUMB) / scale;
            let mut squares = Vec::new();
            for cell in (0..600).filter_map(|item| wall.cell(item)) {
                let (long, square) = (cell.width.max(cell.height) - room.gap, room.square(&cell));
                assert!(square * 1.11 >= long.min(largest), "{square} for {long}");
                squares.push(square.to_bits());
            }
            squares.sort_unstable();
            squares.dedup();
            assert!(squares.len() <= 4, "{squares:?}");
            assert!(squares.contains(&room.usual_square().to_bits()));
        }
    }

    #[test]
    fn a_zoom_steps_over_the_sizes_that_look_the_same() {
        // One usual photo to a row in either of the largest, as high as the view lets it.
        let narrow = room(700.0, 1.0);
        assert_eq!(narrow.zoom(TileSize::Medium, 1), TileSize::Large);
        let largest = narrow.zoom(TileSize::Small, 99);
        assert_eq!(narrow.zoom(largest, 1), largest);
        for spec in TILE_SIZES {
            let next = narrow.zoom(spec.size, 1);
            assert!(next == spec.size || !narrow.wall(next).looks_like(&narrow.wall(spec.size)));
        }
    }
}
