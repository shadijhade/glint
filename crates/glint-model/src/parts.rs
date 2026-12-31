//! Tiles in groups: a title over the tiles of each group, which begin a row of their own under it, and nothing but the title
//! of a group that is folded. The tiles are laid out as they are without groups ([`Tiling`]), a group at a time.
//!
//! A title counts as a row, so that a view can say which rows it shows. In a folded group no item has a tile, and its title
//! stands for all of them: the keyboard stops on it as on a tile, at the group's first item.

use crate::grid::{Move, Point};
use crate::groups::GroupHeader;
use crate::num::{nearest_f32, nearest_f64};
use crate::tiling::{Items, Tiling};
use crate::wall::Cell;
use std::ops::Range;

/// The tiles of a view that shows groups.
#[derive(Clone, Debug)]
pub struct Parts {
    /// How the tiles are laid out: even ones, or a wall with all the items in it, where each group begins a row.
    tiles: Tiling,
    /// How high a title is.
    title: f32,
    groups: Vec<Part>,
}

/// A group: its title, and its tiles under it.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    /// Its items.
    first: usize,
    count: usize,
    folded: bool,
    /// The row that its title is, and how many rows of tiles follow, none when it is folded.
    line: usize,
    rows: usize,
    /// How far down its title begins, and how high its tiles are in all.
    top: f64,
    height: f64,
    /// Where its tiles begin in the wall: which row there, and how far down.
    in_wall: (usize, f64),
}

impl Part {
    fn items(&self) -> Range<usize> {
        self.first..self.first + self.count
    }

    /// The rows that it has, its title among them.
    fn lines(&self) -> Range<usize> {
        self.line..self.line + 1 + self.rows
    }

    /// The last item that the keyboard goes to in it.
    fn last_stop(&self) -> usize {
        if self.folded {
            self.first
        } else {
            self.first + self.count.saturating_sub(1)
        }
    }
}

impl Parts {
    /// `tiles` in the groups that `headers` head, one after another, under titles that are `title` high. A wall has to
    /// begin a row at each of them.
    #[must_use]
    pub fn of(tiles: Tiling, headers: &[GroupHeader], title: f32) -> Parts {
        let (mut line, mut top) = (0, 0.0);
        let mut parts = Vec::with_capacity(headers.len());
        for header in headers {
            let (in_wall, rows, height) = match &tiles {
                _ if header.folded || header.count == 0 => ((0, 0.0), 0, 0.0),
                Tiling::Wall(wall) => wall
                    .line_of(header.first)
                    .zip(wall.line_of(header.first + header.count - 1))
                    .map_or(((0, 0.0), 0, 0.0), |(from, to)| {
                        let height = to.top + nearest_f64(to.height) - from.top;
                        ((from.number, from.top), to.number + 1 - from.number, height)
                    }),
                tiles => {
                    let rows = tiles.counting(header.count).rows();
                    ((0, 0.0), rows, nearest_f64(rows) * nearest_f64(tiles.row_height()))
                }
            };
            parts.push(Part {
                first: header.first,
                count: header.count,
                folded: header.folded,
                line,
                rows,
                top,
                height,
                in_wall,
            });
            line += 1 + rows;
            top += nearest_f64(title) + height;
        }
        Parts {
            tiles,
            title,
            groups: parts,
        }
    }

    /// How the tiles are laid out in their groups.
    #[must_use]
    pub fn tiles(&self) -> &Tiling {
        &self.tiles
    }

    /// Whether every tile and title is where it is in `other`.
    #[must_use]
    pub fn is_laid_as(&self, other: &Parts) -> bool {
        self.title.to_bits() == other.title.to_bits()
            && self.groups == other.groups
            && self.tiles.is_laid_as(&other.tiles)
    }

    /// How many items there are, those of folded groups too.
    #[must_use]
    pub fn count(&self) -> usize {
        self.groups.last().map_or(0, |part| part.items().end)
    }

    /// How many rows there are, with the titles.
    #[must_use]
    pub fn rows(&self) -> usize {
        self.groups.last().map_or(0, |part| part.lines().end)
    }

    fn tall(&self) -> f64 {
        self.groups
            .last()
            .map_or(0.0, |part| part.top + nearest_f64(self.title) + part.height)
    }

    /// How high they are in all.
    #[must_use]
    pub fn height(&self) -> f32 {
        nearest_f32(self.tall())
    }

    /// The group that `item` is in.
    fn part_of(&self, item: usize) -> Option<&Part> {
        let after = self.groups.partition_point(|part| part.first <= item);
        self.groups
            .get(after.checked_sub(1)?)
            .filter(|part| part.items().contains(&item))
    }

    /// The group that the row `line` is in.
    fn part_at_line(&self, line: usize) -> Option<&Part> {
        let after = self.groups.partition_point(|part| part.line <= line);
        self.groups
            .get(after.checked_sub(1)?)
            .filter(|part| part.lines().contains(&line))
    }

    /// The tiles of `part` as they are laid out by themselves, and what they are off by there: in items, in rows and in
    /// how far down.
    fn inside(&self, part: &Part) -> (Tiling, usize, usize, f64) {
        match &self.tiles {
            Tiling::Wall(_) => (self.tiles.clone(), 0, part.in_wall.0, part.in_wall.1),
            even => (even.counting(part.count), part.first, 0, 0.0),
        }
    }

    /// How far down the tiles of `part` begin.
    fn tiles_top(&self, part: &Part) -> f64 {
        part.top + nearest_f64(self.title)
    }

    /// How far down the row `line` begins, and how high it is.
    fn line_box(&self, line: usize) -> Option<(f64, f64)> {
        let part = self.part_at_line(line)?;
        let title = (part.top, nearest_f64(self.title));
        let Some(row) = (line - part.line).checked_sub(1) else {
            return Some(title);
        };
        let (tiles, _, lines, top) = self.inside(part);
        let (from, height) = match &tiles {
            Tiling::Wall(wall) => wall.line(lines + row).map(|line| (line.top, line.height))?,
            even => (nearest_f64(row) * nearest_f64(even.row_height()), even.row_height()),
        };
        Some((from - top + self.tiles_top(part), nearest_f64(height)))
    }

    /// The row at `y`: the first above them, the last below them.
    fn line_at(&self, y: f64) -> usize {
        let after = self.groups.partition_point(|part| part.top <= y);
        let Some(part) = self.groups.get(after.saturating_sub(1)) else {
            return 0;
        };
        let down = y - self.tiles_top(part);
        if down < 0.0 || part.rows == 0 {
            return part.line;
        }
        let (tiles, _, lines, top) = self.inside(part);
        // By hand for even ones: `lines_in` would round what is a row's edge to the row before it.
        let row = tiles.lines_in(nearest_f32(down + top), 0.01).start.max(lines) - lines;
        let line = part.line + 1 + row.min(part.rows - 1);
        // How far down it is can be less exact in the wall than here.
        match self.line_box(line + 1) {
            Some((next, _)) if next <= y && line + 1 < part.lines().end => line + 1,
            _ => line,
        }
    }

    /// The rows in a view that is `view` high and scrolled to `top`, titles too.
    #[must_use]
    pub fn lines_in(&self, top: f32, view: f32) -> Range<usize> {
        let (top, bottom) = (nearest_f64(top), nearest_f64(top) + nearest_f64(view));
        if self.groups.is_empty() || view <= 0.0 || bottom <= 0.0 {
            return 0..0;
        }
        let first = self.line_at(top.max(0.0));
        let last = self.line_at(bottom);
        // One that begins where the view ends isn't in it.
        let is_in = last <= first || self.line_box(last).is_some_and(|(from, _)| from < bottom);
        first..if is_in { last + 1 } else { last }
    }

    /// The items that have a tile in the rows `lines`.
    #[must_use]
    pub fn items_in(&self, lines: Range<usize>) -> Items {
        let after = self.groups.partition_point(|part| part.line <= lines.start);
        let parts = self.groups.get(after.saturating_sub(1)..).unwrap_or_default();
        let of_part = |part: &Part| {
            let row = |line: usize| line.saturating_sub(part.line + 1).min(part.rows);
            let (from, to) = (row(lines.start), row(lines.end));
            let (tiles, items, first, _) = self.inside(part);
            (from < to).then(|| {
                let found = tiles.items_in(first + from..first + to);
                let of_it = part.items();
                let within = |item: usize| (item + items).clamp(of_it.start, of_it.end);
                found
                    .pieces()
                    .first()
                    .map_or(0..0, |piece| within(piece.start)..within(piece.end))
            })
        };
        let shown = parts.iter().take_while(|part| part.line < lines.end);
        Items::of(shown.filter_map(of_part))
    }

    /// The titles among the rows `lines`: which group's each is, and how far down it begins.
    pub fn titles_in(&self, lines: Range<usize>) -> impl Iterator<Item = (usize, f64)> + '_ {
        let from = self.groups.partition_point(|part| part.line < lines.start);
        let parts = self.groups.iter().enumerate().skip(from);
        parts
            .take_while(move |(_, part)| part.line < lines.end)
            .map(|(group, part)| (group, part.top))
    }

    /// The first item of the row at the top of a view that is scrolled to `top`, or of the group whose title is there.
    #[must_use]
    pub fn first_at(&self, top: f32) -> usize {
        let line = self.line_at(nearest_f64(top.max(0.0)));
        let first = self.items_in(line..line + 1).iter().next();
        first
            .or_else(|| Some(self.part_at_line(line)?.first))
            .unwrap_or_default()
    }

    /// Where the tile of `item` is. None in a folded group.
    #[must_use]
    pub fn cell(&self, item: usize) -> Option<Cell> {
        let part = self.part_of(item).filter(|part| !part.folded)?;
        let (tiles, items, _, top) = self.inside(part);
        let cell = tiles.cell(item - items)?;
        Some(Cell {
            top: cell.top - top + self.tiles_top(part),
            ..cell
        })
    }

    /// The title that is all there is of `item`, which is in a folded group: how far down it begins, and how high it is.
    #[must_use]
    pub fn folded_title(&self, item: usize) -> Option<(f64, f32)> {
        let part = self.part_of(item).filter(|part| part.folded)?;
        Some((part.top, self.title))
    }

    /// What a view shows to show `item`: how far down that begins and how high it is. That is the row it is in, with the
    /// title where it is the first of its group, or the title alone of a folded one.
    #[must_use]
    pub fn band(&self, item: usize) -> Option<(f64, f32)> {
        if let Some(title) = self.folded_title(item) {
            return Some(title);
        }
        let (cell, part) = (self.cell(item)?, self.part_of(item)?);
        let is_first = cell.top <= self.tiles_top(part);
        Some(if is_first {
            (part.top, self.title + cell.height)
        } else {
            (cell.top, cell.height)
        })
    }

    /// The item whose tile is at a point: how far along the rows, and how far down.
    #[must_use]
    pub fn at(&self, point: Point) -> Option<usize> {
        let part = self.part_at_line(self.line_at(nearest_f64(point.y)))?;
        let down = nearest_f64(point.y) - self.tiles_top(part);
        if down < 0.0 || down >= part.height {
            return None;
        }
        let (tiles, items, _, top) = self.inside(part);
        let found = tiles.at(Point {
            x: point.x,
            y: nearest_f32(down + top),
        })?;
        Some(found + items).filter(|item| part.items().contains(item))
    }

    /// The items that a rectangle with its corners at `a` and `b` touches, in order. All of a folded group are touched with
    /// its title.
    #[must_use]
    pub fn hits(&self, a: Point, b: Point) -> Vec<usize> {
        let (from, to) = (nearest_f64(a.y.min(b.y)), nearest_f64(a.y.max(b.y)));
        let mut hits = Vec::new();
        for part in &self.groups {
            let begins = self.tiles_top(part);
            if to < part.top {
                break;
            }
            if from >= begins + part.height {
                continue;
            }
            if part.folded {
                hits.extend(part.items());
                continue;
            }
            // What of it is over the tiles of this group.
            let (high, low) = ((from - begins).max(0.0), (to - begins).min(part.height));
            if low < 0.0 || part.rows == 0 {
                continue;
            }
            let (tiles, items, _, top) = self.inside(part);
            let corner = |x: f32, y: f64| Point {
                x,
                y: nearest_f32(y + top),
            };
            let found = tiles.hits(corner(a.x, high), corner(b.x, low));
            hits.extend(
                found
                    .into_iter()
                    .map(|item| item + items)
                    .filter(|item| part.items().contains(item)),
            );
        }
        hits
    }

    /// Whether the keyboard stops at the row `line`: at one with tiles, and at the title of a folded group.
    fn is_stop(&self, line: usize) -> bool {
        self.part_at_line(line)
            .is_some_and(|part| part.folded || line > part.line)
    }

    /// The row that `item` is in, its group's title when that is folded.
    fn line_of(&self, item: usize) -> Option<usize> {
        let part = self.part_of(item)?;
        if part.folded {
            return Some(part.line);
        }
        let row = match &self.tiles {
            Tiling::Wall(wall) => wall.line_of(item)?.number.checked_sub(part.in_wall.0)?,
            even => {
                let cell = even.counting(part.count).cell(item - part.first)?;
                let row = cell.top / nearest_f64(cell.height.max(1.0));
                crate::num::saturating_usize(row.round())
            }
        };
        Some(part.line + 1 + row)
    }

    /// The item of the row `line` that is the nearest to `along` it.
    fn nearest(&self, line: usize, along: f32) -> Option<usize> {
        let part = self.part_at_line(line)?;
        if part.folded {
            return Some(part.first);
        }
        let reaches = |item: &usize| self.cell(*item).is_some_and(|cell| along < cell.along + cell.width);
        let items = self.items_in(line..line + 1);
        let found = items.iter().find(reaches);
        found.or_else(|| items.iter().next_back())
    }

    /// The last row that is whole in a view `view` high with the row `from` at its top; the next one where none is.
    fn page_from(&self, from: usize, view: f32) -> usize {
        let Some((top, _)) = self.line_box(from) else {
            return from;
        };
        let bottom = top + nearest_f64(view);
        let mut to = self.line_at(bottom);
        while to > from && !(self.is_stop(to) && self.line_box(to).is_some_and(|(top, height)| top + height <= bottom))
        {
            to -= 1;
        }
        if to > from {
            return to;
        }
        (from + 1..self.rows()).find(|line| self.is_stop(*line)).unwrap_or(from)
    }

    /// The furthest row up from which a page down comes back to `from`; the one before where that is none.
    fn page_to(&self, from: usize, view: f32) -> usize {
        let Some((top, height)) = self.line_box(from) else {
            return from;
        };
        let top = (top + height - nearest_f64(view)).max(0.0);
        let mut to = self.line_at(top);
        while to < from && !(self.is_stop(to) && self.line_box(to).is_some_and(|(from, _)| from >= top)) {
            to += 1;
        }
        if to < from {
            return to;
        }
        (0..from).rev().find(|line| self.is_stop(*line)).unwrap_or(from)
    }

    /// Where `step` moves the cursor from item `at` in a view `view` high, and how far along the rows it stays while it goes
    /// on up or down: `along`, or the middle of what it leaves. In a folded group it is at the first item, which stands for
    /// the title. None when there are no items.
    #[must_use]
    pub fn step(&self, step: Move, at: Option<usize>, view: f32, along: Option<f32>) -> Option<(usize, Option<f32>)> {
        let last = self.groups.last()?.last_stop();
        let Some((at, line)) = at.and_then(|at| Some((at, self.line_of(at)?))) else {
            let to = match step {
                Move::End => last,
                Move::PageDown => self.nearest(self.page_from(0, view), f32::MAX)?,
                _ => 0,
            };
            return Some((to, None));
        };
        let group = self.groups.partition_point(|part| part.first <= at).checked_sub(1)?;
        let part = self.groups.get(group)?;
        let to_line = match step {
            Move::Home => return Some((0, None)),
            Move::End => return Some((last, None)),
            Move::Next if at < part.last_stop() => return Some((at + 1, None)),
            Move::Next => {
                let next = self.groups.get(group + 1).map_or(at, |next| next.first);
                return Some((next, None));
            }
            Move::Previous if !part.folded && at > part.first => return Some((at - 1, None)),
            Move::Previous => {
                let before = group.checked_sub(1).and_then(|before| self.groups.get(before));
                return Some((before.map_or(at, Part::last_stop), None));
            }
            Move::Up => (0..line).rev().find(|line| self.is_stop(*line)),
            Move::Down => (line + 1..self.rows()).find(|line| self.is_stop(*line)),
            Move::PageUp => {
                let to = self.page_to(line, view);
                if to == line {
                    return Some((0, None));
                }
                Some(to)
            }
            Move::PageDown => {
                let to = self.page_from(line, view);
                if to == line {
                    return Some((last, None));
                }
                Some(to)
            }
        };
        let middle = || self.cell(at).map(|cell| cell.along + cell.width / 2.0);
        let along = along.or_else(middle);
        let to = to_line.and_then(|line| self.nearest(line, along.unwrap_or(0.0)));
        Some((to.unwrap_or(at), along))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::{GridFit, GridRoom, GridTile, TileSize};
    use crate::groups::lay_lines;
    use crate::tiling::Held;
    use crate::wall::{Shape, Wall};
    use std::collections::BTreeSet;
    use std::sync::Arc;

    /// Groups with so many items, those with a number in `folded` folded.
    fn headers(counts: &[usize], folded: &[usize]) -> Vec<GroupHeader> {
        let mut first = 0;
        let of = |(at, count): (usize, &usize)| {
            let header = GroupHeader {
                key: at.to_string(),
                count: *count,
                first,
                ..GroupHeader::default()
            };
            first += count;
            header
        };
        let mut headers: Vec<GroupHeader> = counts.iter().enumerate().map(of).collect();
        let folds: BTreeSet<String> = folded.iter().map(ToString::to_string).collect();
        lay_lines(&mut headers, &folds, counts.iter().sum());
        headers
    }

    /// Tiles 100 wide and high, three to a row, under titles 30 high.
    fn even(counts: &[usize], folded: &[usize]) -> Tiling {
        let tile = GridTile {
            width: 100.0,
            height: 100.0,
            thumb: 80.0,
        };
        let count = counts.iter().sum();
        Tiling::Even {
            fit: GridFit { cols: 3, tile },
            count,
        }
        .in_groups(&headers(counts, folded), 30.0)
    }

    /// Photos of all kinds in a pane 1000 wide, each group beginning a row.
    fn photos(counts: &[usize], folded: &[usize]) -> Tiling {
        let room = GridRoom {
            width: 1000.0,
            height: Some(800.0),
            rem: 16.0,
            scale: 1.0,
            names: false,
            photos: true,
        };
        let sizes = [(3.0, 2.0), (2.0, 3.0), (4.0, 3.0), (16.0, 9.0), (1.0, 1.0)];
        let shapes: Vec<Shape> = (0..counts.iter().sum::<usize>())
            .filter_map(|item| {
                let (width, height) = sizes[item * item % sizes.len()];
                Shape::of(width, height)
            })
            .collect();
        let headers = headers(counts, folded);
        let breaks: Vec<usize> = headers.iter().map(|header| header.first).collect();
        let wall = Wall::of(&shapes, &breaks, room.wall(TileSize::Medium), None);
        Tiling::Wall(Arc::new(wall)).in_groups(&headers, 30.0)
    }

    fn at(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn list(tiling: &Tiling, lines: Range<usize>) -> Vec<usize> {
        tiling.items_in(lines).iter().collect()
    }

    #[test]
    fn each_group_begins_a_row_under_its_title() {
        // 30 + 200, 30 + 100, 30 + 100.
        let tiles = even(&[4, 2, 1], &[]);
        assert_eq!((tiles.count(), tiles.rows(), tiles.height()), (7, 7, 490.0));
        let place = |item: usize| tiles.cell(item).map(|cell| (cell.along, cell.top));
        assert_eq!(place(3), Some((0.0, 130.0)));
        assert_eq!((place(4), place(5)), (Some((0.0, 260.0)), Some((100.0, 260.0))));
        assert_eq!((place(6), place(7)), (Some((0.0, 390.0)), None));
        // At every place of a tile it is found, and nothing is at a title or beside the last of a group.
        for item in 0..7 {
            let cell = tiles.cell(item).expect("a cell");
            let middle = at(cell.along + 50.0, nearest_f32(cell.top) + 50.0);
            assert_eq!((tiles.at(middle), tiles.hits(middle, middle)), (Some(item), vec![item]));
        }
        for (x, y) in [(50.0, 10.0), (150.0, 180.0), (50.0, 245.0), (50.0, 495.0), (50.0, -5.0)] {
            assert_eq!(tiles.at(at(x, y)), None, "{x} {y}");
        }
        assert_eq!(tiles.hits(at(0.0, 150.0), at(120.0, 300.0)), [3, 4, 5]);
    }

    #[test]
    fn a_view_has_the_rows_and_titles_that_are_in_it() {
        let tiles = even(&[4, 2, 1], &[]);
        assert_eq!((tiles.lines_in(0.0, 30.0), tiles.lines_in(0.0, 31.0)), (0..1, 0..2));
        assert_eq!((tiles.lines_in(30.0, 200.0), tiles.lines_in(229.0, 2.0)), (1..3, 2..4));
        assert_eq!((tiles.lines_in(0.0, 900.0), tiles.lines_in(490.0, 900.0)), (0..7, 6..7));
        assert_eq!((list(&tiles, 0..1), list(&tiles, 2..5)), (vec![], vec![3, 4, 5]));
        assert_eq!(list(&tiles, 0..7), [0, 1, 2, 3, 4, 5, 6]);
        let Tiling::Parts(parts) = &tiles else {
            panic!("in groups")
        };
        assert_eq!(parts.titles_in(2..6).collect::<Vec<_>>(), [(1, 230.0), (2, 360.0)]);
        assert_eq!(
            (tiles.first_at(0.0), tiles.first_at(140.0), tiles.first_at(235.0)),
            (0, 3, 4)
        );
    }

    #[test]
    fn a_folded_group_is_only_its_title() {
        let tiles = even(&[4, 200, 1], &[1]);
        assert_eq!((tiles.count(), tiles.rows(), tiles.height()), (205, 6, 390.0));
        assert_eq!((tiles.cell(4), tiles.cell(203)), (None, None));
        assert_eq!(tiles.cell(204).map(|cell| cell.top), Some(290.0));
        assert_eq!(
            (list(&tiles, 0..6), tiles.items_in(0..6).len()),
            (vec![0, 1, 2, 3, 204], 5)
        );
        // A rectangle over its title takes it whole.
        assert_eq!(tiles.hits(at(0.0, 200.0), at(5.0, 235.0)).len(), 201);
        assert_eq!(tiles.hits(at(0.0, 265.0), at(5.0, 300.0)), [204]);
        // To show one of its items is to show its title.
        assert_eq!(
            (tiles.band(100), tiles.top_to_show(100, 300.0, 100.0)),
            (Some((230.0, 30.0)), 230.0)
        );
        // The first row of a group is shown with its title.
        assert_eq!(tiles.top_to_show(204, 300.0, 100.0), 260.0);
    }

    #[test]
    fn the_keyboard_goes_over_titles_and_stops_at_folded_ones() {
        let tiles = even(&[4, 5, 200, 3], &[2]);
        let to = |step: Move, item: usize| tiles.step(step, Some(item), 250.0, None).map(|(item, _)| item);
        assert_eq!((to(Move::Next, 3), to(Move::Previous, 4)), (Some(4), Some(3)));
        assert_eq!(
            (to(Move::Next, 8), to(Move::Next, 9), to(Move::Next, 211)),
            (Some(9), Some(209), Some(211))
        );
        assert_eq!((to(Move::Previous, 209), to(Move::Previous, 9)), (Some(9), Some(8)));
        assert_eq!(
            (to(Move::Down, 1), to(Move::Down, 3), to(Move::Down, 7)),
            (Some(3), Some(4), Some(9))
        );
        assert_eq!(
            (to(Move::Up, 210), to(Move::Up, 9), to(Move::Up, 5)),
            (Some(9), Some(7), Some(3))
        );
        assert_eq!((to(Move::Up, 1), to(Move::Down, 210)), (Some(1), Some(210)));
        assert_eq!((to(Move::Home, 9), to(Move::End, 0)), (Some(0), Some(211)));
        // From an item in the middle of the folded group as from its title.
        assert_eq!((to(Move::Next, 100), to(Move::Down, 100)), (Some(209), Some(209)));
        assert_eq!(tiles.step(Move::Down, None, 250.0, None).map(|(item, _)| item), Some(0));
        assert_eq!(
            even(&[3, 2], &[0, 1]).step(Move::End, Some(0), 250.0, None),
            Some((3, None))
        );
        // How far along stays over a title that is as wide as the view.
        let (title, along) = tiles.step(Move::Down, Some(8), 250.0, None).expect("a step");
        assert_eq!((title, along), (9, Some(150.0)));
        assert_eq!(
            tiles.step(Move::Down, Some(title), 250.0, along).map(|(item, _)| item),
            Some(210)
        );
    }

    #[test]
    fn a_page_goes_on_and_comes_back() {
        for tiles in [even(&[40, 7, 90, 30], &[2]), photos(&[40, 7, 90, 30], &[2])] {
            for (step, end) in [(Move::PageDown, 166), (Move::PageUp, 0)] {
                let mut item = 166 - end;
                let mut steps = 0;
                while item != end {
                    let (to, _) = tiles.step(step, Some(item), 700.0, None).expect("a step");
                    assert_ne!(to, item, "{step:?}");
                    let (from, now) = (tiles.band(item).expect("there"), tiles.band(to).expect("there"));
                    assert!((from.0 - now.0).abs() <= 700.0, "{item} to {to}");
                    item = to;
                    steps += 1;
                    assert!(steps < 100, "{step:?} ends");
                }
            }
        }
    }

    #[test]
    fn photos_in_groups_are_found_where_they_are() {
        let tiles = photos(&[23, 8, 50, 1, 40], &[2]);
        let mut below = 0.0;
        for line in 0..tiles.rows() {
            for item in list(&tiles, line..line + 1) {
                let cell = tiles.cell(item).expect("a cell");
                assert!(cell.top >= below - 0.5, "{item} is under what is before it");
                let middle = at(cell.along + cell.width / 2.0, nearest_f32(cell.top) + cell.height / 2.0);
                assert_eq!((tiles.at(middle), tiles.hits(middle, middle)), (Some(item), vec![item]));
                let lines = tiles.lines_in(middle.y, 1.0);
                assert_eq!(lines, line..line + 1);
            }
            let first = list(&tiles, line..line + 1).first().and_then(|item| tiles.cell(*item));
            below = first.map_or(below, |cell| cell.top);
        }
        let shown = list(&tiles, 0..tiles.rows());
        assert_eq!(shown, (0..31).chain(81..122).collect::<Vec<_>>());
        let last = tiles.cell(121).expect("a cell");
        assert!((last.top + nearest_f64(last.height) - nearest_f64(tiles.height())).abs() < 0.5);
    }

    #[test]
    fn what_is_in_view_stays_as_a_group_above_folds() {
        let (open, folded) = (even(&[30, 10, 20], &[]), even(&[30, 10, 20], &[0]));
        let top = open.top_with(Held::at(43.0), 300.0);
        let held = open.held(top, 300.0, Some(45));
        let from = |tiles: &Tiling, top: f32| tiles.cell(45).map(|cell| nearest_f32(cell.top) - top);
        assert_eq!(from(&folded, folded.top_with(held, 300.0)), from(&open, top));
        // An item that went into a folded group is held by the title.
        let held = open.held(200.0, 300.0, Some(8));
        assert_eq!(
            (folded.top_with(held, 300.0), folded.is_whole(8, 0.0, 300.0)),
            (0.0, true)
        );
        // No groups, and groups without items.
        assert!(even(&[], &[]).cell(0).is_none());
        assert_eq!(even(&[], &[]).step(Move::Next, None, 300.0, None), None);
    }
}
