//! What takes a tab, or a place of the sidebar, that is dragged over the panes: it is tiled where it is let go of.

use super::MosaicHand;
use crate::components::sidebar::{self, DraggedPlace};
use crate::components::slim;
use crate::components::tab_strip::{self, DraggedTab};
use crate::explorer;
use crate::kit::prelude::*;
use crate::t;

/// The layer over a mosaic's panes that takes a dragged tab and a dragged place. Put it last in what holds the mosaic,
/// which must be `relative`: it draws nothing, and takes no mouse, unless one of them is being dragged.
#[derive(IntoElement)]
pub struct TileZone {
    hand: MosaicHand,
}

impl TileZone {
    /// Over the mosaic that `hand` is of.
    #[must_use]
    pub fn new(hand: &MosaicHand) -> Self {
        Self { hand: hand.clone() }
    }

    /// Lights the place that what is dragged would land in, or none outside the panes and where it can't land.
    fn held_over<T>(hand: &MosaicHand, event: &DragMoveEvent<T>, lands: bool, window: &mut Window, cx: &App) {
        let at = event.event.position;
        let spot = Some(at)
            .filter(|at| lands && slim::is_at(None, event.bounds, *at, cx))
            .and_then(|at| hand.spot_at(at));
        if hand.visit(spot) {
            window.refresh();
        }
    }
}

impl RenderOnce for TileZone {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        if !tab_strip::tab_is_dragged(cx) && !sidebar::place_is_dragged(cx) {
            return div().into_any_element();
        }
        let (tab_over, tab_lands) = (self.hand.clone(), self.hand.clone());
        let (place_over, place_lands) = (self.hand.clone(), self.hand);
        div()
            .id("tile-zone")
            .test_support()
            .role(Role::Group)
            .aria_label(t!("Open side by side"))
            .absolute()
            .inset_0()
            .on_drag_move(move |event: &DragMoveEvent<DraggedTab>, window, cx| {
                // A tab whose own folders are on screen has nowhere to go among them.
                let id = event.drag(cx).id;
                let explorer = explorer::explorer(cx).read(cx);
                let own = explorer.set_of(id).is_some() && explorer.lead_of(explorer.active_tab_id()) == id;
                Self::held_over(&tab_over, event, !own, window, cx);
            })
            .on_drop(move |dragged: &DraggedTab, _, cx| {
                tab_strip::drop_taken();
                if let Some(spot) = tab_lands.visit_lands() {
                    let id = dragged.id;
                    explorer::explorer(cx).update(cx, |e, cx| e.tile_tab(id, &spot, cx));
                }
            })
            .on_drag_move(move |event: &DragMoveEvent<DraggedPlace>, window, cx| {
                let lands = event.drag(cx).folder().is_some();
                Self::held_over(&place_over, event, lands, window, cx);
            })
            .on_drop(move |dragged: &DraggedPlace, _, cx| {
                if let Some((spot, folder)) = place_lands.visit_lands().zip(dragged.folder().cloned()) {
                    explorer::explorer(cx).update(cx, |e, cx| e.tile_folder(folder, &spot, cx));
                }
            })
            .into_any_element()
    }
}
