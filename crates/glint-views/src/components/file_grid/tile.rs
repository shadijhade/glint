//! One tile and one row of tiles: what the grid draws for the rows on screen. Everything a tile needs for a frame is
//! gathered once in a [`Frame`] when the grid renders, so the list callback that draws the visible rows only reads it.

mod photo;
mod type_icon;

use super::covers::{FolderCovers, PrintSize};
use super::folder_picture::folder_showing;
use super::thumbnail::{Corners, Face, Look, Thumbnails, Want, corners, icon_across, lowered, thumbnail_square};
use super::{Metrics, labeled_folder, photos};
use crate::art::Print;
use crate::components::dragged_mark::{self, Onto};
use crate::components::file_list::gone::Painted;
use crate::components::file_list::name_click::NameClick;
use crate::components::file_list::{Peek, diff, link_words};
use crate::components::held_files::spring_bar;
use crate::components::menus::tooltip_under;
use crate::components::row_facts::{Media, RowFacts, Want as FactsWant};
use crate::components::shown_name::shown_name;
use crate::dialogs::tags::{label_color, tag_color, tag_dots, tag_names};
use crate::explorer::Comparison;
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::plugins::Signs;
use crate::plugins::draw::{sign, sign_words};
use crate::theme::glass::{OnPane as _, Pane, is_glass};
use crate::theme::{self, Ground, Region, region};
use crate::{i18n, t};
use glint_model::entries::{
    CloudState, DiffStatus, FileEntry, cloud_state, is_hidden, is_link, is_locked, is_recycled,
};
use glint_model::file_types::{has_own_icon, is_known_type, kind_of, type_label};
use glint_model::format::{format_full_date, format_size};
use glint_model::grid::GridTile;
use glint_model::marks::{Shown, shown};
use glint_model::paths::{RelativeTo, into_text};
use glint_model::plugins::Mark as PluginMark;
use glint_model::style;
use glint_model::tiling::Items;
use gpui_kit::{linear_color_stop, linear_gradient};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

/// A listener made by the grid for its tiles' elements: they get the tile's index with the event.
pub(super) type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;

/// Everything the visible tiles need, gathered when the grid renders.
pub(super) struct Frame {
    pub rows: crate::explorer::Rows,
    pub selection: crate::explorer::Selection,
    /// The item the keyboard is on.
    pub focus: Option<PathBuf>,
    /// The row that it is on, looked for only where a group is folded: only its title asks.
    pub focus_at: Option<usize>,
    /// In the pane the keyboard isn't acting on: the selection shows muted, as in an unfocused window.
    pub inactive: bool,
    /// Tiles selected just now, whose fill eases in, and the turn that animation belongs to.
    pub fresh: Arc<HashSet<PathBuf>>,
    pub fresh_turn: usize,
    pub flashed: Arc<HashSet<PathBuf>>,
    /// Cut to the clipboard: dim until pasted.
    pub cut: Arc<HashSet<PathBuf>>,
    /// The names Do the rest offers the items: each stands on the line under the name its item has.
    pub rest: Option<Arc<crate::explorer::Rest>>,
    /// Being dragged out of the window: dim until the drag is over.
    pub dragging: Option<Arc<HashSet<PathBuf>>>,
    /// The folder tile that files dragged over the grid would be dropped into.
    pub drop_tile: Option<PathBuf>,
    /// The tiles that a label or a tag held over them would be put on: lit in its color.
    pub onto: Option<Onto>,
    /// The folder they wait for to open: a bar fills along its foot.
    pub opening: Option<PathBuf>,
    /// Active File Lego recipe badge `(target_path, summary)` shown over `drop_tile`.
    pub drop_pill: Option<(PathBuf, String)>,
    /// A File Lego recipe that is arming on this tile's target `(target_path, turn)`: the ring filling around the
    /// badge.
    pub lego_arming: Option<(PathBuf, u64)>,
    /// Where the tiles are, and the room for them.
    pub metrics: Metrics,
    /// The shapes of the photos are being read, which show nothing for that moment.
    pub waits: bool,
    /// A tile of the grid ([`Frame::spot`] has the one of an item).
    pub tile: GridTile,
    /// The square their thumbnails are asked for at: the tiles' own, but while the pane is being resized.
    pub square: f32,
    /// Rows asked for above and below the visible ones, so that their thumbnails are in before they scroll in. None while
    /// the tiles' size is a guess, when nothing is asked for.
    pub beyond: Option<usize>,
    /// Where the folder is: items from many folders (search results, the Recycle Bin's) say where each is, under
    /// its name, and the Gallery's tiles are its photos alone.
    pub place: super::SortScope,
    /// The open folder's subfolders measured by "Folder sizes", by name (none for search results).
    pub sizes: Option<Arc<HashMap<String, u64>>>,
    /// The sizes are being measured now: a folder with none yet says "…".
    pub measuring: bool,
    /// How the items differ from the other pane's (compare panes): a pill on the thumbnail, the same ones faded.
    pub diffs: Option<Arc<Comparison>>,
    /// What plugins say of the items: a pill on the thumbnail.
    pub signs: Signs,
    /// The folder that was searched: a result says where it is below it.
    pub scope: RelativeTo,
    pub lane: String,
    pub thumbs: Entity<Thumbnails>,
    /// What is in the folders, for their pictures; none while Settings has folders plain.
    pub covers: Option<Entity<FolderCovers>>,
    /// The tiles' tags, and what they are kept under (the tab's folder or search).
    pub facts: Entity<RowFacts>,
    pub facts_key: String,
    /// The tiles the tags were last asked for.
    pub asked: Rc<RefCell<Option<Asked>>>,
    pub viewer: EntityId,
    /// A fingerprint of the thumbnails last asked for, so the service is told only when the set changes.
    pub shown: Rc<Cell<u64>>,
    /// A tile drawn this frame has a picture still fading in: the grid draws again next frame.
    pub arriving: Cell<bool>,
    /// The scrub overlay of the video tile the pointer is on, and that tile's path.
    pub scrub: Option<(PathBuf, Entity<crate::components::preview::player::Scrub>)>,
    pub on_down: Handler<(usize, MouseDownEvent)>,
    /// Shift and the letters of a tile's badge in hop mode.
    pub on_pick: Handler<PathBuf>,
    /// A second click on a name, which renames the item.
    pub name_click: Entity<NameClick>,
    pub on_right_up: Handler<(usize, MouseUpEvent)>,
    pub on_hover: Handler<(usize, bool)>,
    /// The rename box, drawn in place of the name of the item it is for.
    pub rename: Option<super::rename::RenameView>,
    /// What the folders read ahead hold (the one under the pointer, the one the keyboard is on): their tiles say it.
    pub peeks: Rc<Vec<Peek>>,
    /// Another view has just given way to this one: each tile is on its way from where that had it, this far along.
    pub morph: Option<(crate::stage::Morph, f32)>,
    /// A few items came or went: the tiles are on their way to their places, this far along.
    pub settle: Option<(Rc<super::settle::Settle>, f32)>,
    /// What each tile painted last, for one that goes to be painted on its way out.
    pub painted: Painted,
}

/// The room that one tile has.
#[derive(Clone, Copy)]
struct Spot {
    /// Which item it is of.
    i: usize,
    tile: GridTile,
    /// The square that its picture is asked for at.
    square: f32,
}

/// What was last asked of the facts, so a frame that draws the same tiles asks nothing again.
pub(super) struct Asked {
    key: String,
    items: Items,
    rows: usize,
}

/// The name tiles are a hover group under: what shows only while the pointer is on a tile asks it.
const TILE_GROUP: &str = "file-tile";

/// Where an item is, in a list of items from many folders: a search result's folder (below `scope`), or the folder
/// a recycled one was deleted from.
pub(super) fn where_of(relative: &RelativeTo, entry: &FileEntry) -> String {
    // Shown as text.
    if is_recycled(entry) {
        entry.origin.as_deref().map(into_text).unwrap_or_default()
    } else {
        relative.of(&into_text(entry.path.as_path()))
    }
}

/// The size line under a tile: a file's size, a folder's where the listing has it (search results, the Recycle Bin) or
/// "Folder sizes" measured it, and "…" for a folder still being measured.
fn size_text(entry: &FileEntry, located: bool, sizes: Option<&HashMap<String, u64>>, measuring: bool) -> String {
    if entry.dir {
        let size = if located {
            (entry.size > 0).then_some(entry.size)
        } else {
            sizes.and_then(|sizes| sizes.get(&entry.name).copied())
        };
        return match size {
            Some(size) => format_size(size),
            None if measuring => "…".to_string(),
            None => String::new(),
        };
    }
    format_size(entry.size)
}

/// A file's kind and size on one line of its tooltip, set apart by the language's separator: "Text document · 2.0 KB", and
/// what it takes up on the disk where that is known.
fn kind_and_size(entry: &FileEntry) -> String {
    let on_disk = entry.on_disk.bytes();
    let on_disk = on_disk.map(|bytes| t!("{size} on disk", size = format_size(bytes)).to_string());
    let facts = [type_label(entry), format_size(entry.size)].into_iter().chain(on_disk);
    i18n::join(&facts.collect::<Vec<_>>(), i18n::Separator::Dot)
}

/// The text of a tile's tooltip, built when it is asked for. It has the words of the marks on the picture's corner too.
fn tooltip_text(frame: &Frame, entry: &FileEntry, t: &theme::Tokens) -> SharedString {
    let mut lines = vec![entry.name.clone()];
    if frame.place.located() && !frame.place.gallery() {
        let place = where_of(&frame.scope, entry);
        if !place.is_empty() {
            lines.push(if frame.place.recycled() {
                t!("deleted from {place}", place = place).to_string()
            } else {
                t!("in {place}", place = place).to_string()
            });
        }
    }
    if !entry.dir {
        lines.push(kind_and_size(entry));
    }
    if entry.modified != 0 {
        let date = format_full_date(entry.modified);
        lines.push(if frame.place.recycled() {
            t!("Deleted {date}", date = date).to_string()
        } else {
            date
        });
    }
    lines.extend(cloud_state(entry).map(|state| cloud_mark(state, t).label.to_string()));
    if is_locked(entry) {
        lines.push(lock_mark(entry, t).label.to_string());
    }
    if is_link(entry) {
        lines.push(link_words(entry).to_string());
    }
    lines.join("\n").into()
}

/// The rows of tiles `range` (row numbers), as the list callback draws them. Also tells the thumbnail service what
/// is on screen, and frees what it let go of from the GPU's atlas.
pub(super) fn rows_in(frame: &Rc<Frame>, range: Range<usize>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let tiling = &frame.metrics.tiling;
    // The list also asks for its first row alone, to measure it: that is no view of the grid, and telling the
    // service about it would make it drop the real ones and ask for them again every frame.
    let measuring = range == (0..1) && tiling.rows() > 1;
    if !measuring {
        tell(frame, &range, window, cx);
    }
    let rtl = i18n::is_rtl();
    let rows = range
        .map(|r| {
            let tiles = tiling.items_in(r..r + 1);
            let tiles = tiles.iter().filter_map(|i| {
                let cell = frame.painted.noted(i, tile(frame, i, frame.rows.get(i)?, cx));
                let cell = cell.flex_none().w(px(frame.tile.width)).h_full().into_any_element();
                let way = frame.settle.as_ref().and_then(|(settle, along)| settle.way(i, *along));
                Some(match way {
                    Some(way) => super::settle::drawn(cell, way, frame.tile.width, frame.tile.height, rtl),
                    None => cell,
                })
            });
            let tiles: Vec<AnyElement> = tiles.collect();
            row_start()
                .id(("file-grid-row", r))
                .w_full()
                .h(px(frame.tile.height))
                .px(px(frame.metrics.room.pad()))
                .items_start()
                .children(shelf_of(frame, cx))
                .children(tiles)
                .into_any_element()
        })
        .collect();
    // Pictures that have just come in are fading in over their icons: keep drawing until they are in.
    if frame.arriving.take() && !measuring {
        window.request_animation_frame();
    }
    rows
}

/// Tells the thumbnail service what is on screen, which is the rows `lines`, asks for the tags of what is in them, and
/// frees what the service let go of from the GPU's atlas.
pub(super) fn tell(frame: &Frame, lines: &Range<usize>, window: &mut Window, cx: &mut App) {
    if let Some(beyond) = frame.beyond {
        let lines = lines.start.saturating_sub(beyond)..lines.end.saturating_add(beyond);
        let items = frame.metrics.tiling.items_in(lines);
        show_thumbnails(frame, &items, cx);
        ask_tags(frame, &items, cx);
    }
    release_images(window, frame.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()));
}

/// The board of a row of tiles that are all alike, where they stand on shelves.
pub(super) fn shelf_of(frame: &Frame, cx: &App) -> Option<impl IntoElement + use<>> {
    let stand = theme::tiles(cx) == style::Tiles::Shelf && !frame.metrics.room.photos;
    stand.then(|| shelf(frame, cx))
}

/// The board the pictures of a row stand on, where tiles are on shelves: its edge, and the shade under it.
fn shelf(frame: &Frame, cx: &App) -> impl IntoElement + use<> {
    /// How much of the board is behind the feet of what stands on it. At some scales of the screen a picture ends up to two
    /// of its pixels higher than the board begins.
    const BEHIND: f32 = 2.;
    let t = theme::tokens(cx);
    // One in a color of its own is a board, with light on its edge, and else it is a line.
    let own = theme::card_color(cx);
    let thick = if own.is_some() { 7. } else { 3. };
    let line = || theme::as_color(t.background).toward(theme::as_color(t.foreground), if t.dark { 0.3 } else { 0.24 });
    let board = own.unwrap_or_else(line);
    let edge = own.map(|own| own.toward(style::Color::WHITE, 0.28));
    let shade = hsla(0., 0., 0., if t.dark { 0.34 } else { 0.1 });
    // It goes on under the scroll bar.
    let (left, right) = if i18n::is_rtl() {
        (-frame.metrics.gutter, 0.)
    } else {
        (0., -frame.metrics.gutter)
    };
    col()
        .absolute()
        .left(px(left))
        .right(px(right))
        .top(px(picture_top(frame.metrics.room.rem) + frame.tile.thumb - BEHIND))
        .child(
            div()
                .w_full()
                .h(px(thick))
                .bg(theme::of_color(board))
                .children(edge.map(|edge| div().w_full().h(px(1.)).bg(theme::of_color(edge)))),
        )
        .child(div().w_full().h(px(5.)).bg(linear_gradient(
            180.,
            linear_color_stop(shade, 0.),
            linear_color_stop(shade.opacity(0.), 1.),
        )))
}

/// Asks for the tags of the tiles in `items` (the ones on screen and those just beyond), unless that is what was asked
/// for last: reading them costs lookups, so a frame that draws the same tiles asks nothing.
fn ask_tags(frame: &Frame, items: &Items, cx: &mut App) {
    if items.is_empty() {
        return;
    }
    let same =
        frame.asked.borrow().as_ref().is_some_and(|asked| {
            asked.key == frame.facts_key && asked.items == *items && asked.rows == frame.rows.len()
        });
    if same {
        return;
    }
    *frame.asked.borrow_mut() = Some(Asked {
        key: frame.facts_key.clone(),
        items: items.clone(),
        rows: frame.rows.len(),
    });
    let want = FactsWant {
        tags: true,
        media: Media::None,
    };
    frame.facts.update(cx, |facts, cx| {
        facts.ask(
            &frame.facts_key,
            items.iter().filter_map(|i| frame.rows.get(i)),
            want,
            cx,
        );
    });
}

impl Frame {
    /// The room that the tile of `entry` has, which is item `i`.
    fn spot(&self, i: usize, entry: &FileEntry) -> Spot {
        let cell = self.metrics.tiling.wall().and_then(|wall| wall.cell(i));
        Spot {
            i,
            tile: cell.map_or(self.tile, |cell| photos::tile_in(&self.metrics.room, &cell)),
            square: self.square_of(i, entry),
        }
    }

    /// The square that the picture of `entry` is asked for at, which is item `i`.
    fn square_of(&self, i: usize, entry: &FileEntry) -> f32 {
        photos::square_of(&self.metrics.tiling, &self.metrics.room, self.square, i, entry)
    }

    /// The items `items`, and the square that the picture of each is asked for at.
    fn items<'a>(&'a self, items: &'a Items) -> impl Iterator<Item = (f32, &'a FileEntry)> {
        items.iter().filter_map(|i| {
            let entry = self.rows.get(i)?;
            Some((self.square_of(i, entry), entry))
        })
    }

    /// How much is there of what a tile says whose picture is in a square of `side`, while it comes from where it was larger:
    /// its words would be large there, over the pictures of others, so they come as it lands. None where all is there.
    fn words_landing(&self, entry: &FileEntry, side: f32, cx: &App) -> Option<f32> {
        /// How far along the way they begin to come.
        const BEGIN: f32 = 0.6;
        let (morph, along) = self.morph.as_ref()?;
        let from = morph.from(&entry.path, cx)?;
        (f32::from(from.size.width) > side).then(|| ((along - BEGIN) / (1. - BEGIN)).clamp(0., 1.))
    }

    /// Whether a frame of the video `entry` is shown over its tile.
    fn scrubs(&self, entry: &FileEntry, cx: &App) -> bool {
        let over = self.scrub.as_ref().filter(|(path, _)| *path == entry.path);
        over.is_some_and(|(_, scrub)| scrub.read(cx).showing())
    }

    /// How large the pictures in a folder are asked for whose own is as large as `square`.
    fn print_size(&self, square: f32) -> PrintSize {
        PrintSize {
            square,
            scale: self.metrics.room.scale,
        }
    }

    /// The files whose pictures stand in the folders among the items `items`, as far as they are known, and the square that
    /// each is asked for at.
    fn files_in_folders<'a>(&'a self, items: &'a Items, cx: &'a App) -> impl Iterator<Item = (f32, &'a FileEntry)> {
        let thumbs = self.thumbs.read(cx);
        let covers = self.covers.as_ref().map(|covers| covers.read(cx));
        self.items(items)
            .filter(|(_, entry)| entry.dir)
            .filter_map(move |(square, folder)| {
                let files = covers?.files(folder, thumbs, self.print_size(square));
                Some(files.into_iter().map(move |file| (square, file)))
            })
            .flatten()
    }
}

/// Tells the thumbnail service which thumbnails the rows in `items` need, if that changed since the last frame: the
/// tiles' own, then those of the pictures that stand in the folders.
fn show_thumbnails(frame: &Frame, items: &Items, cx: &mut App) {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let scale = frame.metrics.room.scale;
    (&frame.lane, scale.to_bits()).hash(&mut hasher);
    for (square, entry) in frame.items(items) {
        (square.to_bits(), &entry.path, entry.modified, entry.size).hash(&mut hasher);
    }
    if let Some(covers) = &frame.covers {
        let folders = frame.items(items).map(|(_, entry)| entry);
        let folders = folders.filter(|entry| entry.dir);
        covers.update(cx, |covers, cx| covers.show(hasher.finish(), folders, cx));
    }
    for (square, file) in frame.files_in_folders(items, cx) {
        (square.to_bits(), &file.path, file.modified, file.size).hash(&mut hasher);
    }
    let fingerprint = hasher.finish();
    if frame.shown.get() == fingerprint {
        return;
    }
    frame.shown.set(fingerprint);
    let wants: Vec<Want> = frame
        .items(items)
        .chain(frame.files_in_folders(items, cx))
        .filter_map(|(square, entry)| Want::for_entry(entry, square, scale))
        .collect();
    let (viewer, lane) = (frame.viewer, frame.lane.clone());
    frame
        .thumbs
        .update(cx, |thumbs, cx| thumbs.show(viewer, &lane, wants, cx));
}

/// How a tile is painted: the fills and the outline its state calls for.
struct Paint {
    selected: bool,
    shown_focus: bool,
    fill: Fill,
    background: Ground,
    border: Hsla,
    over: Ground,
    /// What marks it where it is selected.
    mark: theme::Mark,
}

/// What fills a tile when it is neither plain nor just selected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fill {
    Plain,
    /// The folder the files being dragged would go into.
    Dropping,
    /// Selected just now: the fill fades in.
    Easing,
}

impl Paint {
    fn of(frame: &Frame, entry: &FileEntry, cx: &App) -> Paint {
        const NOTHING: Ground = Ground::plain(hsla(0., 0., 0., 0.));
        let t = theme::tokens(cx);
        // A tile that is a card has the card's ground and edge where nothing marks it, and under what does.
        let card = is_card(cx);
        let on_card = |ground: Ground| {
            if card {
                ground.map(|color| t.card.blend(color))
            } else {
                ground
            }
        };
        let mark = theme::selected_mark(frame.inactive, cx);
        let selected = frame.selection.contains(&entry.path);
        let focused = frame.focus.as_deref() == Some(entry.path.as_path());
        let shown_focus = focused && !frame.inactive;

        let dropping = frame.drop_tile.as_deref() == Some(entry.path.as_path());
        // Selected just now: the fill fades in (drawn first, under the tile's contents) instead of switching on.
        let easing =
            !frame.fresh.is_empty() && selected && !dropping && !frame.inactive && frame.fresh.contains(&entry.path);
        let fill = if dropping {
            Fill::Dropping
        } else if easing {
            Fill::Easing
        } else {
            Fill::Plain
        };
        let background = on_card(if easing {
            NOTHING
        } else if dropping {
            // The folder the files would go into.
            Ground::plain(t.primary.opacity(0.20))
        } else if selected {
            // Tinted with the accent; a quiet gray in the pane the keyboard isn't in.
            mark.fill
        } else if frame.flashed.contains(&entry.path) {
            // Just arrived (created, pasted, dropped, renamed).
            Ground::plain(t.primary.opacity(0.25))
        } else {
            NOTHING
        });
        // The outline: strong on the folder files would go into and where the keyboard is when the selection doesn't
        // say (an item that isn't selected, or one of several); soft round everything selected.
        let border = if dropping || (shown_focus && (!selected || frame.selection.len() > 1)) {
            t.primary.opacity(0.85)
        } else if selected && mark.edge.a > 0. {
            mark.edge
        } else if selected && !frame.inactive {
            t.primary.opacity(0.38)
        } else if card {
            t.stroke
        } else {
            hsla(0., 0., 0., 0.)
        };
        // What the pointer adds: a step up from wherever the tile is.
        let over = on_card(if selected && !frame.inactive {
            mark.over
        } else {
            Ground::plain(t.accent)
        });
        Paint {
            selected,
            shown_focus,
            fill,
            background,
            border,
            over,
            mark,
        }
    }
}

/// One tile. One that is marked with a whole color is made in the colors that go with that.
pub(super) fn tile(frame: &Rc<Frame>, i: usize, entry: &FileEntry, cx: &App) -> AnyElement {
    let spot = frame.spot(i, entry);
    if frame.metrics.room.photos && photo::is_photo(frame, spot, entry, cx) {
        return photo::photo(frame, spot, entry, cx);
    }
    let on_mark = theme::marks_are_solid(cx)
        && !frame.inactive
        && frame.selection.contains(&entry.path)
        && frame.drop_tile.as_deref() != Some(entry.path.as_path());
    if on_mark {
        return region::on(Region::Mark, || plain_tile(frame, spot, entry, cx)).into_any_element();
    }
    if is_card(cx) && theme::on_card(cx) == Region::Card {
        return region::on(Region::Card, || plain_tile(frame, spot, entry, cx)).into_any_element();
    }
    plain_tile(frame, spot, entry, cx)
}

/// Whether each tile is a card.
fn is_card(cx: &App) -> bool {
    matches!(theme::tiles(cx), style::Tiles::Card | style::Tiles::Polaroid)
}

/// One tile, in the colors of the part of the window it is made in.
fn plain_tile(frame: &Rc<Frame>, spot: Spot, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = theme::tokens(cx);
    let paint = Paint::of(frame, entry, cx);
    let (selected, shown_focus) = (paint.selected, paint.shown_focus);
    let (i, thumb) = (spot.i, spot.tile.thumb);

    let renaming = frame.rename.as_ref().filter(|rename| rename.path == entry.path);
    let plate = Plate::of(frame, spot, entry, shown_focus || renaming.is_some(), cx);
    let (square, corners) = picture_square(frame, spot, entry, cx);
    let type_icon = type_icon::type_icon(frame, spot, entry, thumb, plate, cx);
    let (square, status) = badges(frame, i, entry, square, type_icon, (plate, corners), cx);
    let (square, seen, comment) = marks_corner(frame, (i, thumb), entry, square, (plate, corners), cx);
    let square = scrub_and_lego(frame, i, entry, square, cx);
    let (line, counted) = line_of(frame, entry);
    // A size and a count are set as numbers are, and where an item is found is words.
    let numbers = counted.then(|| theme::number_font(cx)).flatten();
    // A folder read ahead says what it holds on the line where a file says its size: while the pointer is on its
    // tile, and on the tile the keyboard is on. One whose size was measured keeps saying that.
    let peek = (entry.dir && line.is_empty())
        .then(|| frame.peeks.iter().find(|peek| peek.is_for(&entry.path)))
        .flatten();

    let faded = dimmed(frame, entry, selected, status);
    let name = shown_name(entry, cx);
    let aria = marked_name(name, &frame.signs.on(&entry.name), seen.as_ref(), comment);
    let wash = seen.as_ref().and_then(|seen| pill_wash(seen, cx));
    let clicks = clicks_on(frame, &paint, entry);
    let label = match plate {
        Plate::None => name_label(i, name, renaming, wash, clicks, t),
        Plate::Shown | Plate::Told | Plate::Pointed => name_plate(i, name, renaming, wash, plate, clicks, t),
    };
    let tone = theme::name_tone(kind_of(entry), cx).filter(|_| plate == Plate::None);
    let label = match tone {
        Some(tone) => div().w_full().text_color(tone).child(label).into_any_element(),
        None => label,
    };
    let renaming = renaming.is_some();
    let landing = frame.words_landing(entry, thumb, cx);
    let words = |words: AnyElement| match landing {
        Some(shown) => div().w_full().opacity(shown).child(words).into_any_element(),
        None => words,
    };

    let cell = div()
        // A cell of the row's grid; the tile inside is inset by 2 px (`m-0.5`).
        .w(px(spot.tile.width))
        .h_full()
        .flex_none()
        .p(px(frame.metrics.inset))
        .child(
            pointer_handlers(tile_box(frame, i, &paint, faded, aria, &line, cx), frame, i, renaming)
                // The picture comes toward the eye under the pointer, and gives under a press (not with Windows'
                // animation effects off: it would jump).
                .child(
                    square
                        .id(("file-grid-picture", i))
                        .test_support()
                        .when(!cx.reduce_motion(), |picture| {
                            picture
                                .group_hover(TILE_GROUP, |style| style.paint_scale(theme::motion::LIFT))
                                .group_active(TILE_GROUP, |style| style.paint_scale(theme::motion::PRESS))
                        }),
                )
                .child(words(label))
                .when(frame.metrics.room.names, |tile| {
                    let ghost = frame.rest.as_ref().and_then(|rest| rest.name_of(&entry.path));
                    tile.child(words(match ghost {
                        Some(name) => ghost_line(i, name, t),
                        None => peek_line(i, shown_focus, peek, line, numbers.as_ref(), t),
                    }))
                }),
        );
    let picture = (picture_top(frame.metrics.room.rem), thumb);
    in_its_place(frame, i, entry, cell, picture, cx)
}

/// The line under the name of `entry`: where it is, in a list of items from many folders, or else its size. And
/// whether it is the size, or stands where that would.
fn line_of(frame: &Frame, entry: &FileEntry) -> (String, bool) {
    let location = if frame.place.located() && !frame.place.gallery() {
        where_of(&frame.scope, entry)
    } else {
        String::new()
    };
    if location.is_empty() {
        let size = size_text(entry, frame.place.located(), frame.sizes.as_deref(), frame.measuring);
        (size, true)
    } else {
        (location, false)
    }
}

/// How dim the tile of `entry` is, if at all. One that is the same in both panes is dim whatever else it is, unless it is
/// selected.
fn dimmed(frame: &Frame, entry: &FileEntry, selected: bool, status: Option<DiffStatus>) -> Option<f32> {
    if !selected && status == Some(DiffStatus::Same) {
        Some(diff::SAME_OPACITY)
    } else {
        faded(entry, &frame.cut, frame.dragging.as_deref())
    }
}

/// The name of `entry` listens for a second click where it is all that is selected, in the pane the keyboard is in.
fn clicks_on<'a>(frame: &'a Frame, paint: &Paint, entry: &'a FileEntry) -> Clicks<'a> {
    let only_one = paint.selected && paint.shown_focus && frame.selection.len() == 1;
    only_one.then_some((&frame.name_click, entry.path.as_path()))
}

/// The `cell` of a tile as a target of hop mode, and on its way from where another view had it, if that has just given way:
/// by the square that its `picture` is in, how far down the cell that begins and its side.
fn in_its_place(frame: &Frame, i: usize, entry: &FileEntry, cell: Div, picture: (f32, f32), cx: &App) -> AnyElement {
    // Hop mode (Alt+J): the tile is a target, and a hint on it acts as a click on it.
    let cell = crate::components::hop::mark(cell, || {
        let (on_down, path) = (frame.on_down.clone(), entry.path.clone());
        let (on_pick, picked, item) = (frame.on_pick.clone(), path.clone(), path.clone());
        crate::components::hop::Mark::new(
            crate::components::hop::Kind::Tile,
            frame.viewer.as_u64(),
            entry.name.clone(),
            move |window, cx| {
                on_down(&(i, crate::components::hop::click(Point::default())), window, cx);
                // The pane is the keyboard's now; the item is the selection even if it was one of several.
                crate::explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&path), cx));
            },
        )
        .picks(item, move |window, cx| on_pick(&picked, window, cx))
    });
    // The list has just given way to the grid, say: the tile is on its way from its row, its picture out of the row's.
    let flying = frame
        .morph
        .as_ref()
        .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
    match flying {
        Some((from, along)) => {
            let picture = (px(picture.0), px(picture.1));
            crate::stage::flown(cell, from, Some(picture), along).into_any_element()
        }
        None => cell.into_any_element(),
    }
}

/// The pictures that stand in the folder `entry` now, the one in front first, each as large as `square` can have.
fn prints_in(frame: &Frame, square: f32, entry: &FileEntry, cx: &App) -> Vec<Print> {
    let Some(covers) = frame.covers.as_ref().filter(|_| entry.dir) else {
        return Vec::new();
    };
    let thumbs = frame.thumbs.read(cx);
    let prints = covers
        .read(cx)
        .prints(entry, thumbs, frame.print_size(square), cx.reduce_motion());
    if prints.iter().any(|print| print.out < 1.) {
        frame.arriving.set(true);
    }
    prints
}

/// The picture of a tile: Glint's own for a known folder, or the thumbnail. Also says where its corners are.
fn picture_square(frame: &Frame, spot: Spot, entry: &FileEntry, cx: &App) -> (Div, Corners) {
    let (i, thumb) = (spot.i, spot.tile.thumb);
    let look = frame
        .thumbs
        .read(cx)
        .look_arriving(entry, thumb, frame.metrics.room.scale);
    if look.arriving() {
        frame.arriving.set(true);
    }
    let icon_px = icon_across(entry.dir, thumb, cx);
    let corners = corners(&look, entry.dir, thumb, icon_px, cx);
    let known = entry
        .dir
        .then(|| crate::explorer::explorer(cx).read(cx).known_id_of(&entry.path))
        .flatten();
    // A folder is in the color of its label.
    let label = frame
        .facts
        .read(cx)
        .marks_of(&frame.facts_key, &entry.path)
        .filter(|_| entry.dir && known.is_none())
        .and_then(|marks| label_color(&crate::state::settings(cx).labels, marks));
    let lowered_by = |down: Pixels, picture: Div| {
        div()
            .relative()
            .flex_none()
            .size(px(thumb))
            .flex()
            .items_center()
            .justify_center()
            .child(picture.relative().top(down))
    };
    let framed = |picture: Div| lowered_by(lowered(true, thumb, icon_px, cx), picture);
    let face = Face::in_tile(entry, thumb, icon_px, cx);
    let square = match (known, prints_in(frame, spot.square, entry, cx).as_slice()) {
        // The icon that a folder was given in Windows, before all that Glint would draw it as.
        _ if entry.dir && face.is_of_windows() => {
            lowered_by(face.lowered(thumb, icon_px, cx), face.drawn(px(icon_px), true, cx))
        }
        // A place's folder that the theme has drawn open holds its pictures as any other does.
        (Some(known), [front, behind @ ..]) if crate::art::has_own_pocket(Some(known), cx) => {
            let tone = theme::place_tone(theme::Place::Known(known), cx);
            let open = folder_showing(Some(known), px(icon_px), tone, front, behind.first(), cx);
            framed(open).child(div().id(("file-grid-prints", i)).test_support().absolute().inset_0())
        }
        // Documents, Pictures…: the folder in the place's own color, its sign on it.
        (Some(known), _) => framed(crate::art::known_folder(known, px(icon_px), cx)),
        // A folder with pictures in it: the first of them stand in its pocket.
        (None, prints @ [_, ..]) => {
            let open = labeled_folder(label, prints, px(icon_px), cx);
            framed(open).child(div().id(("file-grid-prints", i)).test_support().absolute().inset_0())
        }
        (None, []) if entry.dir => framed(labeled_folder(label, &[], px(icon_px), cx)),
        // A frame of the video stands in the picture's place while the pointer is on it: one of the two, never both.
        (None, []) if frame.scrubs(entry, cx) => framed(div()),
        (None, []) => thumbnail_square(&look, &face, thumb, icon_px, true, cx),
    };
    (square, corners)
}

/// Over the picture of a tile: how its item differs from the other pane's, which this also gives, what plugins say of it,
/// and its cloud, lock and link marks, beside the `type_icon` in the corner.
fn badges(
    frame: &Frame,
    i: usize,
    entry: &FileEntry,
    mut square: Div,
    type_icon: Option<AnyElement>,
    at: (Plate, Corners),
    cx: &App,
) -> (Div, Option<DiffStatus>) {
    let t = theme::tokens(cx);
    // How it differs from the other pane, over the thumbnail.
    let status = frame.diffs.as_ref().and_then(|diffs| diffs.status(entry));
    let badge = status
        .and_then(diff::diff_badge)
        .map(|badge| diff::badge_element(("file-grid-diff", i), &entry.name, &badge, cx).into_any_element());
    // What plugins say of it, under one another.
    let signs = frame.signs.on(&entry.name).into_iter().enumerate();
    let signs = signs.map(|(nth, mark)| {
        let id = SharedString::from(format!("file-grid-sign-{i}-{nth}"));
        sign(id.into(), mark, rems(0.625), t).into_any_element()
    });
    let pills: Vec<AnyElement> = badge.into_iter().chain(signs).collect();
    if !pills.is_empty() {
        square = square.child(top_badges(pills, t));
    }
    let cloud = cloud_state(entry).map(|state| ("cloud", cloud_mark(state, t)));
    let lock = is_locked(entry).then(|| ("lock", lock_mark(entry, t)));
    let link = is_link(entry).then(|| {
        let mark = Mark {
            glyph: IconName::Link,
            color: t.muted_foreground,
            label: link_words(entry),
        };
        ("link", mark)
    });
    let marks = [cloud, lock, link].into_iter().flatten();
    let marks = marks.map(|(what, mark)| corner_mark(i, what, mark, cx));
    let marks: Vec<AnyElement> = marks.chain(type_icon).collect();
    if !marks.is_empty() {
        square = square.child(on_corner(marks, !i18n::is_rtl(), at));
    }
    (square, status)
}

/// The item's tags, label and comment: the dots and the note on the corner of its picture, which is `wide`. Also gives the
/// marks the name is drawn and spoken with.
fn marks_corner<'a>(
    frame: &'a Frame,
    (i, wide): (usize, f32),
    entry: &FileEntry,
    mut square: Div,
    at: (Plate, Corners),
    cx: &'a App,
) -> (Div, Option<Shown>, Option<&'a str>) {
    /// From how many rems on a picture has room for the names of tags.
    const NAMES_FROM: f32 = 5.5;
    let t = theme::tokens(cx);
    // The item's tags, as the list's rows show them: small colored dots, on the thumbnail's bottom corner at the
    // reading direction's start (the cloud and lock marks are at its end). Or their names, for whoever has them so.
    // Marks not read yet draw nothing; a label is the pill under the name, a comment the note beside the dots.
    let marks = frame.facts.read(cx).marks_of(&frame.facts_key, &entry.path);
    let seen = marks.map(|marks| shown(&crate::state::settings(cx).labels, marks));
    let comment = marks
        .and_then(|marks| marks.comment.as_deref())
        .filter(|c| !c.trim().is_empty());
    // In a block, because `dots` borrows from `seen`, which is returned.
    {
        let has_names = wide >= NAMES_FROM * f32::from(theme::rem_size(cx)) && crate::state::settings(cx).marks.names;
        let names = seen
            .as_ref()
            .filter(|_| has_names)
            .and_then(|seen| tag_names(("file-grid-tags", i), &seen.tags, px(wide * 0.75), cx));
        let dots = seen
            .as_ref()
            .filter(|_| !has_names)
            .and_then(|seen| tag_dots(("file-grid-tags", i), &seen.tags, cx));
        let note = comment.map(|comment| note_mark(i, comment, t));
        if let Some(names) = names {
            let note = note.map(|note| chip(note, cx).into_any_element());
            let marks = std::iter::once(names.into_any_element()).chain(note);
            square = square.child(on_corner(marks, i18n::is_rtl(), at));
        } else if dots.is_some() || note.is_some() {
            let mark = div()
                .flex()
                .items_center()
                .gap(space(0.5))
                .children(dots)
                .children(note);
            square = square.child(on_corner([chip(mark, cx)], i18n::is_rtl(), at));
        }
    }
    (square, seen, comment)
}

/// The video's scrub overlay and File Lego's badge, over the picture.
fn scrub_and_lego(frame: &Frame, i: usize, entry: &FileEntry, mut square: Div, cx: &App) -> Div {
    let t = theme::tokens(cx);
    if let Some((_, over)) = frame.scrub.as_ref().filter(|(path, _)| *path == entry.path) {
        square = square.child(over.clone());
    }
    // File Lego: the ring filling while the pointer dwells on this tile, then the pill saying what the drop does.
    // Over the picture's bottom edge, so it never moves a name.
    let badge = match (&frame.lego_arming, &frame.drop_pill) {
        (Some((path, turn)), _) if *path == entry.path => Some(crate::components::file_list::lego::badge(
            ("file-grid-lego-pill", i),
            *turn,
            None,
            t,
            cx,
        )),
        (_, Some((path, words))) if *path == entry.path => Some(crate::components::file_list::lego::badge(
            ("file-grid-lego-pill", i),
            0,
            Some(SharedString::from(words.clone())),
            t,
            cx,
        )),
        _ => None,
    };
    if let Some(badge) = badge {
        square = square.child(
            div()
                .absolute()
                .bottom(space(1.))
                .left(space(1.))
                .right(space(1.))
                .flex()
                .justify_center()
                .child(badge),
        );
    }
    square
}

/// Where a tile's name is when it has no line of its own under the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plate {
    /// It has a line of its own.
    None,
    /// On a plate over the tile's foot: the item isn't known by its picture (a folder, a file with an icon, its own
    /// or its kind's).
    Shown,
    /// On that plate, over the picture that the item is known by, as long as the keyboard is on it or it is renamed.
    Told,
    /// On that plate while the pointer is on the tile.
    Pointed,
}

impl Plate {
    /// The plate of `entry`'s tile; `told` when its name shows whatever its picture is.
    fn of(frame: &Frame, spot: Spot, entry: &FileEntry, told: bool, cx: &App) -> Plate {
        if frame.metrics.room.names {
            return Plate::None;
        }
        let (thumbs, scale) = (frame.thumbs.read(cx), frame.metrics.room.scale);
        let pictured = !entry.dir
            && !has_own_icon(entry)
            && (frame.scrubs(entry, cx)
                || (is_known_type(entry) && thumbs.is_coming(entry, spot.square, scale))
                || match thumbs.look(entry, spot.tile.thumb, scale) {
                    Look::Picture(drawn) | Look::StandIn(drawn) => !drawn.icon,
                    Look::Icon | Look::Folder(_) => false,
                });
        match (pictured, told) {
            (false, _) => Plate::Shown,
            (true, true) => Plate::Told,
            (true, false) => Plate::Pointed,
        }
    }

    /// How far the marks on the picture's bottom corners are from its edge: over a plate that is there to stay.
    fn foot(self) -> Rems {
        match self {
            Plate::None | Plate::Pointed => space(1.),
            Plate::Shown => space(4.),
            // All of the plate is on the picture: its distance from the edge, its line and a gap.
            Plate::Told => space(5.5),
        }
    }
}

/// What hears a second click on a name, and the item it renames.
type Clicks<'a> = Option<(&'a Entity<NameClick>, &'a Path)>;

/// `name`, listening to the `clicks` on it.
fn with_clicks(name: Div, clicks: Clicks) -> Div {
    match clicks {
        Some((click, path)) => NameClick::on(click, path, name),
        None => name,
    }
}

/// The name on a plate over the foot of its tile, on one line, or the box that renames it.
fn name_plate(
    i: usize,
    name: &str,
    renaming: Option<&super::rename::RenameView>,
    wash: Option<Hsla>,
    plate: Plate,
    clicks: Clicks,
    t: &theme::Tokens,
) -> AnyElement {
    let foot = div().absolute().bottom(space(1.)).left(space(1.)).right(space(1.));
    if let Some(rename) = renaming {
        return foot.child(super::rename::box_element(rename, t)).into_any_element();
    }
    let name = with_clicks(div(), clicks)
        .max_w_full()
        .px(space(1.))
        .rounded(theme::size::RADIUS_SM)
        .when_some(wash, Styled::bg)
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(isolate(name.to_string()));
    foot.flex()
        .justify_center()
        .child(
            div()
                .id(("file-grid-plate", i))
                .test_support()
                .min_w_0()
                .max_w_full()
                .rounded(theme::size::RADIUS_SM)
                .bg(t.popover.opacity(0.92))
                .text_color(t.popover_foreground)
                .child(name),
        )
        .when(plate == Plate::Pointed, |foot| {
            foot.opacity(0.).group_hover(TILE_GROUP, |style| style.opacity(1.))
        })
        .into_any_element()
}

/// The name under the thumbnail, or the box that renames it.
fn name_label(
    i: usize,
    name: &str,
    renaming: Option<&super::rename::RenameView>,
    wash: Option<Hsla>,
    clicks: Clicks,
    t: &theme::Tokens,
) -> AnyElement {
    let lines = || with_clicks(two_lines(isolate(name.to_string())), clicks);
    match renaming {
        Some(rename) => div()
            .mt(space(1.5))
            .w_full()
            .child(super::rename::box_element(rename, t))
            .into_any_element(),
        // A label is the name's ground: a pill hugging its lines, under the tile's own fill.
        None => match wash {
            Some(wash) => div()
                .mt(space(1.5))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    lines()
                        .id(("file-grid-pill", i))
                        .test_support()
                        .min_w_0()
                        .max_w_full()
                        .px(space(1.))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(wash),
                )
                .into_any_element(),
            None => lines().mt(space(1.5)).w_full().into_any_element(),
        },
    }
}

/// A name on the two lines a tile has for it. A longer one ends in "…": without it, all that is left would go on the
/// second line, which is centered, and be cut off at both ends.
pub(super) fn two_lines(name: impl IntoElement) -> Div {
    div()
        .text_size(theme::size::XS)
        .line_height(rems(1.))
        .text_ellipsis()
        .line_clamp(2)
        .overflow_hidden()
        .child(name)
}

/// A tile, before it looks like one: what a screen reader says of it, and that what shows under the pointer asks it.
fn option(
    i: usize,
    paint: &Paint,
    aria: String,
    line: &str,
) -> impl Styled + StatefulInteractiveElement + ParentElement + FluentBuilder + IntoElement + use<> {
    div()
        .id(("file-grid-tile", i))
        .role(Role::ListBoxOption)
        .aria_label(aria)
        .aria_description(line.to_string())
        .aria_selected(paint.selected)
        .aria_position_in_set(i)
        .when(paint.shown_focus, StatefulInteractiveElement::aria_active_descendant)
        .test_support()
        .group(TILE_GROUP)
        .relative()
        .size_full()
        .min_w_0()
}

/// The tile's box: its look for the state it is in, and what a screen reader says of it.
fn tile_box(
    frame: &Frame,
    i: usize,
    paint: &Paint,
    faded: Option<f32>,
    aria: String,
    line: &str,
    cx: &App,
) -> impl Styled + StatefulInteractiveElement + ParentElement + IntoElement + use<> {
    let Paint {
        selected,
        fill,
        background,
        border,
        over,
        mark,
        ..
    } = *paint;
    // A print has the corners of paper, and lies on the sheet.
    let on_paper = theme::tiles(cx) == style::Tiles::Polaroid;
    let round = if on_paper {
        px(2.)
    } else {
        theme::size::RADIUS_TILE.now()
    };
    // A theme's frame round a card is the line of one that isn't marked.
    let card = (theme::tiles(cx) == style::Tiles::Card)
        .then(|| crate::art::frame(crate::art::Frame::Card, cx))
        .flatten();
    let border = if card.is_some() && !selected && fill != Fill::Dropping {
        border.opacity(0.)
    } else {
        border
    };
    option(i, paint, aria, line)
        .flex()
        .flex_col()
        .items_center()
        .px(space(1.5))
        .pt(space(2.))
        .rounded(round)
        .cut_as(theme::Cornered::Rows, cx)
        .border_1()
        .border_color(border)
        .bg(background)
        .text_color(theme::tokens(cx).foreground)
        .when(on_paper, |tile| tile.shadow(theme::elevation::raised(cx)))
        // Of the material a theme says cards are made of.
        .when(is_card(cx) && is_glass(Pane::Card, cx), |tile| {
            tile.pane(Pane::Card, background, cx)
        })
        .children(card)
        .when(fill == Fill::Easing, |tile| {
            tile.child(crate::components::file_list::calm::easing_fill(
                ("file-grid-select", (frame.fresh_turn << 24) | i),
                mark.fill,
                round,
            ))
        })
        .children(frame.rows.get(i).and_then(|entry| {
            dragged_mark::light(("file-grid-mark", i), (entry, selected), frame.onto.as_ref(), round, cx)
        }))
        .children(
            mark.line
                .filter(|_| selected && fill != Fill::Dropping)
                .map(|line| edge_line(line, LineAt::Foot)),
        )
        .children(
            (selected && fill != Fill::Dropping)
                .then(|| mark.trim(round, cx))
                .flatten(),
        )
        .when(fill == Fill::Dropping && frame.opening.is_some(), |tile| {
            let color = theme::tokens(cx).primary;
            tile.child(spring_bar("file-grid-spring", color))
        })
        .text_center()
        .when(!(fill == Fill::Dropping || selected && frame.inactive), |tile| {
            tile.hover(move |hover| hover.bg(over))
        })
        .when_some(faded, Styled::opacity)
}

/// What the pointer does on a tile: presses, hover and the tooltip.
fn pointer_handlers<T: StatefulInteractiveElement + FluentBuilder>(
    tile: T,
    frame: &Rc<Frame>,
    i: usize,
    renaming: bool,
) -> T {
    let on_down = frame.on_down.clone();
    let on_down_right = frame.on_down.clone();
    let on_down_middle = frame.on_down.clone();
    let on_up = frame.on_right_up.clone();
    let on_hover = frame.on_hover.clone();
    let tip_frame = frame.clone();
    tile.on_mouse_down(MouseButton::Left, move |event, window, cx| {
        cx.stop_propagation();
        on_down(&(i, event.clone()), window, cx);
    })
    .window_control_area(WindowControlArea::DragOut)
    .on_mouse_down(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_down_right(&(i, event.clone()), window, cx);
    })
    .on_mouse_down(MouseButton::Middle, move |event, window, cx| {
        cx.stop_propagation();
        on_down_middle(&(i, event.clone()), window, cx);
    })
    .on_mouse_up(MouseButton::Right, move |event, window, cx| {
        cx.stop_propagation();
        on_up(&(i, event.clone()), window, cx);
    })
    // Resting on any tile finds out about its item for the menu; hovering a folder also reads it ahead, and
    // a video gets its scrub overlay.
    .on_hover(move |hovered, window, cx| on_hover(&(i, *hovered), window, cx))
    // Not over the box being typed in.
    .when(!renaming, |tile| {
        tile.tooltip(move |window, cx| {
            let text = tip_frame
                .rows
                .get(i)
                .map(|entry| tooltip_text(&tip_frame, entry, theme::tokens(cx)))
                .unwrap_or_default();
            tooltip_under(text, window, cx)
        })
    })
}

/// The line under the name while Do the rest offers the item another: an arrow the way the text runs, then that name
/// in the accent color.
fn ghost_line(i: usize, name: &Arc<str>, t: &theme::Tokens) -> AnyElement {
    let arrow = if i18n::is_rtl() { '\u{2190}' } else { '\u{2192}' };
    div()
        .id(("file-grid-rest", i))
        .role(Role::Note)
        .aria_label(t!("New name: {name}", name = name.as_ref()))
        .test_support()
        .h(space(4.))
        .w_full()
        .flex_none()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(theme::size::XXS)
        .text_color(t.primary)
        .child(SharedString::from(format!(
            "{arrow} {}",
            isolate_name(name.as_ref().to_owned())
        )))
        .into_any_element()
}

/// The line under the name: what a folder read ahead holds, or the size or place. In the font for `numbers`, where it
/// says any and one was chosen.
fn peek_line(
    i: usize,
    shown_focus: bool,
    peek: Option<&Peek>,
    line: String,
    numbers: Option<&SharedString>,
    t: &theme::Tokens,
) -> AnyElement {
    let under = div()
        .h(space(4.))
        .w_full()
        .flex_none()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .text_size(theme::size::XXS)
        .text_color(t.muted_foreground)
        .in_numbers(numbers);
    match peek {
        Some(peek) => {
            let under = under
                .id(("file-grid-peek", i))
                .role(Role::Note)
                .aria_label(peek.facts.words.clone())
                .test_support()
                .child(peek.facts.line());
            if shown_focus {
                under
            } else {
                under.opacity(0.).group_hover(TILE_GROUP, |style| style.opacity(1.))
            }
            .into_any_element()
        }
        None => under.child(line).into_any_element(),
    }
}

/// What a screen reader says of a tile: its name, then what plugins say of it (`signs`), its label, tags and the comment's
/// first line, when it has them.
fn marked_name(name: &str, signs: &[&PluginMark], seen: Option<&Shown>, comment: Option<&str>) -> String {
    let label = seen
        .and_then(|seen| seen.label.as_deref())
        .map(|label| t!("label {name}", name = label));
    let tags = seen
        .filter(|seen| !seen.tags.is_empty())
        .map(|seen| t!("tags {list}", list = i18n::list(&seen.tags)));
    let comment = comment
        .and_then(|c| c.lines().map(str::trim).find(|l| !l.is_empty()))
        .map(|first| t!("comment: {first}", first = first));
    let mut parts: Vec<SharedString> = vec![name.to_owned().into()];
    parts.extend(signs.iter().map(|mark| sign_words(mark)));
    parts.extend([label, tags, comment].into_iter().flatten());
    i18n::join(&parts, i18n::Separator::Comma)
}

/// The fill of a label's pill: the label's own color washed by `theme::label_wash`, or for a label this PC lacks the
/// color its name gets as a tag, at the same strength.
pub(super) fn pill_wash(seen: &Shown, cx: &App) -> Option<Hsla> {
    let name = seen.label.as_deref()?;
    let own = seen
        .place
        .and_then(|place| crate::state::settings(cx).labels.get(place));
    Some(match own {
        Some(label) => theme::label_wash(label.color),
        None => Hsla {
            a: theme::label_wash(0).a,
            ..tag_color(name)
        },
    })
}

/// The small note beside a tile's dots: a comment is there, its words in the tooltip.
fn note_mark(i: usize, comment: &str, t: &theme::Tokens) -> impl IntoElement {
    let tip = SharedString::from(glint_model::marks::comment_brief(comment).into_owned());
    div()
        .id(("file-grid-note", i))
        .role(Role::Image)
        .aria_label(t!("Comment"))
        .aria_description(tip.clone())
        .test_support()
        .flex_none()
        .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        .child(
            icon(IconName::StickyNote)
                .size(rems(0.75))
                .text_color(t.muted_foreground),
        )
}

/// How far below its cell's top a tile's picture starts, in pixels: the cell's inset, the tile's border and its
/// padding.
pub(super) fn picture_top(rem: f32) -> f32 {
    rem * 0.625 + 1.
}

/// How dim a tile is drawn, if at all: hidden and cut items are dim, as Explorer does (`opacity-55`); the ones being
/// dragged out of the window dimmer (`opacity-45`).
pub(crate) fn faded(entry: &FileEntry, cut: &HashSet<PathBuf>, dragging: Option<&HashSet<PathBuf>>) -> Option<f32> {
    if dragging.is_some_and(|paths| paths.contains(&entry.path)) {
        Some(0.45)
    } else if is_hidden(entry) || cut.contains(&entry.path) {
        Some(0.55)
    } else {
        None
    }
}

/// What a corner mark shows: its icon, color and the words a screen reader says.
struct Mark {
    glyph: IconName,
    color: Hsla,
    label: SharedString,
}

/// File Explorer's marks for cloud files' states.
fn cloud_mark(state: CloudState, t: &theme::Tokens) -> Mark {
    match state {
        CloudState::Online => Mark {
            glyph: IconName::Cloud,
            color: t.primary,
            label: t!("Available when online"),
        },
        CloudState::Local => Mark {
            glyph: IconName::CircleCheck,
            color: t.success,
            label: t!("Available on this device"),
        },
        CloudState::Kept => Mark {
            glyph: IconName::CircleCheck,
            color: t.success,
            label: t!("Always available on this device"),
        },
        CloudState::Pending => Mark {
            glyph: IconName::RefreshCw,
            color: t.primary,
            label: t!("Sync pending"),
        },
    }
}

/// A key for a password, or a crossed-out file for what Glint can't read.
fn lock_mark(entry: &FileEntry, t: &theme::Tokens) -> Mark {
    let password = entry.attrs & glint_model::entries::attr::ENCRYPTED != 0;
    Mark {
        glyph: if password { IconName::KeyRound } else { IconName::FileX },
        color: t.warning,
        label: if password {
            t!("Password-protected")
        } else {
            t!("Compressed in a way Glint can't read")
        },
    }
}

/// These `pills` under one another in the thumbnail's top corner at the reading direction's end (`top-0.5 end-0.5`), each on
/// the background so it reads over any picture.
fn top_badges(pills: Vec<AnyElement>, t: &theme::Tokens) -> Div {
    let grounded = |pill| {
        div()
            .rounded(theme::size::RADIUS_SM)
            .bg(t.background.opacity(0.9))
            .child(pill)
    };
    let corner = div()
        .absolute()
        .top(space(0.5))
        .flex()
        .flex_col()
        .gap(space(0.5))
        .children(pills.into_iter().map(grounded));
    // End is the right in English and the left in Arabic.
    if i18n::is_rtl() {
        corner.items_start().left(space(0.5))
    } else {
        corner.items_end().right(space(0.5))
    }
}

/// A small mark for the thumbnail's bottom corner at the reading direction's end.
fn corner_mark(i: usize, what: &'static str, mark: Mark, cx: &App) -> AnyElement {
    let mark = div()
        .id((SharedString::from(format!("file-grid-{what}")), i))
        .role(Role::Image)
        .aria_label(mark.label)
        .test_support()
        .size(rems(1.))
        .child(icon(mark.glyph).size(rems(1.)).text_color(mark.color));
    chip(mark, cx).into_any_element()
}

/// The `mark` on a ground of its own: a green dot would be lost on a green page.
fn chip(mark: impl IntoElement, cx: &App) -> Div {
    row()
        .p(space(0.5))
        .rounded_full()
        .bg(theme::tokens(cx).background)
        .shadow(theme::elevation::raised(cx))
        .child(mark)
}

/// Puts `marks`, one after another in the reading direction, on the lower corner of a tile's picture at its `right` or its
/// left, and over the plate of the name that is there to stay.
fn on_corner(marks: impl IntoIterator<Item: IntoElement>, right: bool, (plate, corners): (Plate, Corners)) -> Div {
    let corner = row_start()
        .items_end()
        .gap(space(0.5))
        .absolute()
        .bottom(px(corners.foot))
        .pb(plate.foot())
        .children(marks);
    if right {
        corner.right(px(corners.side)).pr(space(1.))
    } else {
        corner.left(px(corners.side)).pl(space(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};

    /// A file's kind and size are set apart by the separator the language words, not by a " · " written in the code.
    #[test]
    fn a_files_kind_and_size_are_set_apart_by_the_languages_separator() {
        use glint_model::i18n::{Language, speaking};
        let entry = file("C:\\x", "a.txt", 2048, 1);
        let said = |language| speaking(language, || kind_and_size(&entry));
        assert_eq!(said(Language::En), format!("{} · 2.0 KB", type_label(&entry)));
        let apart = speaking(Language::Pseudo, || {
            i18n::join(&[type_label(&entry), "2.0 KB".to_string()], i18n::Separator::Dot)
        });
        assert_eq!(said(Language::Pseudo), apart);
    }

    #[test]
    fn a_tooltip_says_what_a_file_takes_up_on_the_disk_where_that_is_known() {
        use glint_model::i18n::{Language, speaking};
        let mut entry = file("C:\\x", "a.txt", 2048, 1);
        entry.on_disk = glint_model::entries::OnDisk::of(4096);
        let said = speaking(Language::En, || kind_and_size(&entry));
        assert_eq!(said, format!("{} · 2.0 KB · 4.0 KB on disk", type_label(&entry)));
    }

    #[test]
    fn cut_hidden_and_dragged_tiles_are_dimmed_by_how_much_the_web_app_dimmed_them() {
        let plain = file("C:\\x", "a.txt", 1, 1);
        let hidden = crate::explorer::fake::hidden("C:\\x", "h.txt");
        let none = HashSet::new();
        let only = |entry: &FileEntry| HashSet::from([entry.path.clone()]);
        assert_eq!(faded(&plain, &none, None), None);
        assert_eq!(faded(&hidden, &none, None), Some(0.55));
        assert_eq!(faded(&plain, &only(&plain), None), Some(0.55), "cut");
        // Being dragged out is dimmer than hidden or cut, whichever else it is.
        assert_eq!(faded(&plain, &none, Some(&only(&plain))), Some(0.45));
        assert_eq!(faded(&hidden, &only(&hidden), Some(&only(&hidden))), Some(0.45));
        // Another item being dragged doesn't dim this one.
        assert_eq!(faded(&plain, &none, Some(&only(&hidden))), None);
    }

    #[test]
    fn a_recycled_item_says_where_it_was_deleted_from() {
        let mut entry = file("C:\\bin", "a.txt", 1, 1);
        entry.attrs |= glint_model::entries::attr::RECYCLED;
        entry.origin = Some("C:\\Users\\me\\docs".into());
        assert_eq!(where_of(&RelativeTo::new(""), &entry), "C:\\Users\\me\\docs");
    }

    #[test]
    fn a_folders_size_shows_only_where_the_listing_has_it() {
        let mut dir = folder("C:\\x", "d");
        assert_eq!(size_text(&dir, false, None, false), "");
        assert_eq!(size_text(&dir, true, None, false), "");
        dir.size = 2048;
        assert_eq!(size_text(&dir, false, None, false), "");
        assert_eq!(size_text(&dir, true, None, false), "2.0 KB");
        assert_eq!(size_text(&file("C:\\x", "a", 1024, 1), false, None, false), "1.0 KB");
    }

    #[test]
    fn a_folder_measured_here_shows_its_size_and_one_being_measured_shows_an_ellipsis() {
        let dir = folder("C:\\x", "d");
        let measured = HashMap::from([("d".to_string(), 3 * 1024u64)]);
        assert_eq!(size_text(&dir, false, Some(&measured), false), "3.0 KB");
        assert_eq!(
            size_text(&dir, false, Some(&measured), true),
            "3.0 KB",
            "a size it has stays"
        );
        let other = folder("C:\\x", "other");
        assert_eq!(size_text(&other, false, Some(&measured), true), "…");
        assert_eq!(size_text(&other, false, Some(&measured), false), "");
        assert_eq!(size_text(&file("C:\\x", "a", 1024, 1), false, None, true), "1.0 KB");
    }
}
