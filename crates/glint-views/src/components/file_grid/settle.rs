//! Tiles on their way to their places: the grid's part of what the list does for its rows
//! (`file_list/settle.rs`). The folder has gained or lost a few items, and the tiles after them go a place on
//! or come a place nearer along their rows instead of jumping. A tile that changes rows doesn't cross the grid:
//! it goes out of its row at the one end and comes into the other row at its edge, so nothing moves further than
//! the places that came or went. A tile that has just come is uncovered as the one on its place goes on, and one
//! that went is covered as the tiles after it come over it.

use crate::components::file_list::gone::Painted;
use crate::components::file_list::settle::{self as rows, Gone, MOST};
use crate::explorer::Rows;
use crate::kit::prelude::*;
use glint_model::entries::Sort;
use glint_model::num::{nearest_f32, saturating_usize};
use std::ops::Range;
use std::rc::Rc;
use std::time::Instant;

/// What the grid keeps of this between frames: the tiles on their way, while that lasts, the order they were drawn
/// in last, and what each painted.
#[derive(Default)]
pub(super) struct Kept {
    pub tiles: Option<Rc<Settle>>,
    pub order: Option<Sort>,
    pub painted: Painted,
}

/// How a tile is drawn while the grid settles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Way {
    /// How many places further on than its own it is drawn (nearer, when negative).
    pub on: f32,
    /// How many rows below its own (above, when negative).
    pub down: f32,
    /// It has just come: what shows of it, from this far along it to this far along it (0 its start edge, 1
    /// its end).
    pub shown: Option<(f32, f32)>,
}

/// The grid as the change found it: where it is scrolled to and how high its view is (pixels), how high a row
/// of tiles is, how many tiles go across, how many rows there are now, and the tiles drawn last.
pub(super) struct View {
    pub top: f32,
    pub tall: f32,
    pub row: f32,
    pub cols: usize,
    pub lines: usize,
    pub drawn: Range<usize>,
}

/// The tiles in view on their way to their places.
#[derive(Clone)]
pub(super) struct Settle {
    tiles: rows::Settle,
    /// How many rows the view is scrolled back by the change: a grid at its end that has a row fewer. The
    /// tiles that stay in view were that much higher up.
    back: f32,
}

impl Settle {
    /// How the tiles in `view` got to their places in `new` from theirs in `old`: None when nothing in view
    /// moved, and when too much did. `before` is what the tiles were still on their way from.
    pub(super) fn between(old: &Rows, new: &Rows, view: &View, before: Option<&Settle>, now: Instant) -> Option<Self> {
        let (row, cols) = (view.row.max(1.), view.cols.max(1));
        let end = (nearest_f32(view.lines) * row - view.tall).max(0.);
        let back = (view.top - end).max(0.) / row;
        // The tiles in view, and the ones a turn of the wheel brings in before they are in their places.
        let first = saturating_usize((view.top.min(end) / row).floor());
        let rows_seen = saturating_usize((view.tall / row).ceil()) + 1;
        let seen = rows::View {
            seen: (first * cols).saturating_sub(MOST)..(first + rows_seen) * cols + MOST,
            drawn: view.drawn.clone(),
            back: 0.,
        };
        let before = before.map(|before| &before.tiles);
        let tiles = rows::Settle::of_rows(old, new, &seen, (cols, back != 0.), before, now)?;
        Some(Self { tiles, back })
    }

    /// It, with what the tiles that went painted last, as `painted` has it.
    pub(super) fn with_images(self, painted: &Painted, window: &Window) -> Self {
        Self {
            tiles: self.tiles.with_images(painted, window),
            back: self.back,
        }
    }

    /// The tiles that went from the rows they were in.
    pub(super) fn gone(&self) -> &[Gone] {
        self.tiles.gone()
    }

    /// How far along it is at `now` (0 to 1, eased), or None once every tile is in its place.
    pub(super) fn progress(&self, now: Instant) -> Option<f32> {
        self.tiles.progress(now)
    }

    /// How many rows below its own every tile is drawn `along` the way (above, when negative).
    pub(super) fn down(&self, along: f32) -> f32 {
        -self.back * (1. - along.clamp(0., 1.))
    }

    /// How the tile `tile` is drawn `along` the way, or None when it is in its place.
    pub(super) fn way(&self, tile: usize, along: f32) -> Option<Way> {
        let down = self.down(along);
        let (on, shown) = match self.tiles.way(tile, along) {
            Some(rows::Way::Off(on)) => (on, None),
            Some(rows::Way::Shown(from, to)) => (0., Some((from, to))),
            None => (0., None),
        };
        (on != 0. || down != 0. || shown.is_some()).then_some(Way { on, down, shown })
    }
}

/// `cell`, a tile `wide` by `high` in a row of the grid, drawn `way`. A tile on its way is only painted there:
/// it is laid out, and pressed, where it rests. One that came is cut to what shows of it.
pub(super) fn drawn(cell: AnyElement, way: Way, wide: f32, high: f32, rtl: bool) -> AnyElement {
    // Places go on toward the end of the row: to the left where the rows are mirrored.
    let on = if rtl { -way.on } else { way.on };
    let place = div()
        .flex_none()
        .w(px(wide))
        .h_full()
        .paint_offset(px(on * wide), px(way.down * high));
    let Some((from, to)) = way.shown else {
        return place.child(cell).into_any_element();
    };
    let cut = div()
        .absolute()
        .top_0()
        .h(px(high))
        .w(px(wide * (to - from)))
        .overflow_hidden();
    let whole = div().absolute().top_0().h(px(high)).w(px(wide));
    let (cut, whole) = if rtl {
        (cut.right(px(wide * from)), whole.right(px(-wide * from)))
    } else {
        (cut.left(px(wide * from)), whole.left(px(-wide * from)))
    };
    place.relative().child(cut.child(whole.child(cell))).into_any_element()
}

/// Where `gone`, a tile that went from its row, is drawn `along` the way with the grid `down` that many rows, and
/// what shows of it there. `place` is the box it was in, the grid scrolled as it is now.
pub(super) fn going(
    gone: &Gone,
    (along, down): (f32, f32),
    place: Bounds<Pixels>,
    rtl: bool,
) -> (Point<Pixels>, Bounds<Pixels>) {
    let (on, shown) = gone.way(along);
    let Size { width, height } = place.size;
    let on = if rtl { -on } else { on };
    let at = point(place.origin.x + width * on, place.origin.y + height * down);
    // The tile after it covers it from the end of the row.
    let shown = size(width * shown, height);
    let from = if rtl { at.x + width - shown.width } else { at.x };
    (at, Bounds::new(point(from, at.y), shown))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::file;
    use glint_model::entries::FileEntry;
    use std::sync::Arc;

    fn rows(names: &[String]) -> Rows {
        let entries: Vec<FileEntry> = names.iter().map(|name| file("C:\\x", name, 1, 0)).collect();
        Rows::identity(Arc::from(entries))
    }

    fn many(count: usize) -> Vec<String> {
        (0..count).map(|i| format!("f{i:05}.txt")).collect()
    }

    /// A grid of four across, three rows in view, with `lines` rows now and scrolled to `top` rows.
    fn view(top: f32, lines: usize) -> View {
        let first = saturating_usize(top) * 4;
        View {
            top: top * 100.,
            tall: 300.,
            row: 100.,
            cols: 4,
            lines,
            drawn: first..first + 12,
        }
    }

    /// Where the tiles that went from their rows are, `along` the way: each one's place along its row and what shows
    /// of it.
    fn gone(settle: &Settle, along: f32) -> Vec<(f32, f32)> {
        settle.gone().iter().map(|gone| gone.way(along)).collect()
    }

    #[test]
    fn tiles_after_one_that_went_come_a_place_nearer_and_none_crosses_the_grid() {
        let old = rows(&many(12));
        let mut fewer = many(12);
        fewer.remove(1);
        let settle = Settle::between(&old, &rows(&fewer), &view(0., 3), None, Instant::now()).expect("a tile went");
        assert_eq!(settle.way(0, 0.), None);
        let a_place_on = Some(Way {
            on: 1.,
            down: 0.,
            shown: None,
        });
        assert_eq!(settle.way(1, 0.), a_place_on);
        // The first of the next row is the last of this one now: it comes from past the row's end, not from
        // the row under it.
        assert_eq!(settle.way(3, 0.), a_place_on);
        assert_eq!(settle.way(10, 0.), a_place_on);
        assert_eq!(settle.way(1, 1.), None);
        // The one that went, and the first of each row after it, which is the last of the row before now: each stays
        // where it was, and is covered as the next one comes over it.
        assert_eq!(gone(&settle, 0.), [(0., 1.); 3]);
        assert_eq!(gone(&settle, 0.75), [(0., 0.25); 3]);
        assert_eq!(gone(&settle, 1.), [(0., 0.); 3]);
    }

    #[test]
    fn a_tile_that_came_is_uncovered_as_the_one_on_its_place_goes_on() {
        let old = rows(&many(12));
        let mut more = many(12);
        more.insert(2, "f00001a.txt".to_string());
        let settle = Settle::between(&old, &rows(&more), &view(0., 4), None, Instant::now()).expect("a tile came");
        let came = settle.way(2, 0.25).expect("on its way");
        assert_eq!((came.on, came.down), (0., 0.));
        assert!(
            matches!(came.shown, Some((from, to)) if from == 0. && (to - 0.25).abs() < 1e-6),
            "{came:?}"
        );
        let after = settle.way(3, 0.25).expect("on its way");
        assert!((after.on + 0.75).abs() < 1e-6 && after.shown.is_none(), "{after:?}");
        // The last of each row is the first of the next one now: it goes out over the row's end, and is cut there.
        assert_eq!(gone(&settle, 0.), [(0., 1.); 3]);
        assert_eq!(gone(&settle, 0.25), [(0.25, 0.75); 3]);
        assert_eq!(gone(&settle, 1.), [(1., 0.); 3]);
    }

    #[test]
    fn a_tile_that_went_is_cut_at_the_end_of_the_row_that_the_next_one_comes_from() {
        let old = rows(&many(4));
        let mut fewer = many(4);
        fewer.remove(1);
        let row = View {
            drawn: 0..4,
            ..view(0., 1)
        };
        let settle = Settle::between(&old, &rows(&fewer), &row, None, Instant::now()).expect("a tile went");
        let [gone] = settle.gone() else { panic!("one tile went") };
        let place = Bounds::new(point(px(100.), px(40.)), size(px(80.), px(100.)));
        let (at, shown) = going(gone, (0.75, 0.), place, false);
        assert_eq!(at, place.origin);
        assert_eq!(shown, Bounds::new(place.origin, size(px(20.), px(100.))));
        // In a mirrored row the next one comes from the left.
        let (at, shown) = going(gone, (0.75, 0.), place, true);
        assert_eq!(at, place.origin);
        assert_eq!(shown, Bounds::new(point(px(160.), px(40.)), size(px(20.), px(100.))));
    }

    #[test]
    fn at_its_end_a_grid_that_lost_a_row_brings_its_tiles_down() {
        // Three rows of four and one tile more, scrolled to the end: the last tile goes, and the grid is a
        // row shorter. No tile has another place, and every one of them is a row lower in the view.
        let old = rows(&many(13));
        let at_the_end = View {
            drawn: 4..13,
            ..view(1., 3)
        };
        let settle = Settle::between(&old, &rows(&many(12)), &at_the_end, None, Instant::now()).expect("scrolled back");
        let up = Some(Way {
            on: 0.,
            down: -1.,
            shown: None,
        });
        assert_eq!(settle.way(0, 0.), up);
        assert_eq!(settle.way(11, 0.), up);
        assert_eq!(settle.way(11, 1.), None);
        // The one that went goes down with them, out of view.
        assert_eq!((settle.gone().len(), settle.down(0.), settle.down(1.)), (1, -1., 0.));
        // Not at its end, the same change moves nothing that is in view.
        let longer = rows(&many(41));
        assert!(Settle::between(&longer, &rows(&many(40)), &view(1., 10), None, Instant::now()).is_none());
    }
}
