//! The grid view's arithmetic, kept free of the app so it can be tested on its own: its tile sizes,
//! where keys move, how many columns fit, and where it scrolls as they change.
//!
//! Pixel values are `f32`; counts and indices are `usize`. Where `-1` means "none" (a cursor, a
//! focused tile) the argument is an `i64`.

use crate::num::nearest_f32;

/// One of the grid's tile sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TileSize {
    /// The smallest tiles: a 4 rem thumbnail.
    Small,
    /// A 6 rem thumbnail, the size an unknown setting falls back to.
    Medium,
    /// An 8 rem thumbnail.
    Large,
    /// A 12 rem thumbnail.
    XLarge,
    /// The biggest tiles: a 16 rem thumbnail.
    Huge,
}

impl TileSize {
    /// The name stored in settings.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            TileSize::Small => "small",
            TileSize::Medium => "medium",
            TileSize::Large => "large",
            TileSize::XLarge => "xlarge",
            TileSize::Huge => "huge",
        }
    }
}

/// A row of `TILE_SIZES`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileSpec {
    /// Which size this row is.
    pub size: TileSize,
    /// The name shown to the user for this size, in English (the UI translates it).
    pub label: &'static str,
    /// The square each thumbnail fits in, in rem. Multiply by the pixel size of one rem (the `rem`
    /// argument of `tile_layout`) to get pixels; at the usual 16 px text, 1 rem is 16 px.
    pub rem: f32,
}

/// The grid's tile sizes, smallest first: the square each thumbnail fits in, in rem (it scales with the text size).
pub const TILE_SIZES: [TileSpec; 5] = [
    TileSpec {
        size: TileSize::Small,
        label: crate::english!("Small"),
        rem: 4.0,
    },
    TileSpec {
        size: TileSize::Medium,
        label: crate::english!("Medium"),
        rem: 6.0,
    },
    TileSpec {
        size: TileSize::Large,
        label: crate::english!("Large"),
        rem: 8.0,
    },
    TileSpec {
        size: TileSize::XLarge,
        label: crate::english!("Extra large"),
        rem: 12.0,
    },
    TileSpec {
        size: TileSize::Huge,
        label: crate::english!("Huge"),
        rem: 16.0,
    },
];

/// Where a size is in `TILE_SIZES`; medium for one this version doesn't know (a setting saved by a newer one).
fn tile_index(size: &str) -> usize {
    TILE_SIZES.iter().position(|t| t.size.as_str() == size).unwrap_or(1)
}

/// The size `steps` up from `size` (down when negative), as far as the smallest and the biggest.
#[must_use]
pub fn zoom_tiles(size: &str, steps: i64) -> TileSize {
    let by = crate::num::usize_from_u64(steps.unsigned_abs());
    let from = tile_index(size);
    let moved = if steps < 0 {
        from.saturating_sub(by)
    } else {
        from.saturating_add(by)
    };
    TILE_SIZES[moved.min(TILE_SIZES.len() - 1)].size
}

/// A grid tile's measurements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridTile {
    /// The narrowest a tile gets (tiles widen to fill the row).
    pub width: f32,
    /// A tile's height.
    pub height: f32,
    /// The square its thumbnail or icon fits in.
    pub thumb: f32,
    /// The grid's side padding.
    pub pad: f32,
}

/// A grid tile at `size`, in pixels for a rem of `rem` pixels: the narrowest it gets (tiles widen to
/// fill the row), its height, the square its thumbnail or icon fits in, and the grid's side padding.
/// Its name, size and margins take the same room at every size.
#[must_use]
pub fn tile_layout(rem: f32, size: &str) -> GridTile {
    let thumb = rem * TILE_SIZES[tile_index(size)].rem;
    GridTile {
        width: (thumb + rem * 1.5).round(),
        height: (thumb + rem * 4.25).round(),
        thumb,
        pad: rem * 0.5,
    }
}

impl GridTile {
    /// The tile with no room for a name under its picture, which then has as much room below it as above it. `rem` is
    /// the one it was made for.
    #[must_use]
    pub fn without_name(self, rem: f32) -> GridTile {
        GridTile {
            height: (self.thumb + rem * 1.25 + 2.0).round(),
            ..self
        }
    }
}

/// A point in the list's content pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Pixels from the left edge of the list's content.
    pub x: f32,
    /// Pixels from the top edge of the list's content, scrolled part included.
    pub y: f32,
}

/// The items a marquee covers, its corners `a` and `b` in the list's content pixels (x from its left, y
/// from its top, scrolled part included), in order: in a list, every row it touches; in a grid, the tiles
/// of its `cols` equal columns, `pad` in from each side of `width`. Pass `cols` 1 (and `width`, `pad` 0)
/// for a list.
#[must_use]
pub fn marquee_hits(
    a: Point,
    b: Point,
    count: usize,
    row_height: f32,
    cols: usize,
    width: f32,
    pad: f32,
) -> Vec<usize> {
    // `!(row_height > 0.0)` also rejects NaN, which a `<= 0.0` check would not.
    if count == 0 || row_height.is_nan() || row_height <= 0.0 {
        return Vec::new();
    }
    let cols = cols.max(1);
    let rows = count.div_ceil(cols);
    // Below the last row is the list's empty part: a marquee only there covers nothing.
    let r0 = (a.y.min(b.y) / row_height).floor().max(0.0);
    let r1 = (a.y.max(b.y) / row_height).floor().min(nearest_f32(rows - 1));
    if r1.is_nan() || r0.is_nan() || r1 < r0 {
        return Vec::new();
    }
    let col_width = if cols > 1 {
        (width - 2.0 * pad) / nearest_f32(cols)
    } else {
        0.0
    };
    let clamp_col = |x: f32| -> usize {
        if cols > 1 && col_width > 0.0 {
            // A grid with a zero or negative column width selects column 0.
            crate::num::saturating_usize(((x - pad) / col_width).floor().clamp(0.0, nearest_f32(cols - 1)))
        } else {
            0
        }
    };
    let (c0, c1) = (clamp_col(a.x.min(b.x)), clamp_col(a.x.max(b.x)));
    let (r0, r1) = (crate::num::saturating_usize(r0), crate::num::saturating_usize(r1));
    let mut hits = Vec::new();
    for r in r0..=r1 {
        for c in c0..=c1 {
            let i = r * cols + c;
            if i < count {
                hits.push(i);
            }
        }
    }
    hits
}

/// The first and the last line of a list that a marquee touches, its corners `a` and `b` in the list's content
/// pixels: what [`marquee_hits`] lists for one column, as two numbers, so a pointer moving within the same rows is
/// told apart without a list made of them. None when it touches none.
#[must_use]
pub fn marquee_lines(a: Point, b: Point, count: usize, row_height: f32) -> Option<(usize, usize)> {
    if count == 0 || row_height.is_nan() || row_height <= 0.0 {
        return None;
    }
    let first = (a.y.min(b.y) / row_height).floor().max(0.0);
    let last = (a.y.max(b.y) / row_height).floor().min(nearest_f32(count - 1));
    (first <= last).then_some((crate::num::saturating_usize(first), crate::num::saturating_usize(last)))
}

/// How a grid is laid out: tiles to a row, and each row's height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLayout {
    /// How many tiles fit across a row (1 for a list).
    pub cols: usize,
    /// The height of one row of tiles in pixels, gaps included.
    pub row_height: f32,
}

/// Where a grid is scrolled to, as a place that outlasts its layout: the first tile of the row at the
/// top, plus how far into that row it's scrolled. A tab keeps this for when it's shown again.
/// A layout with no row height has no place: 0.
#[must_use]
pub fn place_of(top: f32, at: GridLayout) -> f32 {
    if at.row_height.is_nan() || at.row_height <= 0.0 {
        return 0.0;
    }
    let row = (top / at.row_height).floor();
    row * nearest_f32(at.cols.max(1)) + top / at.row_height - row
}

/// The scroll position of `place` (see `place_of`) in a grid laid out `at`.
#[must_use]
pub fn top_of(place: f32, at: GridLayout) -> f32 {
    let first = place.floor();
    ((first / nearest_f32(at.cols.max(1))).floor() + place - first) * at.row_height
}

/// Where a grid scrolls to when its layout changes under it (its tiles zoom, its pane narrows), so it
/// keeps its place: tile `keep` (the focused one, if there is one) stays about where it was if any of it
/// was on screen, whole if it fits; otherwise the tiles at the top stay at the top. `top` and `height`
/// are where the view was scrolled to and how tall it is, `rows` how many rows there are now.
#[must_use]
pub fn keep_place(was: GridLayout, now: GridLayout, top: f32, height: f32, rows: usize, keep: Option<usize>) -> f32 {
    // The kept tile, and how far down the view its row was, when any of it was on screen.
    let shown = keep.and_then(|kept| {
        let y = nearest_f32(kept / was.cols.max(1)) * was.row_height - top;
        (y < height && y + was.row_height > 0.0).then_some((kept, y))
    });
    let next = match shown {
        Some((kept, y)) => {
            // Its middle stays put, as far as the whole tile then fits.
            let at = (y + (was.row_height - now.row_height) / 2.0)
                .max(0.0)
                .min((height - now.row_height).max(0.0));
            nearest_f32(kept / now.cols.max(1)) * now.row_height - at
        }
        None => top_of(place_of(top, was), now),
    };
    next.min(nearest_f32(rows) * now.row_height - height).max(0.0)
}

/// The thumbnail size to ask for, in device pixels, for a square of `logical` pixels at the window's scale factor
/// `scale`: what the screen shows one to one, so it's sharp (rounded up to a multiple of 4, so a few sizes cover every
/// text size and scale).
#[must_use]
pub fn thumb_step(logical: f32, scale: f32) -> u32 {
    let px = (logical * scale - 0.01).ceil();
    let stepped = (px / 4.0).ceil() * 4.0;
    if stepped.is_nan() {
        return 16;
    }
    crate::num::saturating_u32(stepped.clamp(16.0, 1024.0))
}

/// How many tiles at least `tile` pixels wide fit across `width`: one at the least.
#[must_use]
pub fn grid_columns(width: f32, tile: f32) -> usize {
    if tile.is_nan() || tile <= 0.0 || width.is_nan() {
        return 1;
    }
    crate::num::saturating_usize((width / tile).floor().max(1.0))
}

/// A key that moves the cursor through items laid out in rows: a list, one item to a row, or a grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// To the next item, in reading order. Only in a grid: a list has nothing beside an item.
    Next,
    /// To the item before, in reading order. Only in a grid.
    Previous,
    /// A row up.
    Up,
    /// A row down; from above a short last row, to its last item.
    Down,
    /// A screen of rows up.
    PageUp,
    /// A screen of rows down.
    PageDown,
    /// To the first item.
    Home,
    /// To the last item.
    End,
}

/// Where `step` moves the cursor in `count` items laid out `cols` to a row (1 for the list), from item `at` (none
/// when nothing is focused), with `page` rows on screen. `None` when it moves nowhere: there are no items, or the
/// step is sideways in a list. With nothing focused, a step lands on the first item, End on the last and a page down
/// on the screen's last.
#[must_use]
pub fn grid_move(step: Move, at: Option<usize>, count: usize, cols: usize, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let cols = cols.max(1);
    let page = page.saturating_mul(cols);
    let to = match (step, at) {
        (Move::Next | Move::Previous, _) if cols == 1 => return None,
        (Move::End, _) => last,
        (Move::PageDown, None) => page.saturating_sub(1),
        // Home, and any other step with nothing focused, lands on the first item.
        (Move::Home, _) | (_, None) => 0,
        (Move::Next, Some(at)) => at.saturating_add(1),
        (Move::Previous, Some(at)) => at.saturating_sub(1),
        (Move::Up, Some(at)) => at.checked_sub(cols).unwrap_or(at),
        (Move::Down, Some(at)) => match at.checked_add(cols) {
            Some(below) if below <= last => below,
            // From above a short last row, to its last item.
            _ if at / cols < last / cols => last,
            _ => at,
        },
        (Move::PageUp, Some(at)) => at.saturating_sub(page),
        (Move::PageDown, Some(at)) => at.saturating_add(page),
    };
    Some(to.min(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: GridLayout = GridLayout {
        cols: 4,
        row_height: 100.0,
    };
    const BIG: GridLayout = GridLayout {
        cols: 2,
        row_height: 200.0,
    };

    fn mv(step: Move, at: Option<usize>, cols: usize, count: usize) -> Option<usize> {
        grid_move(step, at, count, cols, 2)
    }
    fn m4(step: Move, at: Option<usize>) -> Option<usize> {
        mv(step, at, 4, 10)
    }

    #[test]
    fn grid_move_left_and_right() {
        let got = [
            m4(Move::Next, Some(3)),
            m4(Move::Previous, Some(4)),
            m4(Move::Next, Some(9)),
            m4(Move::Previous, Some(0)),
        ];
        assert_eq!(got, [Some(4), Some(3), Some(9), Some(0)]);
    }

    #[test]
    fn grid_move_down_into_the_short_last_row() {
        let got = [
            m4(Move::Down, Some(1)),
            m4(Move::Down, Some(5)),
            m4(Move::Down, Some(6)),
            m4(Move::Down, Some(9)),
        ];
        assert_eq!(got, [Some(5), Some(9), Some(9), Some(9)]);
    }

    #[test]
    fn grid_move_up_and_from_nothing() {
        let got = [
            m4(Move::Up, Some(9)),
            m4(Move::Up, Some(2)),
            m4(Move::Down, None),
            m4(Move::Next, None),
        ];
        assert_eq!(got, [Some(5), Some(2), Some(0), Some(0)]);
    }

    #[test]
    fn grid_move_pages_home_end() {
        let got = [
            m4(Move::PageDown, Some(1)),
            m4(Move::PageDown, Some(4)),
            m4(Move::PageUp, Some(9)),
            m4(Move::Home, Some(6)),
            m4(Move::End, Some(2)),
        ];
        assert_eq!(got, [Some(9), Some(9), Some(1), Some(0), Some(9)]);
    }

    #[test]
    fn grid_move_list_is_one_column() {
        let got = [
            mv(Move::Next, Some(2), 1, 10),
            mv(Move::Down, Some(2), 1, 10),
            mv(Move::Up, Some(0), 1, 10),
            mv(Move::PageDown, None, 1, 10),
        ];
        assert_eq!(got, [None, Some(3), Some(0), Some(1)]);
    }

    #[test]
    fn grid_move_nothing_to_move_in() {
        assert_eq!(grid_move(Move::Down, None, 0, 4, 2), None);
    }

    #[test]
    fn grid_columns_fit_at_least_one() {
        assert_eq!(
            [
                grid_columns(1000.0, 120.0),
                grid_columns(100.0, 120.0),
                grid_columns(0.0, 120.0)
            ],
            [8, 1, 1]
        );
    }

    #[test]
    fn thumb_step_asks_in_device_pixels() {
        let got = [
            thumb_step(96.0, 1.0),
            thumb_step(96.0, 1.25),
            thumb_step(96.0, 1.5),
            thumb_step(16.0, 1.25),
            thumb_step(14.0, 1.75),
            thumb_step(900.0, 2.0),
            thumb_step(4.0, 1.0),
        ];
        assert_eq!(got, [96, 120, 144, 20, 28, 1024, 16]);
    }

    #[test]
    fn zoom_tiles_steps_and_stops_at_the_ends() {
        let got = [
            zoom_tiles("medium", 1),
            zoom_tiles("medium", -1),
            zoom_tiles("small", -1),
            zoom_tiles("huge", 1),
            zoom_tiles("small", 3),
            zoom_tiles("huge", -9),
        ];
        let want = [
            TileSize::Large,
            TileSize::Small,
            TileSize::Small,
            TileSize::Huge,
            TileSize::XLarge,
            TileSize::Small,
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn zoom_tiles_unknown_size_is_medium() {
        assert_eq!(
            [zoom_tiles("enormous", 0), zoom_tiles("enormous", 1)],
            [TileSize::Medium, TileSize::Large]
        );
    }

    #[test]
    fn tile_layout_medium_is_the_original_tile() {
        assert_eq!(
            tile_layout(16.0, "medium"),
            GridTile {
                width: 120.0,
                height: 164.0,
                thumb: 96.0,
                pad: 8.0
            }
        );
    }

    #[test]
    fn a_tile_without_a_name_is_as_wide_and_not_as_tall() {
        let named = tile_layout(16.0, "medium");
        let bare = named.without_name(16.0);
        assert_eq!(
            (bare.width, bare.thumb, bare.pad),
            (named.width, named.thumb, named.pad)
        );
        assert_eq!(bare.height, 118.0);
    }

    #[test]
    fn tile_layout_rounds_like_js() {
        let (a, b) = (tile_layout(14.0, "medium"), tile_layout(18.0, "medium"));
        assert_eq!([a.width, a.height, b.height], [105.0, 144.0, 185.0]);
    }

    #[test]
    fn tile_layout_other_sizes() {
        assert_eq!(
            tile_layout(16.0, "small"),
            GridTile {
                width: 88.0,
                height: 132.0,
                thumb: 64.0,
                pad: 8.0
            }
        );
        assert_eq!(
            tile_layout(16.0, "huge"),
            GridTile {
                width: 280.0,
                height: 324.0,
                thumb: 256.0,
                pad: 8.0
            }
        );
        assert_eq!(tile_layout(16.0, "?"), tile_layout(16.0, "medium"));
    }

    #[test]
    fn keep_place_focused_tile_stays_put() {
        // The focused tile (5, in the second row: its middle 150 px down) stays where it was.
        assert_eq!(keep_place(SMALL, BIG, 0.0, 300.0, 10, Some(5)), 2.0 * 200.0 - 50.0);
        // Zoomed out again, it stays put too.
        assert_eq!(keep_place(BIG, SMALL, 350.0, 300.0, 3, Some(5)), 0.0);
    }

    #[test]
    fn keep_place_off_screen_keeps_the_top() {
        assert_eq!(keep_place(SMALL, BIG, 250.0, 300.0, 10, Some(40)), (4.0 + 0.5) * 200.0);
        assert_eq!(keep_place(SMALL, BIG, 250.0, 300.0, 10, None), 900.0);
    }

    #[test]
    fn keep_place_tall_tiles_and_the_ends() {
        let one = GridLayout {
            cols: 1,
            row_height: 500.0,
        };
        assert_eq!(keep_place(SMALL, one, 0.0, 300.0, 40, Some(2)), 2.0 * 500.0);
        assert_eq!(keep_place(SMALL, BIG, 0.0, 300.0, 2, Some(5)), 100.0);
        assert_eq!(keep_place(BIG, SMALL, 900.0, 300.0, 3, None), 0.0);
    }

    #[test]
    fn place_of_and_top_of_outlast_a_zoom() {
        let five = GridLayout {
            cols: 5,
            row_height: 100.0,
        };
        let got = [
            place_of(250.0, SMALL),
            top_of(place_of(250.0, SMALL), SMALL),
            top_of(8.5, BIG),
            top_of(8.5, five),
            place_of(0.0, BIG),
        ];
        assert_eq!(got, [8.5, 250.0, 900.0, 150.0, 0.0]);
    }

    fn pt(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    #[test]
    fn marquee_hits_in_a_list() {
        let hit = |a, b, count| marquee_hits(a, b, count, 28.0, 1, 0.0, 0.0);
        assert_eq!(hit(pt(10.0, 5.0), pt(300.0, 70.0), 10), [0, 1, 2]);
        // Dragged up and left.
        assert_eq!(hit(pt(300.0, 70.0), pt(10.0, 5.0), 10), [0, 1, 2]);
        // Past the end, the last rows.
        assert_eq!(hit(pt(0.0, 250.0), pt(0.0, 9000.0), 10), [8, 9]);
        // Only in the empty part below them, none.
        assert_eq!(hit(pt(0.0, 300.0), pt(50.0, 400.0), 10), Vec::<usize>::new());
        assert_eq!(hit(pt(0.0, 0.0), pt(0.0, 0.0), 0), Vec::<usize>::new());
        // The first and last line alone say the same, with no list made.
        for (a, b, count) in [
            (pt(10.0, 5.0), pt(300.0, 70.0), 10),
            (pt(300.0, 70.0), pt(10.0, 5.0), 10),
            (pt(0.0, 250.0), pt(0.0, 9000.0), 10),
            (pt(0.0, 300.0), pt(50.0, 400.0), 10),
            (pt(0.0, -40.0), pt(0.0, 30.0), 10),
            (pt(0.0, 0.0), pt(0.0, 0.0), 0),
        ] {
            let lines: Vec<usize> = marquee_lines(a, b, count, 28.0)
                .into_iter()
                .flat_map(|(first, last)| first..=last)
                .collect();
            assert_eq!(lines, hit(a, b, count));
        }
        assert_eq!(marquee_lines(pt(0.0, 0.0), pt(0.0, 50.0), 10, 0.0), None);
    }

    #[test]
    fn marquee_hits_in_a_grid() {
        // 4 columns, 100 px each inside 8 px of padding, 120 px rows, 10 tiles: the second and third
        // columns of the first two rows, and none past the last tile.
        let hit = |a, b| marquee_hits(a, b, 10, 120.0, 4, 416.0, 8.0);
        assert_eq!(hit(pt(120.0, 10.0), pt(290.0, 130.0)), [1, 2, 5, 6]);
        assert_eq!(hit(pt(0.0, 250.0), pt(416.0, 260.0)), [8, 9]);
    }
}
