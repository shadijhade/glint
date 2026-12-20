//! The size thumbnails are asked for at: the tiles' own, once the pane is as wide as it will be.
//!
//! Tiles fill their row, so they are another size at every step of a pane being resized, and a thumbnail is made for
//! one size. Until the pane rests the pictures that are there stand in, drawn at the tiles' size.

use super::{Context, FileGrid, GridRoom, PaneView, TabId, Task};
use glint_model::grid::TileSize;
use std::time::Duration;

/// How long a pane keeps its size before it counts as resting.
const RESTS_AFTER: Duration = Duration::from_millis(150);

/// What a grid shows and how, whatever room it has.
#[derive(PartialEq)]
struct Showing {
    tab: TabId,
    view: String,
    size: TileSize,
    /// The room, without its width and height.
    apart: GridRoom,
}

/// The size thumbnails were last asked for at.
#[derive(Default)]
pub(super) struct PictureSize {
    square: f32,
    /// What they were asked for; anything else is asked for at the size it has.
    showing: Option<Showing>,
    /// The wait for the pane to rest, and the tiles' size meanwhile.
    rest: Option<(f32, Task<()>)>,
}

impl FileGrid {
    /// The square to ask for thumbnails at, for tiles that hold one of `thumb` in `room` (which is `known`, rather than
    /// a guess).
    pub(super) fn settled_size(
        &mut self,
        pane: &PaneView,
        room: GridRoom,
        thumb: f32,
        known: bool,
        cx: &mut Context<Self>,
    ) -> f32 {
        let showing = Some(Showing {
            tab: pane.tab_id,
            view: pane.view_key.clone(),
            size: pane.tile_size,
            apart: GridRoom {
                width: 0.0,
                height: None,
                ..room
            },
        });
        let asked = &mut self.picture_size;
        let same = |size: f32| size.to_bits() == thumb.to_bits();
        if same(asked.square) || asked.showing != showing {
            *asked = PictureSize {
                square: thumb,
                // What was asked for at a guess is nothing to hold on to.
                showing: showing.filter(|_| known),
                rest: None,
            };
        } else if !asked.rest.as_ref().is_some_and(|(size, _)| same(*size)) {
            let wait = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(RESTS_AFTER).await;
                this.update(cx, |this, cx| {
                    this.picture_size.showing = None;
                    cx.notify();
                })
                .ok();
            });
            asked.rest = Some((thumb, wait));
        }
        asked.square
    }
}
