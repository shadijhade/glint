//! One tile and one row of tiles: what the grid draws for the rows on screen (the `renderTile` and `renderRow` of
//! FileGrid.tsx). Everything a tile needs for a frame is gathered once in a [`Frame`] when the grid renders, so the
//! list callback that draws the visible rows only reads it.

use super::thumbnail::{Thumbnails, Want, thumbnail_square};
use crate::components::row_facts::{Media, RowFacts, Want as FactsWant};
use crate::components::{file_list::diff, git};
use crate::dialogs::tags::{tag_color, tag_dots};
use crate::explorer::Comparison;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::entries::{
    CloudState, DiffStatus, FileEntry, GitMarks, cloud_state, is_hidden, is_locked, is_recycled,
};
use glint_model::file_types::{kind_of, type_label};
use glint_model::format::{format_full_date, format_size};
use glint_model::grid::GridTile;
use glint_model::marks::{Shown, shown};
use glint_model::paths::parent_path;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// A listener made by the grid for its tiles' elements: they get the tile's index with the event.
pub(super) type Handler<E> = Rc<dyn Fn(&E, &mut Window, &mut App)>;

/// Rows of tiles asked for above and below the visible ones, so their thumbnails are in before they scroll in
/// (`overscan={2}` in the TypeScript).
const OVERSCAN_ROWS: usize = 2;

/// Everything the visible tiles need, gathered when the grid renders.
pub(super) struct Frame {
    pub rows: crate::explorer::Rows,
    pub selection: crate::explorer::Selection,
    /// The item the keyboard is on.
    pub focus: Option<String>,
    /// In the pane the keyboard isn't acting on: the selection shows muted, as in an unfocused window.
    pub inactive: bool,
    /// Tiles selected just now, whose fill eases in, and the turn that animation belongs to.
    pub fresh: Arc<HashSet<String>>,
    pub fresh_turn: usize,
    pub flashed: Arc<HashSet<String>>,
    /// Cut to the clipboard: dim until pasted.
    pub cut: Arc<HashSet<String>>,
    /// Being dragged out of the window: dim until the drag is over.
    pub dragging: Option<Arc<HashSet<String>>>,
    /// The folder tile that files dragged over the grid would be dropped into (`dropTarget`).
    pub drop_tile: Option<String>,
    /// Active File Lego recipe badge `(target_path, summary)` shown over `drop_tile`.
    pub drop_pill: Option<(String, String)>,
    /// A File Lego recipe that is arming on this tile's target `(target_path, turn)`: the ring filling around the badge.
    pub lego_arming: Option<(String, u64)>,
    pub tile: GridTile,
    pub cols: usize,
    /// How many rows of tiles there are.
    pub lines: usize,
    /// One column's width, pixels.
    pub col_w: f32,
    /// Items from many folders (search results, the Recycle Bin's) say where each is, under its name.
    pub located: bool,
    /// The open folder's subfolders measured by "Folder sizes", by name (none for search results).
    pub sizes: Option<Arc<HashMap<String, u64>>>,
    /// The sizes are being measured now: a folder with none yet says "…".
    pub measuring: bool,
    /// What Git says of the folder's items (lowercase name to mark): a pill on the thumbnail, ignored ones faded.
    pub git: Option<Arc<GitMarks>>,
    /// How the items differ from the other pane's (compare panes): a pill on the thumbnail, the same ones faded.
    pub diffs: Option<Arc<Comparison>>,
    pub recycled: bool,
    /// The Gallery's tiles are its photos alone: where each is shows in the list, and in its preview.
    pub gallery: bool,
    /// The folder that was searched: a result says where it is below it.
    pub scope: String,
    pub lane: String,
    pub scale: f32,
    pub tokens: theme::Tokens,
    pub thumbs: Entity<Thumbnails>,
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
    pub scrub: Option<(String, Entity<crate::components::preview::player::Scrub>)>,
    pub on_down: Handler<(usize, MouseDownEvent)>,
    pub on_right_up: Handler<(usize, MouseUpEvent)>,
    pub on_hover: Handler<(usize, bool)>,
    /// The rename box, drawn in place of the name of the item it is for.
    pub rename: Option<super::rename::RenameView>,
    /// What the folders read ahead hold (the one under the pointer, the one the keyboard is on): their tiles say it.
    pub peeks: Rc<Vec<crate::components::file_list::Peek>>,
    /// The window's rem, pixels.
    pub rem: f32,
    /// While the Color Wheel is open: what a photo's tile needs to show its palette dots.
    pub dots: Option<crate::components::color_wheel::Dots>,
    /// The list has just given way to the grid: each tile is on its way from its row, this far along.
    pub morph: Option<(crate::stage::Morph, f32)>,
}

/// What was last asked of the facts, so a frame that draws the same tiles asks nothing again.
pub(super) struct Asked {
    key: String,
    from: usize,
    to: usize,
    rows: usize,
}

/// The name tiles are a hover group under: what shows only while the pointer is on a tile asks it.
const TILE_GROUP: &str = "file-tile";

/// Where a search result is, below the folder that was searched ("" when right in it) (`relativeTo`).
pub(super) fn relative_to(scope: &str, path: &str) -> String {
    let folder = parent_path(path);
    if scope.is_empty() {
        return folder;
    }
    let base = scope.trim_end_matches(['\\', '/']).to_lowercase();
    let lower = folder.trim_end_matches(['\\', '/']).to_lowercase();
    if lower == base {
        return String::new();
    }
    for sep in ['\\', '/'] {
        let prefix = format!("{base}{sep}");
        if lower.starts_with(&prefix) {
            // `base` is lowercase and so is the prefix test, but the slice is from the original: same lengths for
            // every character that lowercases to one of its own length, which is all that a folder name has.
            return folder.chars().skip(base.chars().count() + 1).collect();
        }
    }
    folder
}

/// Where an item is, in a list of items from many folders: a search result's folder (below `scope`), or the folder
/// a recycled one was deleted from (`whereOf`).
pub(super) fn where_of(scope: &str, entry: &FileEntry) -> String {
    if is_recycled(entry) {
        entry.origin.clone().unwrap_or_default()
    } else {
        relative_to(scope, &entry.path)
    }
}

/// The size line under a tile: a file's size, a folder's where the listing has it (search results, the Recycle Bin:
/// `sizeOf` with `located`) or "Folder sizes" measured it, and "…" for a folder still being measured.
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

/// The text of a tile's tooltip (the `title` of the TypeScript's tile), built when it is asked for.
fn tooltip_text(frame: &Frame, entry: &FileEntry) -> SharedString {
    let mut lines = vec![entry.name.clone()];
    if frame.located && !frame.gallery {
        let place = where_of(&frame.scope, entry);
        if !place.is_empty() {
            lines.push(if frame.recycled {
                t!("deleted from {place}", place = place).to_string()
            } else {
                t!("in {place}", place = place).to_string()
            });
        }
    }
    if !entry.dir {
        lines.push(format!("{} · {}", type_label(entry), format_size(entry.size)));
    }
    let date = format_full_date(entry.modified);
    lines.push(if frame.recycled {
        t!("Deleted {date}", date = date).to_string()
    } else {
        date
    });
    // Git's line: the mark's sentence (a folder's says it of what is in it), or why the tile is faded.
    lines.extend(git_line(entry, frame.git.as_deref()));
    lines.join("\n").into()
}

/// The Git line of a tile's tooltip: the mark's sentence (a folder's says it of what is in it), or why the tile is
/// faded; none for an item Git has nothing to say of.
pub(super) fn git_line(entry: &FileEntry, marks: Option<&GitMarks>) -> Option<String> {
    let tracked = git::row_git(entry, marks);
    match tracked.badge {
        Some(badge) => Some(badge.title.to_string()),
        None if tracked.ignored => Some(t!("Git: left out by .gitignore").to_string()),
        None => None,
    }
}

/// The rows of tiles `range` (row numbers), as the list callback draws them. Also tells the thumbnail service what
/// is on screen, and frees what it let go of from the GPU's atlas.
pub(super) fn rows_in(frame: &Rc<Frame>, range: Range<usize>, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let cols = frame.cols.max(1);
    let len = frame.rows.len();
    let first = range.start.saturating_mul(cols).min(len);
    let end = range.end.saturating_mul(cols).min(len);
    // The list also asks for its first row alone, to measure it: that is no view of the grid, and telling the
    // service about it would make it drop the real ones and ask for them again every frame.
    let measuring = range == (0..1) && frame.lines > 1;
    if !measuring {
        show_thumbnails(
            frame,
            range.start.saturating_sub(OVERSCAN_ROWS).saturating_mul(cols).min(len)
                ..range.end.saturating_add(OVERSCAN_ROWS).saturating_mul(cols).min(len),
            cx,
        );
        ask_tags(
            frame,
            range.start.saturating_sub(OVERSCAN_ROWS).saturating_mul(cols).min(len)
                ..range.end.saturating_add(OVERSCAN_ROWS).saturating_mul(cols).min(len),
            cx,
        );
        for freed in frame.thumbs.update(cx, |thumbs, _| thumbs.take_evicted()) {
            window.drop_image(freed).ok();
        }
    }
    let rows = range
        .map(|r| {
            let mut tiles = Vec::with_capacity(cols);
            for i in (r * cols).max(first)..((r + 1) * cols).min(end) {
                if let Some(entry) = frame.rows.get(i) {
                    tiles.push(tile(frame, i, entry, cx));
                }
            }
            row_start()
                .id(("file-grid-row", r))
                .w_full()
                .h(px(frame.tile.height))
                .px(px(frame.tile.pad))
                .items_start()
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

/// Asks for the tags of the tiles in `items` (the ones on screen and two rows either side), unless that is what was
/// asked for last: reading them costs lookups, so a frame that draws the same tiles asks nothing.
fn ask_tags(frame: &Frame, items: Range<usize>, cx: &mut App) {
    if items.is_empty() {
        return;
    }
    let same = frame.asked.borrow().as_ref().is_some_and(|asked| {
        asked.key == frame.facts_key && (asked.from, asked.to, asked.rows) == (items.start, items.end, frame.rows.len())
    });
    if same {
        return;
    }
    *frame.asked.borrow_mut() = Some(Asked {
        key: frame.facts_key.clone(),
        from: items.start,
        to: items.end,
        rows: frame.rows.len(),
    });
    let want = FactsWant {
        tags: true,
        media: Media::None,
    };
    frame.facts.update(cx, |facts, cx| {
        facts.ask(&frame.facts_key, items.filter_map(|i| frame.rows.get(i)), want, cx)
    });
}

/// Tells the thumbnail service which thumbnails the rows in `items` need, if that changed since the last frame.
fn show_thumbnails(frame: &Frame, items: Range<usize>, cx: &mut App) {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    frame.lane.hash(&mut hasher);
    frame.tile.thumb.to_bits().hash(&mut hasher);
    frame.scale.to_bits().hash(&mut hasher);
    for i in items.clone() {
        if let Some(entry) = frame.rows.get(i) {
            (&entry.path, entry.modified, entry.size).hash(&mut hasher);
        }
    }
    let fingerprint = hasher.finish();
    if frame.shown.get() == fingerprint {
        return;
    }
    frame.shown.set(fingerprint);
    let wants: Vec<Want> = items
        .filter_map(|i| frame.rows.get(i))
        .filter_map(|entry| Want::for_entry(entry, frame.tile.thumb, frame.scale))
        .collect();
    let (viewer, lane) = (frame.viewer, frame.lane.clone());
    frame
        .thumbs
        .update(cx, |thumbs, cx| thumbs.show(viewer, &lane, wants, cx));
}

/// One tile (`renderTile`).
fn tile(frame: &Rc<Frame>, i: usize, entry: &FileEntry, cx: &App) -> AnyElement {
    let t = &frame.tokens;
    let selected = frame.selection.contains(&entry.path);
    let focused = frame.focus.as_deref() == Some(entry.path.as_str());
    let shown_focus = focused && !frame.inactive;
    let thumb = frame.tile.thumb;

    let dropping = frame.drop_tile.as_deref() == Some(entry.path.as_str());
    // Selected just now: the fill fades in (drawn first, under the tile's contents) instead of switching on.
    let easing =
        !frame.fresh.is_empty() && selected && !dropping && !frame.inactive && frame.fresh.contains(&entry.path);
    let background = if easing {
        hsla(0., 0., 0., 0.)
    } else if dropping {
        // `bg-primary/20 outline-primary`: the folder the files would go into.
        t.primary.opacity(0.20)
    } else if selected {
        // Tinted with the accent; a quiet gray in the pane the keyboard isn't in.
        if frame.inactive {
            t.selected_inactive
        } else {
            t.selected
        }
    } else if frame.flashed.contains(&entry.path) {
        // `glint-flash`: just arrived (created, pasted, dropped, renamed).
        t.primary.opacity(0.25)
    } else {
        hsla(0., 0., 0., 0.)
    };
    // The outline: strong on the folder files would go into and where the keyboard is when the selection doesn't
    // say (an item that isn't selected, or one of several); soft round everything selected.
    let border = if dropping || (shown_focus && (!selected || frame.selection.len() > 1)) {
        t.primary.opacity(0.85)
    } else if selected && !frame.inactive {
        t.primary.opacity(0.38)
    } else {
        hsla(0., 0., 0., 0.)
    };
    // What the pointer adds: a step up from wherever the tile is.
    let over = if selected && !frame.inactive {
        t.selected_hover
    } else {
        t.accent
    };

    let look = frame.thumbs.read(cx).look_arriving(entry, thumb, frame.scale);
    if look.arriving() {
        frame.arriving.set(true);
    }
    let kind = kind_of(entry);
    // Glint's own pictures fill most of the square: the folder nearly all of it, a page a little less.
    let icon_px = (thumb * if entry.dir { 0.92 } else { 0.84 }).round();
    let known = entry
        .dir
        .then(|| crate::explorer::explorer(cx).read(cx).known_id_of(&entry.path))
        .flatten();
    let mut square = match known {
        // Documents, Pictures…: the folder in the place's own color, its sign on it.
        Some(known) => div()
            .relative()
            .flex_none()
            .size(px(thumb))
            .flex()
            .items_center()
            .justify_center()
            .child(crate::art::known_folder(known, px(icon_px), cx)),
        None => thumbnail_square(&look, kind, thumb, icon_px, true, cx),
    };
    // How it differs from the other pane (top end) and Git's mark (top start) over the thumbnail.
    let tracked = git::row_git(entry, frame.git.as_deref());
    let status = frame.diffs.as_ref().and_then(|diffs| diffs.status(entry));
    if let Some(badge) = status.and_then(diff::diff_badge) {
        let pill = diff::badge_element(("file-grid-diff", i), &entry.name, &badge, cx);
        square = square.child(top_badge(true, pill, t));
    }
    if let Some(badge) = &tracked.badge {
        let pill = git::row::badge_element(("file-grid-git", i), &entry.name, badge, cx);
        square = square.child(top_badge(false, pill, t));
    }
    if let Some(state) = cloud_state(entry) {
        square = square.child(corner_mark(i, "cloud", cloud_mark(state, t), cx));
    }
    if is_locked(entry) {
        square = square.child(corner_mark(i, "lock", lock_mark(entry, t), cx));
    }
    // The item's tags, as the list's rows show them: small colored dots, on the thumbnail's bottom corner at the
    // reading direction's start (the cloud and lock marks are at its end).
    // Marks not read yet draw nothing; a label is the pill under the name, a comment the note beside the dots.
    let marks = frame.facts.read(cx).marks_of(&frame.facts_key, &entry.path);
    let seen = marks.map(|marks| shown(&crate::state::settings(cx).labels, marks));
    let comment = marks
        .and_then(|marks| marks.comment.as_deref())
        .filter(|c| !c.trim().is_empty());
    let dots = seen
        .as_ref()
        .and_then(|seen| tag_dots(("file-grid-tags", i), &seen.tags, cx));
    let note = comment.map(|comment| note_mark(i, comment, t));
    if dots.is_some() || note.is_some() {
        let corner = div()
            .absolute()
            .bottom(space(0.5))
            .flex()
            .items_center()
            .gap(space(0.5))
            .children(dots)
            .children(note);
        square = square.child(if i18n::is_rtl() {
            corner.right(space(0.5))
        } else {
            corner.left(space(0.5))
        });
    }

    // While the Color Wheel is open, a photo's dominant colors from the palettes already known: dots that show under
    // the pointer, and that set the wheel on their exact color.
    if let Some(dots) = frame.dots.as_ref().filter(|_| !entry.dir)
        && let Some(row) = palette_dots(i, dots, entry, shown_focus, t)
    {
        square = square.child(row);
    }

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

    let location = if frame.located && !frame.gallery {
        where_of(&frame.scope, entry)
    } else {
        String::new()
    };
    let size = size_text(entry, frame.located, frame.sizes.as_deref(), frame.measuring);
    let line = if location.is_empty() { size } else { location };
    // A folder read ahead says what it holds on the line where a file says its size: while the pointer is on its
    // tile, and on the tile the keyboard is on. One whose size was measured keeps saying that.
    let peek = (entry.dir && line.is_empty())
        .then(|| frame.peeks.iter().find(|peek| peek.path == entry.path))
        .flatten()
        .map(|peek| peek.words.clone());

    let on_down = frame.on_down.clone();
    let on_down_right = frame.on_down.clone();
    let on_down_middle = frame.on_down.clone();
    let on_up = frame.on_right_up.clone();
    let on_hover = frame.on_hover.clone();
    let tip_frame = frame.clone();
    let faded = faded(entry, &frame.cut, frame.dragging.as_deref(), tracked.ignored);
    // The same in both panes: dimmer (`opacity-60`, which wins over the other dimming), unless selected.
    let faded = if !selected && status == Some(DiffStatus::Same) {
        Some(diff::SAME_OPACITY)
    } else {
        faded
    };
    let name = entry.name.clone();
    let aria = marked_name(&name, seen.as_ref(), comment);
    let wash = seen.as_ref().and_then(|seen| pill_wash(seen, cx));
    let renaming = frame.rename.as_ref().filter(|rename| rename.path == entry.path);
    // The name under the thumbnail, or the box that renames it.
    let label = match renaming {
        Some(rename) => super::rename::box_element(rename, t),
        // A label is the name's ground: a pill hugging its lines, under the tile's own fill.
        None => match wash {
            Some(wash) => div()
                .mt(space(1.5))
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .id(("file-grid-pill", i))
                        .test_support()
                        .min_w_0()
                        .max_w_full()
                        .px(space(1.))
                        .rounded(theme::size::RADIUS_SM)
                        .bg(wash)
                        .text_size(theme::size::XS)
                        .line_height(rems(1.))
                        .line_clamp(2)
                        .overflow_hidden()
                        .child(isolate(name.clone())),
                )
                .into_any_element(),
            None => div()
                .mt(space(1.5))
                .w_full()
                .text_size(theme::size::XS)
                .line_height(rems(1.))
                .line_clamp(2)
                .overflow_hidden()
                .child(isolate(name.clone()))
                .into_any_element(),
        },
    };
    let renaming = renaming.is_some();

    let cell = div()
        // A cell of the row's grid; the tile inside is inset by 2 px (`m-0.5`).
        .w(px(frame.col_w))
        .h_full()
        .flex_none()
        .p(space(0.5))
        .child(
            div()
                .id(("file-grid-tile", i))
                .role(Role::ListBoxOption)
                .aria_label(aria)
                .aria_description(line.clone())
                .aria_selected(selected)
                .aria_position_in_set(i + 1)
                .aria_size_of_set(frame.rows.len())
                .when(shown_focus, |tile| tile.aria_active_descendant())
                .test_support()
                .group(TILE_GROUP)
                .size_full()
                .min_w_0()
                .flex()
                .flex_col()
                .items_center()
                .px(space(1.5))
                .pt(space(2.))
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(border)
                .bg(background)
                .when(easing, |tile| {
                    tile.relative().child(crate::components::file_list::calm::easing_fill(
                        ("file-grid-select", (frame.fresh_turn << 24) | i),
                        t.selected,
                        theme::size::RADIUS_LG,
                    ))
                })
                .text_center()
                .when(!dropping && !(selected && frame.inactive), |tile| {
                    tile.hover(move |hover| hover.bg(over))
                })
                .when_some(faded, |tile, opacity| tile.opacity(opacity))
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    on_down(&(i, event.clone()), window, cx)
                })
                .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    on_down_right(&(i, event.clone()), window, cx)
                })
                .on_mouse_down(MouseButton::Middle, move |event, window, cx| {
                    cx.stop_propagation();
                    on_down_middle(&(i, event.clone()), window, cx)
                })
                .on_mouse_up(MouseButton::Right, move |event, window, cx| {
                    cx.stop_propagation();
                    on_up(&(i, event.clone()), window, cx)
                })
                // Resting on any tile finds out about its item for the menu; hovering a folder also reads it ahead
                // (`hoverFolder` and `leaveFolder`), and a video gets its scrub overlay.
                .on_hover(move |hovered, window, cx| on_hover(&(i, *hovered), window, cx))
                // Not over the box being typed in.
                .when(!renaming, |tile| {
                    tile.tooltip(move |window, cx| {
                        let text = tip_frame
                            .rows
                            .get(i)
                            .map(|entry| tooltip_text(&tip_frame, entry))
                            .unwrap_or_default();
                        crate::kit::tooltip_under(text, window, cx)
                    })
                })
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
                .child(label)
                .child({
                    let under = div()
                        .h(space(4.))
                        .w_full()
                        .flex_none()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(theme::size::XXS)
                        .text_color(t.muted_foreground);
                    match peek {
                        Some(words) => {
                            let under = under
                                .id(("file-grid-peek", i))
                                .role(Role::Note)
                                .aria_label(words.clone())
                                .test_support()
                                .child(crate::kit::rtl_line(words));
                            if shown_focus {
                                under
                            } else {
                                under.opacity(0.).group_hover(TILE_GROUP, |style| style.opacity(1.))
                            }
                            .into_any_element()
                        }
                        None => under.child(line).into_any_element(),
                    }
                }),
        );
    // Hop mode (Alt+J): the tile is a target, and a hint on it acts as a click on it.
    let cell = crate::components::hop::mark(cell, || {
        let (on_down, path) = (frame.on_down.clone(), entry.path.clone());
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
    });
    // The list has just given way to the grid: the tile is on its way from its row, its picture out of the
    // row's.
    let flying = frame
        .morph
        .as_ref()
        .and_then(|(morph, along)| Some((morph.from(&entry.path, cx)?, *along)));
    match flying {
        Some((from, along)) => {
            let picture = (px(picture_top(frame.rem)), px(thumb));
            crate::stage::flown(cell, from, Some(picture), along).into_any_element()
        }
        None => cell.into_any_element(),
    }
}

/// What a screen reader says of a tile: its name, then its label, tags and the comment's first line, when it has them.
fn marked_name(name: &str, seen: Option<&Shown>, comment: Option<&str>) -> String {
    let mut said = name.to_string();
    if let Some(label) = seen.and_then(|seen| seen.label.as_deref()) {
        said = format!("{said}, {}", t!("label {name}", name = label));
    }
    if let Some(seen) = seen.filter(|seen| !seen.tags.is_empty()) {
        said = format!("{said}, {}", t!("tags {list}", list = seen.tags.join(", ")));
    }
    if let Some(first) = comment.and_then(|c| c.lines().map(str::trim).find(|l| !l.is_empty())) {
        said = format!("{said}, {}", t!("comment: {first}", first = first));
    }
    said
}

/// The fill of a label's pill: the label's own color washed by `theme::label_wash`, or for a label this PC lacks the
/// color its name gets as a tag, at the same strength.
pub(super) fn pill_wash(seen: &Shown, cx: &App) -> Option<Hsla> {
    let name = seen.label.as_deref()?;
    let own = seen
        .place
        .and_then(|place| crate::state::settings(cx).labels.get(place));
    Some(match own {
        Some(label) => theme::label_wash(label.color, cx),
        None => Hsla {
            a: theme::label_wash(0, cx).a,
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
        .tooltip(move |window, cx| crate::kit::tooltip(tip.clone(), window, cx))
        .child(
            icon(IconName::StickyNote)
                .size(rems(0.75))
                .text_color(t.muted_foreground),
        )
}

/// The palette dots of a photo's tile: its dominant colors (the ones that are more than a sliver of it), small
/// circles in a pill at the end corner of the picture, shown while the pointer is on the tile (or the keyboard is on
/// it). Pressing one sets the Color Wheel on that exact color. `None` when no palette is known for the photo: a
/// tile never makes one.
pub(super) fn palette_dots(
    i: usize,
    dots: &crate::components::color_wheel::Dots,
    entry: &FileEntry,
    always: bool,
    t: &theme::Tokens,
) -> Option<AnyElement> {
    let palette = crate::components::color_wheel::palette_for(&dots.palettes, &entry.path)?;
    let tab = dots.tab;
    let colors = palette
        .colors
        .iter()
        .zip(palette.weights)
        .enumerate()
        .filter(|(_, (_, weight))| *weight >= DOT_MIN_WEIGHT)
        .map(|(k, (color, _))| {
            let color = *color;
            let rgb = glint_model::oklab::oklab_to_srgb(color);
            let hex = format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]);
            div()
                .id(("file-grid-dot", i * 3 + k))
                .role(Role::Button)
                .aria_label(t!("Use #{hex} from {name}", hex = hex, name = entry.name.clone()))
                .test_support()
                .size(space(3.))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(gpui_kit::white().opacity(0.9))
                .bg(crate::components::color_wheel::srgb_hsla(rgb))
                .cursor_pointer()
                // A press on a dot is not a press on the tile: it doesn't select it or begin a drag.
                .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                    cx.stop_propagation();
                    crate::components::color_wheel::pick(cx, tab, color);
                })
        })
        .collect::<Vec<_>>();
    if colors.is_empty() {
        return None;
    }
    let pill = div()
        .id(("file-grid-dots", i))
        .absolute()
        .bottom(space(0.5))
        .flex()
        .items_center()
        .gap(space(1.))
        .px(space(1.))
        .py(space(0.5))
        .rounded_full()
        .bg(t.popover.opacity(0.88))
        .border_1()
        .border_color(t.stroke)
        .children(colors);
    // At the reading direction's end, opposite the tags' dots.
    let pill = if i18n::is_rtl() {
        pill.left(space(0.5))
    } else {
        pill.right(space(0.5))
    };
    Some(if always {
        pill.into_any_element()
    } else {
        pill.opacity(0.)
            .group_hover(TILE_GROUP, |style| style.opacity(1.))
            .into_any_element()
    })
}

/// A palette color that covers less than this share of the photo gets no dot.
const DOT_MIN_WEIGHT: f32 = 0.04;

/// How far below its cell's top a tile's picture starts, in pixels: the cell's inset, the tile's border and its
/// padding.
pub(super) fn picture_top(rem: f32) -> f32 {
    rem * 0.625 + 1.
}

/// How dim a tile is drawn, if at all: hidden and cut items, and the ones `.gitignore` leaves out, are dim, as Explorer does (`opacity-55`); the ones being
/// dragged out of the window dimmer (`opacity-45`).
pub(super) fn faded(
    entry: &FileEntry,
    cut: &HashSet<String>,
    dragging: Option<&HashSet<String>>,
    ignored: bool,
) -> Option<f32> {
    if dragging.is_some_and(|paths| paths.contains(&entry.path)) {
        Some(0.45)
    } else if is_hidden(entry) || cut.contains(&entry.path) || ignored {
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

/// File Explorer's marks for cloud files' states (`CLOUD_MARKS`).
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

/// A key for a password, or a crossed-out file for what Glint can't read (`LockMark`, `lockReason`).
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

/// A pill over the thumbnail's top corner at the reading direction's end (`end_side`: the diff badge,
/// `top-0.5 end-0.5`) or start (Git's mark, `top-0.5 start-0.5`), on the background so it reads over any picture.
fn top_badge(end_side: bool, pill: impl IntoElement, t: &theme::Tokens) -> Div {
    let corner = div()
        .absolute()
        .top(space(0.5))
        .rounded(theme::size::RADIUS_SM)
        .bg(t.background.opacity(0.9))
        .child(pill);
    // End is the right in English and the left in Arabic; start the other way round.
    if end_side != i18n::is_rtl() {
        corner.right(space(0.5))
    } else {
        corner.left(space(0.5))
    }
}

/// A small mark on the thumbnail's bottom corner at the reading direction's end (`absolute bottom-0.5 end-0.5 size-4`).
fn corner_mark(i: usize, what: &'static str, mark: Mark, _cx: &App) -> impl IntoElement {
    let corner = div()
        .id((SharedString::from(format!("file-grid-{what}")), i))
        .role(Role::Image)
        .aria_label(mark.label)
        .test_support()
        .absolute()
        .bottom(space(0.5))
        .size(rems(1.))
        .child(icon(mark.glyph).size(rems(1.)).text_color(mark.color));
    if i18n::is_rtl() {
        corner.left(space(0.5))
    } else {
        corner.right(space(0.5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder};

    #[test]
    fn results_say_where_they_are_below_the_folder_searched() {
        assert_eq!(relative_to("C:\\Users\\me", "C:\\Users\\me\\a.txt"), "");
        assert_eq!(relative_to("C:\\Users\\me", "C:\\Users\\me\\docs\\a.txt"), "docs");
        assert_eq!(
            relative_to("C:\\Users\\me\\", "C:\\USERS\\me\\docs\\old\\a.txt"),
            "docs\\old"
        );
        assert_eq!(relative_to("C:\\Users\\me", "D:\\other\\a.txt"), "D:\\other");
        // Searching everything has no scope: the whole folder.
        assert_eq!(relative_to("", "D:\\other\\a.txt"), "D:\\other");
    }

    #[test]
    fn cut_hidden_and_dragged_tiles_are_dimmed_by_how_much_the_web_app_dimmed_them() {
        let plain = file("C:\\x", "a.txt", 1, 1);
        let hidden = crate::explorer::fake::hidden("C:\\x", "h.txt");
        let none = HashSet::new();
        let only = |entry: &FileEntry| HashSet::from([entry.path.clone()]);
        assert_eq!(faded(&plain, &none, None, false), None);
        assert_eq!(faded(&hidden, &none, None, false), Some(0.55));
        assert_eq!(faded(&plain, &only(&plain), None, false), Some(0.55), "cut");
        // Being dragged out is dimmer than hidden or cut, whichever else it is.
        assert_eq!(faded(&plain, &none, Some(&only(&plain)), false), Some(0.45));
        assert_eq!(faded(&hidden, &only(&hidden), Some(&only(&hidden)), false), Some(0.45));
        // Another item being dragged doesn't dim this one.
        assert_eq!(faded(&plain, &none, Some(&only(&hidden)), false), None);
    }

    #[test]
    fn the_tooltip_says_what_git_says_of_a_tile_and_why_an_ignored_one_is_faded() {
        use glint_model::entries::GitMark;
        let marks: GitMarks = [
            ("a.txt".to_string(), GitMark::Modified),
            ("docs".to_string(), GitMark::Modified),
            ("out.log".to_string(), GitMark::Ignored),
            ("ملف.txt".to_string(), GitMark::Untracked),
        ]
        .into();
        let say = |entry: &FileEntry| git_line(entry, Some(&marks));
        assert_eq!(
            say(&file("C:\\x", "a.txt", 1, 1)).as_deref(),
            Some("Git: changed since it was committed")
        );
        assert_eq!(
            say(&folder("C:\\x", "docs")).as_deref(),
            Some("Git: something in here changed since it was committed"),
            "a folder's says it of what is in it"
        );
        assert_eq!(
            say(&file("C:\\x", "out.log", 1, 1)).as_deref(),
            Some("Git: left out by .gitignore")
        );
        assert_eq!(
            say(&file("C:\\x", "ملف.txt", 1, 1)).as_deref(),
            Some("Git: new, not added yet")
        );
        assert_eq!(say(&file("C:\\x", "other.txt", 1, 1)), None);
        assert_eq!(
            git_line(&file("C:\\x", "a.txt", 1, 1), None),
            None,
            "outside a repository"
        );
    }

    #[test]
    fn an_ignored_tile_is_dim_like_a_hidden_one() {
        let plain = file("C:\\x", "a.txt", 1, 1);
        let none = HashSet::new();
        assert_eq!(faded(&plain, &none, None, true), Some(0.55));
        let dragged = HashSet::from([plain.path.clone()]);
        assert_eq!(faded(&plain, &none, Some(&dragged), true), Some(0.45));
    }

    #[test]
    fn a_recycled_item_says_where_it_was_deleted_from() {
        let mut entry = file("C:\\bin", "a.txt", 1, 1);
        entry.attrs |= glint_model::entries::attr::RECYCLED;
        entry.origin = Some("C:\\Users\\me\\docs".into());
        assert_eq!(where_of("", &entry), "C:\\Users\\me\\docs");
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

    /// A tile's palette dots on their own, over a photo whose palette is known.
    struct DotsProbe {
        dots: crate::components::color_wheel::Dots,
        entry: FileEntry,
        always: bool,
    }

    impl Render for DotsProbe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let t = theme::tokens(cx).clone();
            div()
                .relative()
                .size(px(200.))
                .children(palette_dots(0, &self.dots, &self.entry, self.always, &t))
        }
    }

    #[gpui_kit::test]
    fn a_photos_dots_name_their_colors_and_press_one_to_set_the_wheel_on_it(cx: &mut gpui_kit::TestAppContext) {
        use crate::components::color_wheel::{self, Dots};
        use crate::explorer::{NavOptions, explorer};
        use crate::testing;
        use glint_model::oklab::{ColorFilter, Palette3, oklab_to_srgb, srgb_to_oklab};
        use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
        let _guard = testing::lock();
        let disk = crate::explorer::fake::FakeDisk::new();
        // An Arabic name too: file names often are.
        disk.folder(
            "C:\\Photos",
            vec![
                file("C:\\Photos", "sky.jpg", 1, 1),
                file("C:\\Photos", "\u{0635}\u{0648}\u{0631}\u{0629}.jpg", 1, 1),
            ],
        );
        cx.update(|cx| {
            testing::init(cx);
            crate::explorer::init_with(cx, disk.source());
        });
        cx.update(|cx| {
            explorer(cx).update(cx, |e, cx| e.navigate("C:\\Photos", NavOptions::default(), cx));
        });
        cx.run_until_parked();
        let tab = cx.update(|cx| explorer(cx).read(cx).active_tab_id());
        assert!(
            cx.update(|cx| color_wheel::dots_of(cx, tab)).is_none(),
            "no dots while the wheel is closed"
        );

        let (sky, dusk, haze) = (
            srgb_to_oklab(60, 140, 230),
            srgb_to_oklab(250, 120, 60),
            srgb_to_oklab(200, 200, 200),
        );
        let mut palettes = std::collections::HashMap::new();
        for name in [
            "c:\\photos\\sky.jpg",
            "c:\\photos\\\u{0635}\u{0648}\u{0631}\u{0629}.jpg",
        ] {
            palettes.insert(
                name.to_string(),
                Palette3 {
                    colors: [sky, dusk, haze],
                    // The third is a sliver: no dot.
                    weights: [0.6, 0.38, 0.02],
                },
            );
        }
        let dots = Dots {
            tab,
            palettes: Arc::new(palettes),
        };
        for (name, rtl) in [("sky.jpg", false), ("\u{0635}\u{0648}\u{0631}\u{0629}.jpg", true)] {
            testing::set_rtl(rtl);
            let entry = file("C:\\Photos", name, 1, 1);
            let (mut visual, _) = testing::open_window(cx, |_, cx| {
                cx.new(|_| DotsProbe {
                    dots: dots.clone(),
                    entry: entry.clone(),
                    always: false,
                })
            });
            let hex = |c| {
                let rgb = oklab_to_srgb(c);
                format!("{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
            };
            let label = |c| format!("Use #{} from {name}", hex(c));
            let found = |visual: &mut gpui_kit::VisualTestContext, text: &str| {
                visual.update(|window, cx| {
                    window.render_frame(cx);
                    window.try_find_by_label(text).and_then(|e| e.role())
                })
            };
            assert_eq!(found(&mut visual, &label(sky)), Some(Role::Button));
            assert_eq!(found(&mut visual, &label(dusk)), Some(Role::Button));
            assert_eq!(found(&mut visual, &label(haze)), None, "a sliver gets no dot");

            // With nothing picked, a dot makes the filter on its exact color.
            visual.update(|_, cx| explorer(cx).update(cx, |e, cx| e.set_color_filter(None, Some(tab), cx)));
            let at = visual.update(|window, cx| {
                window.render_frame(cx);
                window.find(("file-grid-dot", 1usize)).bounds().center()
            });
            visual.simulate_mouse_down(at, MouseButton::Left, gpui_kit::Modifiers::default());
            visual.simulate_mouse_up(at, MouseButton::Left, gpui_kit::Modifiers::default());
            let filter = visual.update(|_, cx| explorer(cx).read(cx).tab(tab).and_then(|t| t.color_filter));
            assert_eq!(
                filter.map(|f| f.target),
                Some(dusk),
                "the exact color, not a wheel point near it"
            );

            // With a chord, it sets the color the wheel is on and leaves the others.
            let chord = ColorFilter::new(haze).with_added(sky);
            visual.update(|_, cx| {
                explorer(cx).update(cx, |e, cx| e.set_color_filter(Some(chord), Some(tab), cx));
                color_wheel::shared(cx).update(cx, |m, cx| m.select(tab, 1, cx));
            });
            let at = visual.update(|window, cx| {
                window.render_frame(cx);
                window.find(("file-grid-dot", 1usize)).bounds().center()
            });
            visual.simulate_mouse_down(at, MouseButton::Left, gpui_kit::Modifiers::default());
            visual.simulate_mouse_up(at, MouseButton::Left, gpui_kit::Modifiers::default());
            let picked = visual
                .update(|_, cx| explorer(cx).read(cx).tab(tab).and_then(|t| t.color_filter))
                .expect("a filter");
            assert_eq!((picked.target, picked.target_at(1)), (haze, Some(dusk)));
            visual.update(|_, cx| color_wheel::shared(cx).update(cx, |m, cx| m.select(tab, 0, cx)));
        }
        testing::set_rtl(false);
    }
}
