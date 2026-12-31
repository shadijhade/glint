//! The Photos view: pictures and videos side by side, each whole and in its own shape ([`wall`](glint_model::wall)).
//!
//! What shape one has is said by the file, or else by its thumbnail. Both are read a moment after the folder was, and only
//! for what is in view or near it, so photos are laid out by what is known, and again whenever more is. What one looks at
//! stays where it is meanwhile.

use super::thumbnail::{Look, Thumbnails};
use super::{FileGrid, Held, Measured, PaneView, Tiling, tile};
use crate::components::file_list::ROW_HEIGHT;
use crate::components::row_facts::{Media, MediaState, RowFacts, Want as FactsWant};
use crate::explorer::Rows;
use crate::kit::prelude::*;
use glint_model::entries::FileEntry;
use glint_model::file_types::is_picture_or_video;
use glint_model::grid::{GridRoom, GridTile};
use glint_model::groups::GroupHeader;
use glint_model::num::nearest_f32;
use glint_model::tiling::Items;
use glint_model::wall::{Cell, Shape, Wall, WallRoom};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long the photos of a folder just opened show nothing while their shapes are read. Most of them are read by then, so
/// one doesn't see them take another shape and move the others.
const WAIT: Duration = Duration::from_millis(150);

/// How many shapes are kept. Beyond, only what is in view is looked up again.
const MOST_KNOWN: usize = 50_000;

/// A view that is off by less is where it was: some of the screen's pixels, which rounding leaves.
const NEAR: f32 = 1.;

/// How sure the shape of an item is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sure {
    /// It is taken for a usual one.
    #[default]
    No,
    /// The file says so.
    Said,
    /// Its thumbnail has it: nothing knows it better.
    Seen,
    /// It is no picture: a folder, or a file that is shown by an icon.
    Plain,
}

/// What the photos of a grid are laid out by, and how they are laid out.
#[derive(Default)]
pub(super) struct Photos {
    /// Which rows they are ([`Rows::id`]) and how those are folded ([`Rows::layout`]), the shape of each, and how sure that
    /// is.
    rows: Option<(u64, u64)>,
    shapes: Vec<Shape>,
    sure: Vec<Sure>,
    /// The items that begin a row of their own ([`breaks_of`]).
    breaks: Vec<usize>,
    /// The titles of the groups that they are in, and how high one is.
    headers: Vec<GroupHeader>,
    title: f32,
    /// The shapes that were learnt, by the item they are of ([`version_of`]), for when the rows are others.
    known: HashMap<u64, (Shape, Sure)>,
    wall: Arc<Wall>,
    /// The wall in its groups.
    tiling: Tiling,
    /// How often they were laid out anew.
    laid: u64,
    /// What stays where it is, and where the view was for that. As long as the view is there nothing drifts, however often
    /// they are laid out anew.
    held: Option<(Held, f32)>,
    /// Where the view was when shapes were looked up for it last.
    looked: f32,
    /// When they were first laid out in this place, whether they show nothing yet, and what wakes the view after that.
    since: Option<Instant>,
    waits: bool,
    wakes: Option<Task<()>>,
    /// The items that the files were last asked about, so a frame with the same ones asks nothing.
    asked: Option<(u64, Items)>,
    /// How far along the rows the arrow keys go up and down, from the item that they came to last.
    along: Option<(PathBuf, f32)>,
}

impl Photos {
    /// Another view takes the place of this one. Only what was learnt stays, for when it is back.
    pub(super) fn pause(&mut self) {
        *self = Photos {
            known: std::mem::take(&mut self.known),
            ..Photos::default()
        };
    }

    /// How often they were laid out anew.
    pub(super) fn laid(&self) -> u64 {
        self.laid
    }

    /// Whether they show nothing yet: their shapes are being read.
    pub(super) fn waits(&self) -> bool {
        self.waits
    }

    /// Something was read of the files: what is still missing is asked for again.
    pub(super) fn ask_again(&mut self) {
        self.asked = None;
    }

    /// How far along the rows the arrow keys go up and down from the item at `focus`, if they came to it that way.
    pub(super) fn along(&self, focus: Option<&Path>) -> Option<f32> {
        let (path, along) = self.along.as_ref()?;
        (Some(path.as_path()) == focus).then_some(*along)
    }

    /// The arrow keys came to the item at `path`, and go on up and down `along` the rows.
    pub(super) fn goes_along(&mut self, path: &Path, along: Option<f32>) {
        self.along = along.map(|along| (path.to_path_buf(), along));
    }

    /// Takes over `rows`, each item in the shape that it is known to have, in groups under titles that are `title` high.
    /// Whether they were others, or folded otherwise.
    fn take_rows(&mut self, rows: &Rows, title: f32) -> bool {
        let is_same_title = self.title.to_bits() == title.to_bits();
        let now = (rows.id(), rows.layout());
        let was = self.rows.replace(now);
        if was == Some(now) && is_same_title {
            return false;
        }
        self.title = title;
        self.headers = rows.headers().to_vec();
        if was.is_some_and(|(id, _)| id == rows.id()) {
            return true;
        }
        let shape_of = |entry: &FileEntry| match self.known.get(&version_of(entry)).filter(|_| !entry.dir) {
            Some(known) => *known,
            None if entry.dir => (Shape::SQUARE, Sure::Plain),
            None if is_picture_or_video(entry) => (Shape::USUAL, Sure::No),
            None => (Shape::SQUARE, Sure::No),
        };
        (self.shapes, self.sure) = rows.iter().map(shape_of).unzip();
        self.breaks = breaks_of(rows);
        true
    }

    fn lay(&mut self, room: WallRoom) {
        self.wall = Arc::new(Wall::of(&self.shapes, &self.breaks, room, Some(&self.wall)));
        self.tiling = Tiling::Wall(self.wall.clone()).in_groups(&self.headers, self.title);
        self.laid += 1;
    }

    /// Looks up the shapes of `items` that aren't seen yet, in a view that has `room`. Whether one is another than it was
    /// taken for.
    fn learn(
        &mut self,
        items: &Items,
        pane: &PaneView,
        room: &GridRoom,
        facts: &RowFacts,
        thumbs: &Thumbnails,
    ) -> bool {
        let mut is_new = false;
        for i in items.iter() {
            if !matches!(self.sure.get(i), Some(Sure::No | Sure::Said)) {
                continue;
            }
            let Some(entry) = pane.rows.get(i) else { continue };
            let square = square_in(&self.wall, room, i, entry).unwrap_or_default();
            let said = facts.media_of(&pane.view_key, entry);
            let Some((shape, sure)) = shape_of(entry, (square, room.scale), said, thumbs) else {
                continue;
            };
            // A file says it exactly, and a small thumbnail does not.
            let stays = self.sure[i] == Sure::Said && self.shapes[i].is_near(shape);
            if !stays {
                is_new |= self.shapes[i] != shape;
                self.shapes[i] = shape;
            }
            self.sure[i] = sure;
            // An icon may give way to a picture, once the file is on this PC.
            if sure == Sure::Plain {
                continue;
            }
            if self.known.len() >= MOST_KNOWN {
                self.known.clear();
            }
            self.known.insert(version_of(entry), (self.shapes[i], sure));
        }
        is_new
    }
}

/// The shape of `entry`, as far as it is known: that of its thumbnail, which is asked for at `square` on a screen of
/// `scale`, or else what the file has `said`.
fn shape_of(
    entry: &FileEntry,
    (square, scale): (f32, f32),
    said: MediaState<'_>,
    thumbs: &Thumbnails,
) -> Option<(Shape, Sure)> {
    match thumbs.look(entry, square, scale) {
        Look::Picture(drawn) | Look::StandIn(drawn) if !drawn.icon => {
            Some((Shape::of(drawn.width, drawn.height)?, Sure::Seen))
        }
        Look::Icon if !thumbs.has_none(entry, square, scale) => {
            let MediaState::Said(facts) = said else { return None };
            let (width, height) = (nearest_f32(facts.width?), nearest_f32(facts.height?));
            Some((Shape::of(width, height)?, Sure::Said))
        }
        _ => Some((Shape::SQUARE, Sure::Plain)),
    }
}

/// Which file `entry` is, as it is now, for what is known of it.
fn version_of(entry: &FileEntry) -> u64 {
    let mut hasher = DefaultHasher::new();
    (&entry.path, entry.modified, entry.size).hash(&mut hasher);
    hasher.finish()
}

/// The items that begin a row of their own, in order: the first of each group, and in it where the files begin that come
/// after the folders, or the folders after the files. Not where they are mixed.
fn breaks_of(rows: &Rows) -> Vec<usize> {
    let split = |items: Range<usize>| {
        let mut kinds = items.clone().filter_map(|at| rows.get(at)).map(|entry| entry.dir);
        let first = kinds.next()?;
        let more = kinds.position(|kind| kind != first)?;
        (!kinds.any(|kind| kind == first)).then_some(items.start + more + 1)
    };
    if rows.headers().is_empty() {
        return split(0..rows.len()).into_iter().collect();
    }
    let of_group = |header: &GroupHeader| [Some(header.first), split(header.first..header.first + header.count)];
    rows.headers().iter().flat_map(of_group).flatten().collect()
}

/// Whether `cell` has the shape that what is no photo has.
fn is_square(cell: &Cell) -> bool {
    (cell.width - cell.height).abs() < 2.
}

/// The tile in `cell` of a view in `room`. That of a folder is like the grid's.
pub(super) fn tile_in(room: &GridRoom, cell: &Cell) -> GridTile {
    // Its pixels are whole ones, so some are a pixel wider than others: their pictures are not.
    let across = if is_square(cell) { cell.height } else { cell.width };
    GridTile {
        width: cell.width,
        ..room.tile_in(across, cell.height)
    }
}

/// The square that the picture of `entry` is asked for at, as item `i` of `tiling`, where tiles that are all alike have
/// `even`.
pub(super) fn square_of(tiling: &Tiling, room: &GridRoom, even: f32, i: usize, entry: &FileEntry) -> f32 {
    let wall = tiling.wall();
    wall.and_then(|wall| square_in(wall, room, i, entry)).unwrap_or(even)
}

/// Whether `entry` is shown by an icon in its `cell`. A document has the shape of its page as soon as that is known.
fn has_icon(cell: &Cell, entry: &FileEntry) -> bool {
    is_square(cell) && !is_picture_or_video(entry)
}

/// The square that the picture of `entry` is asked for at, which is item `i` of `wall` in a view that has `room`.
fn square_in(wall: &Wall, room: &GridRoom, i: usize, entry: &FileEntry) -> Option<f32> {
    let cell = wall.cell(i)?;
    Some(if has_icon(&cell, entry) {
        tile_in(room, &cell).thumb
    } else {
        wall.room().square(&cell)
    })
}

/// The square that has the picture of `entry` in its middle, which is item `i` of `wall` in a view that has `room`: how far
/// down its cell that begins, and its side.
pub(super) fn picture_in(room: &GridRoom, wall: &Wall, i: usize, entry: &FileEntry) -> Option<(f32, f32)> {
    let cell = wall.cell(i)?;
    Some(if has_icon(&cell, entry) {
        (tile::picture_top(room.rem), tile_in(room, &cell).thumb)
    } else {
        square_round((cell.width, cell.height), wall.room().inset())
    })
}

/// The square round a photo that has `inset` about it in its cell, which is `wide` and `high`: how far down the cell it
/// begins, and its side.
pub(super) fn square_round((wide, high): (f32, f32), inset: f32) -> (f32, f32) {
    let side = wide.max(high) - 2. * inset;
    ((high - side) / 2., side)
}

impl FileGrid {
    /// Lays the photos of `pane` out in `room` for a view `view` high, by the shapes that are known by now. Also says what
    /// stays where it is, where they are laid out otherwise than they were last.
    pub(super) fn lay_photos(
        &mut self,
        pane: &PaneView,
        room: &GridRoom,
        view: f32,
        cx: &mut Context<Self>,
    ) -> (Tiling, WallRoom, Option<Held>) {
        let is_placed = self.is_placed(pane);
        let wall_room = room.wall(pane.tile_size);
        let held = self.held_photos(pane, &wall_room, view);
        if !is_placed || self.photos.shapes.is_empty() {
            self.photos.since = Some(cx.background_executor().now());
        }
        if self.photos.take_rows(&pane.rows, title_height(room)) || *self.photos.wall.room() != wall_room {
            self.photos.lay(wall_room);
        }
        self.learn_around(pane, room, held, view, cx);
        let tiling = self.photos.tiling.clone();
        let was = self.metrics.as_ref().filter(|_| is_placed);
        let is_same = was.is_some_and(|was| was.tiling.is_laid_as(&tiling));
        (tiling, wall_room, held.filter(|_| !is_same))
    }

    /// What stays where it is in the view while the photos of `pane` are laid out in `room`: the focused one, or what
    /// is at the top. None where the view stays as far down as it is, whatever comes to be there: the rows are in
    /// another order.
    fn held_photos(&self, pane: &PaneView, room: &WallRoom, view: f32) -> Option<Held> {
        let (Some(was), Some(old), true) = (&self.metrics, &self.drawn, self.is_placed(pane)) else {
            return Some(Held::at(pane.saved));
        };
        let top = self.scroll_top();
        let is_same_room = was.tiling.wall().is_some_and(|wall| wall.room() == room);
        // One who is at the top stays there, and sees what comes in there.
        if is_same_room && top < NEAR {
            return Some(Held::Top(0, 0.));
        }
        let is_same = old.id() == pane.rows.id();
        let kept = self.photos.held.filter(|(_, there)| (there - top).abs() < NEAR);
        if let Some((held, _)) = kept.filter(|_| is_same && is_same_room) {
            return Some(held);
        }
        let focus = Self::focus_index(old, &pane.selection);
        let held = if is_same_room {
            held_in(&was.tiling, top, view, focus)
        } else {
            was.tiling.held(top, view, focus)
        };
        self.held_among(held, old, pane)
    }

    /// `held`, which is one of the rows `old`, among those of `pane`. None where they are in another order.
    pub(super) fn held_among(&self, held: Held, old: &Rows, pane: &PaneView) -> Option<Held> {
        if old.id() == pane.rows.id() {
            return Some(held);
        }
        // Another item came or went: the one that is held may be another one in number.
        let now = |item: usize| {
            let entry = old.get(item).filter(|_| self.settle.order == Some(pane.sort))?;
            pane.rows.position_of(&entry.path)
        };
        Some(match held {
            Held::Middle(item, middle) => Held::Middle(now(item)?, middle),
            Held::Top(item, share) => Held::Top(now(item)?, share),
        })
    }

    /// Lays the photos out by the shapes of what is in view and a screen around it, with `held` where it was. As that brings
    /// others into view, it goes on until there is nothing more to learn there.
    fn learn_around(
        &mut self,
        pane: &PaneView,
        room: &GridRoom,
        held: Option<Held>,
        view: f32,
        cx: &mut Context<Self>,
    ) {
        let (tiling, near) = loop {
            let tiling = self.photos.tiling.clone();
            let top = held.map_or_else(|| self.scroll_top(), |held| tiling.top_with(held, view));
            self.photos.looked = top;
            let near = tiling.items_in(tiling.lines_in(top - view, view * 3.));
            // Those that are laid out with them: they would all move by one's shape.
            let with = near
                .pieces()
                .iter()
                .map(|piece| self.photos.wall.laid_with(piece.clone()));
            let near = Items::of(with);
            let (facts, thumbs) = (self.facts.read(cx), self.thumbs.read(cx));
            if !self.photos.learn(&near, pane, room, facts, thumbs) {
                break (tiling, near);
            }
            let wall_room = *self.photos.wall.room();
            self.photos.lay(wall_room);
        };
        let in_view = tiling.items_in(tiling.lines_in(self.photos.looked, view));
        self.wait_for_shapes(pane, &in_view, cx);
        self.ask_files(pane, &near, in_view.iter().next().unwrap_or_default(), cx);
    }

    /// For the first moment in a folder, photos `in_view` whose shapes aren't known wait for them. Not where they fly in
    /// from another view, which had them on screen.
    fn wait_for_shapes(&mut self, pane: &PaneView, in_view: &Items, cx: &mut Context<Self>) {
        let now = cx.background_executor().now();
        let since = self.photos.since.map(|since| now.saturating_duration_since(since));
        let left = since
            .and_then(|since| WAIT.checked_sub(since))
            .filter(|left| !left.is_zero() && self.morph.is_none());
        let photos = &mut self.photos;
        let is_unknown =
            |i: usize| photos.sure.get(i) == Some(&Sure::No) && pane.rows.get(i).is_some_and(is_picture_or_video);
        photos.waits = left.is_some() && in_view.iter().any(is_unknown);
        match left.filter(|_| photos.waits) {
            Some(left) if photos.wakes.is_none() => {
                photos.wakes = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(left).await;
                    this.update(cx, |this, cx| {
                        this.photos.wakes = None;
                        cx.notify();
                    })
                    .ok();
                }));
            }
            Some(_) => {}
            None => photos.wakes = None,
        }
    }

    /// Asks what the photos and videos among the items `near` the view say of themselves, the ones from `first` on before
    /// the others: which shape they have, and how long a video is.
    fn ask_files(&mut self, pane: &PaneView, near: &Items, first: usize, cx: &mut Context<Self>) {
        let asks = Some((pane.rows.id(), near.clone()));
        if self.photos.asked == asks {
            return;
        }
        self.photos.asked = asks;
        let after = near.iter().filter(|item| *item >= first);
        let items = after.chain(near.iter().filter(|item| *item < first));
        let photos = items
            .filter_map(|i| pane.rows.get(i))
            .filter(|entry| is_picture_or_video(entry));
        let want = FactsWant {
            tags: false,
            media: Media::All,
        };
        self.facts
            .update(cx, |facts, cx| facts.ask(&pane.view_key, photos, want, cx));
    }

    /// Scrolls to `top`, which has `held` where it was. A wheel's glide goes on from there, but not into another place.
    pub(super) fn hold_photos(&mut self, held: Held, top: f32, room: &GridRoom, is_placed: bool) {
        if is_placed {
            // By whole pixels of the screen, for what is drawn to stay sharp.
            let by = ((top - self.scroll_top()) * room.scale).round() / room.scale;
            if by.abs() >= NEAR / 2. {
                let scroll = self.scroll.0.borrow().base_handle.clone();
                scroll.shift(point(px(0.), px(-by)));
            }
        } else {
            self.set_scroll_top(top);
        }
        self.photos.held = Some((held, self.scroll_top()));
    }

    /// The focus took the view elsewhere: the photos are laid out by the shapes of what is there in this frame too.
    pub(super) fn look_again(&mut self, pane: &PaneView, m: &mut Measured, cx: &mut Context<Self>) {
        let top = self.scroll_top();
        if !m.room.photos || (top - self.photos.looked).abs() < NEAR {
            return;
        }
        let focus = Self::focus_index(&pane.rows, &pane.selection);
        let held = held_in(&m.tiling, top, m.body_height, focus);
        self.learn_around(pane, &m.room, Some(held), m.body_height, cx);
        m.tiling = self.photos.tiling.clone();
        self.hold_photos(held, m.tiling.top_with(held, m.body_height), &m.room, true);
        self.metrics = Some(m.metrics());
    }
}

/// What stays where it is in a view `view` high and scrolled to `top`, while the shapes of photos become known: the
/// item at `focus` as long as all of it is in the view, or else what is at the top. A focused one that is held is
/// brought back whole, so the wheel couldn't take one out of the view (issue #158).
fn held_in(tiling: &Tiling, top: f32, view: f32, focus: Option<usize>) -> Held {
    tiling.held(top, view, focus.filter(|&at| tiling.is_whole(at, top, view)))
}

/// How high the title of a group is among tiles in `room`, with what is over it.
pub(super) fn title_height(room: &GridRoom) -> f32 {
    (ROW_HEIGHT.now().0 + OVER_TITLE.0) * room.rem
}

/// The room over the title of a group among tiles.
const OVER_TITLE: Rems = rems(0.5);

/// The tiles of `frame` where each has a place of its own, photos and all that is in groups, in a view that scrolls with
/// `scroll`. `title` draws that of a group.
pub(super) fn placed(
    frame: Rc<tile::Frame>,
    scroll: ScrollHandle,
    title: impl Fn(usize, &mut Window, &mut App) -> Option<AnyElement> + 'static,
) -> impl IntoElement {
    // Built once the view is laid out: what is in it goes by the height it has in this frame.
    fitted(move |bounds, window, cx| {
        let (metrics, view) = (&frame.metrics, f32::from(bounds.size.height));
        let tiling = &metrics.tiling;
        let most = (tiling.height() - view).max(0.);
        let lines = tiling.lines_in((-f32::from(scroll.offset().y)).clamp(0., most), view);
        tile::tell(&frame, &lines, window, cx);
        let mut tiles = Vec::new();
        if let Tiling::Parts(parts) = tiling {
            for (group, top) in parts.titles_in(lines.clone()) {
                let place = div().absolute().left_0().right_0().top(px(nearest_f32(top)));
                let place = place.h(px(title_height(&metrics.room))).pt(OVER_TITLE);
                tiles.extend(title(group, window, cx).map(|title| place.child(title)));
            }
        }
        for i in tiling.items_in(lines).iter() {
            let (Some(cell), Some(entry)) = (tiling.cell(i), frame.rows.get(i)) else {
                continue;
            };
            if cell.along <= 0. {
                tiles.extend(tile::shelf_of(&frame, cx).map(|shelf| {
                    let place = div().absolute().left_0().right_0().top(px(nearest_f32(cell.top)));
                    place.child(shelf)
                }));
            }
            let drawn = div()
                .absolute()
                .left(px(metrics.left_of(metrics.room.pad() + cell.along, cell.width)))
                .top(px(nearest_f32(cell.top)))
                .w(px(cell.width))
                .h(px(cell.height))
                .child(tile::tile(&frame, i, entry, cx));
            tiles.push(drawn);
        }
        // Pictures that have just come in are fading in: keep drawing until they are in.
        if frame.arriving.take() {
            window.request_animation_frame();
        }
        div()
            .id("file-grid-rows")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .child(div().relative().w_full().h(px(tiling.height())).children(tiles))
            .into_any_element()
    })
    .size_full()
}
