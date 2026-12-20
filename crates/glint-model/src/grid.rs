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
    /// A 16 rem thumbnail.
    Huge,
    /// A 24 rem thumbnail.
    Enormous,
    /// The biggest tiles: a 32 rem thumbnail.
    Gigantic,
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
            TileSize::Enormous => "enormous",
            TileSize::Gigantic => "gigantic",
        }
    }

    /// The square its thumbnail fits in, in rem, as `TILE_SIZES` has it.
    fn rem(self) -> f32 {
        TILE_SIZES[tile_index(self.as_str())].rem
    }
}

/// A row of `TILE_SIZES`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TileSpec {
    /// Which size this row is.
    pub size: TileSize,
    /// The name shown to the user for this size, in English (the UI translates it).
    pub label: &'static str,
    /// The square each thumbnail fits in, in rem, where a whole number of tiles fills the row. Elsewhere it is the
    /// nearest to this that does ([`GridRoom::fit`]). At the usual 16 px text, 1 rem is 16 px.
    pub rem: f32,
}

/// The grid's tile sizes, smallest first: the square each thumbnail fits in, in rem (it scales with the text size).
pub const TILE_SIZES: [TileSpec; 7] = [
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
    TileSpec {
        size: TileSize::Enormous,
        label: crate::english!("Enormous"),
        rem: 24.0,
    },
    TileSpec {
        size: TileSize::Gigantic,
        label: crate::english!("Gigantic"),
        rem: 32.0,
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

/// A grid tile's measurements, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridTile {
    /// A tile's width: its share of the row.
    pub width: f32,
    /// A tile's height.
    pub height: f32,
    /// The square its thumbnail or icon fits in.
    pub thumb: f32,
}

/// The room a pane has for its grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridRoom {
    /// How wide a row is, in pixels, the space at either end of it included.
    pub width: f32,
    /// How tall the view is, where that is known.
    pub height: Option<f32>,
    /// The pixels of one rem.
    pub rem: f32,
    /// The screen's pixels to one of these.
    pub scale: f32,
    /// Whether a name stands under every picture.
    pub names: bool,
}

/// A grid's tiles, as they fill the room there is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridFit {
    /// How many stand in a row.
    pub cols: usize,
    /// One of them.
    pub tile: GridTile,
}

impl GridRoom {
    /// The space at either end of a row, in pixels.
    #[must_use]
    pub fn pad(&self) -> f32 {
        self.rem * 0.5
    }

    /// Tiles of `size` in this room. As many go to a row as bring their pictures nearest to that size, and the pictures
    /// then fill the row: they grow or shrink a little, so that all that is empty between them is their margins, the
    /// same at every size. One never grows past what is in view at once with its name, or past the largest thumbnail.
    #[must_use]
    pub fn fit(&self, size: TileSize) -> GridFit {
        // Beside a picture: its tile's margins, border and padding.
        let beside = self.rem * 1.5;
        // Above and under it: the same, with two lines for the name and one for the size, or without names as much
        // under it as above it.
        let above_and_under = if self.names {
            self.rem * 4.25
        } else {
            self.rem * 1.25 + 2.0
        };
        let in_view = self.height.map_or(f32::MAX, |height| height - above_and_under);
        let most = in_view.min(nearest_f32(LARGEST_THUMB) / self.scale).max(self.rem);
        let row = (self.width - 2.0 * self.pad()).max(0.0);
        let cols = columns(row, (self.rem * size.rem()).min(most) + beside);
        let width = row / nearest_f32(cols);
        let thumb = whole_step((width - beside).min(most), self.scale);
        GridFit {
            cols,
            tile: GridTile {
                width,
                height: (thumb + above_and_under).round(),
                thumb,
            },
        }
    }

    /// The size `steps` up from `size` (down when negative), as far as the smallest and the biggest. Only the sizes that
    /// look different here count as steps: in a narrow pane two of them can come to the same tiles.
    #[must_use]
    pub fn zoom(&self, size: TileSize, steps: i64) -> TileSize {
        let mut at = size;
        for _ in 0..steps.unsigned_abs() {
            let shown = self.fit(at);
            let next = |from: TileSize| {
                let to = zoom_tiles(from.as_str(), steps.signum());
                (to != from).then_some(to)
            };
            let Some(seen) = std::iter::successors(next(at), |to| next(*to)).find(|to| self.fit(*to) != shown) else {
                break;
            };
            at = seen;
        }
        at
    }
}

/// `side` pixels, less what makes it no whole step of the sizes thumbnails are asked for at ([`thumb_step`]), so that a
/// picture is drawn one pixel of it to one of the screen's.
fn whole_step(side: f32, scale: f32) -> f32 {
    // A hair more, so that a size that is a whole step already isn't taken for a little less by its rounding.
    ((side * scale + 0.01) / 4.0).floor().max(4.0) * 4.0 / scale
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

/// The largest thumbnail there is, in the screen's pixels: what Windows makes one of at the most.
pub const LARGEST_THUMB: u32 = 1024;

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
    crate::num::saturating_u32(stepped.clamp(16.0, nearest_f32(LARGEST_THUMB)))
}

/// The sizes icons are drawn for, in pixels. Shown at one of them, an icon is as its maker drew it.
const ICON_SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// How large a program's own icon is in the square of a thumbnail of `thumb` device pixels ([`thumb_step`]): three
/// quarters of it, as tall as Glint's own picture of a file stands there, or the nearest size icons are drawn for when
/// that is no more than an eighth away, so that few are scaled and blurred.
#[must_use]
pub fn icon_size(thumb: u32) -> u32 {
    let wanted = (thumb.min(LARGEST_THUMB) * 3).div_ceil(4);
    ICON_SIZES
        .into_iter()
        .min_by_key(|size| size.abs_diff(wanted))
        .filter(|size| size.abs_diff(wanted) * 8 <= wanted)
        .unwrap_or_else(|| wanted.max(ICON_SIZES[0]))
}

/// How many tiles go across `width` so that each comes nearest to `tile` pixels: one at the least.
fn columns(width: f32, tile: f32) -> usize {
    if tile.is_nan() || tile <= 0.0 || width.is_nan() {
        return 1;
    }
    crate::num::saturating_usize((width / tile).round().max(1.0))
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
    fn columns_are_the_nearest_whole_number_and_at_least_one() {
        let got = [1000.0, 1030.0, 100.0, 0.0, f32::NAN].map(|width| columns(width, 120.0));
        assert_eq!(got, [8, 9, 1, 1, 1]);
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
    fn an_icon_comes_at_a_size_icons_are_drawn_for() {
        // In the list's rows at 100%, 125%, 150%, 175%, 200% and 300%.
        let rows = [1.0, 1.25, 1.5, 1.75, 2.0, 3.0].map(|scale| icon_size(thumb_step(20.0, scale)));
        assert_eq!(rows, [16, 20, 24, 24, 32, 48]);
        // In tiles of 4, 6, 8, 12 and 24 rem, and the smallest ones at 125%.
        assert_eq!([64, 96, 128, 192, 384, 80].map(icon_size), [48, 64, 96, 128, 256, 64]);
        // None is near: three quarters of the square.
        assert_eq!([104, 256, 512].map(icon_size), [78, 192, 384]);
        // Never smaller than an icon is, and always inside its square.
        assert_eq!([0, 16, u32::MAX].map(icon_size), [16, 16, 768]);
        assert!((16..=LARGEST_THUMB).all(|thumb| icon_size(thumb) <= thumb));
    }

    #[test]
    fn zoom_tiles_steps_and_stops_at_the_ends() {
        let got = [
            zoom_tiles("medium", 1),
            zoom_tiles("medium", -1),
            zoom_tiles("small", -1),
            zoom_tiles("gigantic", 1),
            zoom_tiles("small", 3),
            zoom_tiles("gigantic", -9),
        ];
        let want = [
            TileSize::Large,
            TileSize::Small,
            TileSize::Small,
            TileSize::Gigantic,
            TileSize::XLarge,
            TileSize::Small,
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn zoom_tiles_unknown_size_is_medium() {
        assert_eq!(
            [zoom_tiles("boundless", 0), zoom_tiles("boundless", 1)],
            [TileSize::Medium, TileSize::Large]
        );
    }

    /// A room `width` pixels wide and as tall as need be, at 16 px text on a screen that isn't scaled.
    fn room(width: f32) -> GridRoom {
        GridRoom {
            width,
            height: None,
            rem: 16.0,
            scale: 1.0,
            names: true,
        }
    }

    #[test]
    fn a_row_of_a_whole_number_of_tiles_has_them_at_their_size() {
        // Ten across, between 8 px at either end.
        let tile = |size: TileSize, width: f32| {
            let fit = room(width * 10.0 + 16.0).fit(size);
            assert_eq!(fit.cols, 10, "{size:?}");
            [fit.tile.width, fit.tile.height, fit.tile.thumb]
        };
        assert_eq!(tile(TileSize::Small, 88.0), [88.0, 132.0, 64.0]);
        assert_eq!(tile(TileSize::Medium, 120.0), [120.0, 164.0, 96.0]);
        assert_eq!(tile(TileSize::Huge, 280.0), [280.0, 324.0, 256.0]);
        assert_eq!(tile(TileSize::Gigantic, 536.0), [536.0, 580.0, 512.0]);
    }

    #[test]
    fn between_the_pictures_there_is_only_their_margin_whatever_the_width() {
        for width in (200u16..3000).map(f32::from) {
            for spec in TILE_SIZES {
                let GridFit { cols, tile } = room(width).fit(spec.size);
                let filled = tile.width * nearest_f32(cols);
                assert!((filled - (width - 16.0)).abs() < 0.1, "{filled} of {width}");
                // Less than a step of the thumbnails' sizes more than the margin itself.
                let beside = tile.width - tile.thumb;
                assert!((23.9..28.0).contains(&beside), "{beside} at {width}, {:?}", spec.size);
                // And each is about as big as its size says, the nearer the more there are.
                let meant = spec.rem * 16.0 + 24.0;
                let off = (tile.width / meant - 1.0).abs();
                let most = 0.501 / nearest_f32(cols);
                assert!(cols == 1 || off < most, "{off} with {cols} at {width}, {:?}", spec.size);
            }
        }
    }

    #[test]
    fn a_picture_is_a_whole_number_of_thumbnail_steps_on_any_screen() {
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 3.0] {
            for width in (300u16..1500).step_by(7).map(f32::from) {
                for spec in TILE_SIZES {
                    let room = GridRoom { scale, ..room(width) };
                    let drawn = room.fit(spec.size).tile.thumb * scale;
                    let asked = thumb_step(room.fit(spec.size).tile.thumb, scale);
                    assert!(
                        (nearest_f32(asked) - drawn).abs() < 0.01,
                        "{drawn} drawn and {asked} asked for at {width}, scale {scale}"
                    );
                    assert!(asked <= LARGEST_THUMB);
                }
            }
        }
    }

    #[test]
    fn a_tile_is_never_taller_than_the_view() {
        let low = |width: f32, height: f32| GridRoom {
            height: Some(height),
            ..room(width)
        };
        // One picture to a row: as large as the view holds with its name, and not as wide as the row.
        let one = low(600.0, 500.0).fit(TileSize::Gigantic);
        assert_eq!((one.cols, one.tile.thumb, one.tile.height), (1, 432.0, 500.0));
        // A wider row has more of them instead of wider gaps.
        let two = low(900.0, 500.0).fit(TileSize::Gigantic);
        assert_eq!((two.cols, two.tile.thumb), (2, 416.0));
        // What fits anyway is as it was, and a view with no height to speak of still has tiles.
        assert_eq!(low(900.0, 500.0).fit(TileSize::Large), room(900.0).fit(TileSize::Large));
        assert_eq!(low(900.0, 10.0).fit(TileSize::Small).tile.thumb, 16.0);
    }

    #[test]
    fn a_tile_without_a_name_is_as_wide_and_not_as_tall() {
        let named = room(1216.0).fit(TileSize::Medium);
        let bare = GridRoom {
            names: false,
            ..room(1216.0)
        }
        .fit(TileSize::Medium);
        assert_eq!(
            (bare.cols, bare.tile.width, bare.tile.thumb),
            (named.cols, named.tile.width, named.tile.thumb)
        );
        assert_eq!((named.tile.height, bare.tile.height), (164.0, 118.0));
    }

    #[test]
    fn a_zoom_steps_over_the_sizes_that_look_the_same() {
        let cols = |room: GridRoom| TILE_SIZES.map(|spec| room.fit(spec.size).cols);
        let narrow = room(520.0);
        assert_eq!(cols(narrow), [6, 4, 3, 2, 2, 1, 1]);
        let got = [
            narrow.zoom(TileSize::Large, 1),
            narrow.zoom(TileSize::XLarge, 1),
            narrow.zoom(TileSize::Enormous, 1),
            narrow.zoom(TileSize::Gigantic, -1),
            narrow.zoom(TileSize::Huge, -1),
            narrow.zoom(TileSize::Small, 4),
            narrow.zoom(TileSize::Gigantic, -99),
            narrow.zoom(TileSize::Huge, 0),
        ];
        let want = [
            TileSize::XLarge,
            TileSize::Enormous,
            TileSize::Enormous,
            TileSize::Huge,
            TileSize::Large,
            TileSize::Enormous,
            TileSize::Small,
            TileSize::Huge,
        ];
        assert_eq!(got, want);
        // With room for all of them each is a step, as it is where the room isn't known.
        let wide = room(1900.0);
        assert_eq!(cols(wide), [21, 16, 12, 9, 7, 5, 4]);
        for spec in TILE_SIZES {
            for steps in -7..=7 {
                let size = spec.size;
                assert_eq!(
                    wide.zoom(size, steps),
                    zoom_tiles(size.as_str(), steps),
                    "{size:?} {steps}"
                );
            }
        }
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
