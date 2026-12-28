//! What takes the folders of a file drag, to open them beside the panes.
//!
//! A list under the pointer copies or moves what is dropped on it, so a folder that is to be opened needs a place of its
//! own. While folders are dragged over the window, a small island hangs over the panes. As the pointer comes to it, it
//! unfolds into the panes in small, and a folder that is held over those is held over the panes: where it would land is
//! lit in both.

use super::miniature::as_icon;
use super::{MosaicHand, VISITOR, mosaic, rect_of};
use crate::components::slim;
use crate::components::tab_strip::{Glyph, glyph_of, name_of};
use crate::explorer;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::{drops, i18n, t, theme};
use glint_model::format::plural;
use glint_model::location::Location;
use glint_model::mosaic::{Carry, Mosaic, Rect, Room, Spot, spot_under};
use glint_model::paths::{base_name, into_text};
use std::cell::Cell;
use std::rc::Rc;

/// How far from the top of the panes the island hangs, in pixels.
const TOP: f32 = 8.;
/// How wide the panes in small are at most, and how high at least and at most, in pixels.
const MAP: (f32, f32, f32) = (248., 104., 168.);
/// The room between two panes in small, in pixels.
const MAP_GAP: f32 = 4.;
/// How far from its edge the island unfolds, and stays unfolded, in pixels.
const NEAR: f32 = 14.;
/// The room around the panes in small, in pixels.
const MARGIN: f32 = 8.;

/// The island over a mosaic's panes that opens dragged folders among them. Put it over them in what holds the mosaic,
/// which must be `relative`: it draws nothing unless folders are being dragged over the window.
#[derive(IntoElement)]
pub struct TileIsland {
    hand: MosaicHand,
}

impl TileIsland {
    /// Over the mosaic that `hand` is of.
    #[must_use]
    pub fn new(hand: &MosaicHand) -> Self {
        Self { hand: hand.clone() }
    }

    /// The panes in small, as they would be with the dragged folders let go of now: each with the picture and the name of
    /// its folder, and the new one lit. `small` is what the picture keeps between frames.
    fn map(seen: &Seen, small: &MosaicHand, spot: Option<Spot<usize>>, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let explorer = explorer::explorer(cx).read(cx);
        let mut held = Carry::new_to(&seen.mosaic, VISITOR);
        held.put(spot);
        let laid = held.would().laid(&seen.room);
        let mut picture = mosaic(small, held.would(), |_, _, _| ()).in_small(MAP_GAP);
        for &(pane, rect) in &laid.panes {
            let new = pane == VISITOR;
            let (glyph, place, name) = if new {
                let folders = drops::folders(cx);
                let (place, name) = match folders {
                    [folder] => {
                        let name = base_name(&into_text(folder)).to_string();
                        (Some(Location::from_path(folder)), name)
                    }
                    _ => (None, plural(folders.len(), "folder")),
                };
                (Glyph::Folder, place, name)
            } else {
                let tab = explorer.pane_tab(pane);
                let place = tab.map(|tab| tab.location.clone());
                (glyph_of(explorer, tab), place, name_of(explorer, tab))
            };
            let tile = div()
                .size_full()
                .rounded(theme::size::RADIUS)
                .border_1()
                .border_color(if new { t.primary } else { transparent_black() })
                .bg(if new { t.primary.opacity(0.16) } else { t.accent })
                .overflow_hidden()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(2.))
                .px(px(4.))
                .text_size(theme::size::XS)
                .text_color(if new { t.foreground } else { t.muted_foreground })
                .child(glyph.picture(place.as_ref(), px(16.), true, cx))
                // A name for as long as there is room for some of it.
                .when(rect.w >= 48. && rect.h >= 40., |tile| {
                    tile.child(div().max_w_full().truncate().child(isolate(name)))
                });
            picture = picture.pane(pane, tile);
        }
        picture.into_any_element()
    }
}

/// The room of the panes in small, for panes that have a room of `shape`.
fn map_room(shape: Rect) -> Room {
    let (across, least, most) = MAP;
    let across = across.min(shape.w * 0.6).max(1.);
    let tall = (across * shape.h / shape.w.max(1.)).clamp(least, most);
    Room {
        rect: Rect::new(0., 0., across, tall),
        gap: MAP_GAP,
        least: 0.,
        rtl: i18n::is_rtl(),
    }
}

/// What the island is drawn from in a frame, and what its listeners go by.
struct Seen {
    mosaic: Mosaic<usize>,
    /// The room of the panes in small.
    room: Room,
    /// Where they were drawn.
    at: Rc<Cell<Bounds<Pixels>>>,
    /// The pointer is at the island: it is unfolded, or on its way there.
    near: Entity<bool>,
}

impl Seen {
    /// The panes with one more beside the active one.
    fn with_new_pane(&self, cx: &App) -> Mosaic<usize> {
        let explorer = explorer::explorer(cx).read(cx);
        let mut held = Carry::new_to(&self.mosaic, VISITOR);
        held.put(Some(explorer.spot_beside(explorer.active_pane())));
        held.would().clone()
    }

    /// Where folders that are held at `pointer`, over the island, would go: where the panes in small have it, or beside
    /// the active one.
    fn spot(&self, pointer: Point<Pixels>, cx: &App) -> Spot<usize> {
        let small = Room {
            rect: rect_of(self.at.get()),
            ..self.room
        };
        let (x, y) = (f32::from(pointer.x), f32::from(pointer.y));
        let held = spot_under(&self.mosaic.laid(&small), &small, x, y).filter(|_| *self.near.read(cx));
        held.unwrap_or_else(|| {
            let explorer = explorer::explorer(cx).read(cx);
            explorer.spot_beside(explorer.active_pane())
        })
    }

    /// Folders are dragged over the window: the island unfolds as they come to it, and says what a drop on it does.
    fn dragged_over(&self, hand: &MosaicHand, event: &DragMoveEvent<ExternalPaths>, window: &mut Window, cx: &mut App) {
        let pointer = event.event.position;
        drops::cover(Some(event.bounds), cx);
        let is_near = slim::is_at(None, event.bounds.dilate(px(NEAR)), pointer, cx);
        self.near.update(cx, |near, cx| {
            if *near != is_near {
                *near = is_near;
                cx.notify();
            }
        });
        let inside = slim::is_at(None, event.bounds, pointer, cx);
        if inside {
            let words = t!("Open side by side").to_string();
            let under = Under {
                copy: words.clone(),
                moves: words,
                ..Under::default()
            };
            drops::answer(cx, Answer::Accept(under));
        }
        if hand.visit(inside.then(|| self.spot(pointer, cx))) {
            window.refresh();
        }
    }
}

impl RenderOnce for TileIsland {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if !cx.has_active_drag() || drops::folders(cx).is_empty() {
            return div().into_any_element();
        }
        let Some((mosaic, shape)) = self.hand.last() else {
            return div().into_any_element();
        };
        let near = window.use_keyed_state("tile-island-near", cx, |_, _| false);
        let open = *near.read(cx);
        let small = window.use_keyed_state("tile-island-map", cx, |_, _| MosaicHand::default());
        let small = small.read(cx).clone();
        // 0 for folded, 1 for unfolded, and what is between on the way.
        let unfolded = f32::from(u8::from(open)) + settling("tile-island", usize::from(open), true, window, cx);
        let seen = Seen {
            mosaic,
            room: map_room(shape),
            at: Rc::default(),
            near,
        };
        let t = theme::tokens(cx);
        let measured = seen.at.clone();
        let map = div()
            .relative()
            .flex_none()
            .w(px(seen.room.rect.w * unfolded))
            .h(px(seen.room.rect.h * unfolded))
            .mt(px(MARGIN * unfolded))
            .overflow_hidden()
            .opacity(unfolded)
            .child(
                canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(Self::map(&seen, &small, self.hand.visiting(), cx));
        let label = row_start()
            .flex_none()
            .h(space(8.))
            .gap(space(2.))
            .child(as_icon(&seen.with_new_pane(cx), Some(VISITOR), px(16.), true, cx))
            .child(div().whitespace_nowrap().child(t!("Open side by side")));
        let (over, lands) = (self.hand.clone(), self.hand);
        let card = col()
            .id("tile-island")
            .test_support()
            .role(Role::Group)
            .aria_label(t!("Open side by side"))
            .occlude()
            .items_center()
            .px(px(MARGIN + 4. * (1. - unfolded)))
            .rounded(theme::size::RADIUS_FLOAT)
            .text_size(theme::size::SM)
            .floats(cx)
            .when(open, |card| card.border_color(t.primary))
            .overflow_hidden()
            .children((unfolded > 0.).then_some(map))
            .child(label)
            .on_drag_move(move |event, window, cx| seen.dragged_over(&over, event, window, cx))
            .on_drop(move |dropped: &ExternalPaths, _, cx| {
                let landed = lands.visit_lands();
                let folders: Vec<Location> = dropped.paths().iter().map(Location::from_path).collect();
                explorer::explorer(cx).update(cx, |e, cx| {
                    let spot = landed.unwrap_or_else(|| e.spot_beside(e.active_pane()));
                    e.tile_folders(folders, &spot, cx);
                });
            });
        div()
            .absolute()
            .top(px(TOP))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(arrives("tile-island-in", card, Arrival::from(0., -TOP * 2.)))
            .into_any_element()
    }
}
