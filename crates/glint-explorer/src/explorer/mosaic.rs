//! How the panes are laid out in the window: side by side, one above the other, and how much room each has.

use super::model::Explorer;
use super::types::ExplorerEvent;
use glint_model::mosaic::{Mosaic, Room, Saved, Seam, Side, Spot};
use glint_model::num::nearest_f32;
use gpui_kit::Context;

impl Explorer {
    /// How the panes on screen are laid out, each by its number: as they were last arranged, or side by side from the
    /// start edge.
    #[must_use]
    pub fn mosaic(&self) -> Mosaic<usize> {
        self.arranged_for(self.shown_panes().len())
    }

    /// The arrangement of `panes` panes: the one kept, when it is of exactly that many.
    pub(super) fn arranged_for(&self, panes: usize) -> Mosaic<usize> {
        if is_of(&self.arranged, panes) {
            return self.arranged.clone();
        }
        let mut side_by_side = Mosaic::of(0);
        for pane in 1..panes {
            side_by_side.place(pane, &Spot::Edge(Side::End));
        }
        if let Some(share) = self.first_share.filter(|_| panes == 2) {
            side_by_side.set_share_of(0, nearest_f32(share));
        }
        side_by_side
    }

    /// How much of the room it shares with the second pane the first one has, while two panes are on screen: what
    /// Settings keep as their split.
    #[must_use]
    pub fn first_share(&self) -> Option<f64> {
        let two = self.shown_panes().len() == 2;
        self.mosaic().share_of(0).filter(|_| two).map(f64::from)
    }

    /// Settings' split of two panes changed: the first one gets §share§ of the room they share, or half of it. That
    /// holds for two panes opened later too.
    pub fn set_first_share(&mut self, share: Option<f64>, cx: &mut Context<Self>) {
        self.first_share = share;
        if self.panes.len() != 2 {
            return;
        }
        let mut mosaic = self.arranged_for(2);
        if mosaic.set_share_of(0, nearest_f32(share.unwrap_or(0.5))) && mosaic != self.arranged {
            self.arranged = mosaic;
            self.save_session(cx);
            cx.notify();
        }
    }

    /// The arrangement to keep with the session: none for a single pane.
    pub(super) fn arranged_saved(&self) -> Option<Saved> {
        (self.panes.len() > 1).then(|| self.arranged_for(self.panes.len()).saved())
    }

    /// Takes the arrangement a session was kept with, if it is one of `panes` panes.
    pub(super) fn arrange_as_saved(&mut self, saved: Option<&Saved>, panes: usize) {
        let kept = saved.and_then(|saved| Mosaic::from_saved(saved, panes));
        self.arranged = kept.unwrap_or_else(|| Mosaic::of(0));
    }

    /// Lays the panes on screen out as `mosaic` has them. False, with nothing changed, when it isn't a mosaic of
    /// exactly those panes.
    pub fn set_mosaic(&mut self, mosaic: Mosaic<usize>, cx: &mut Context<Self>) -> bool {
        if !is_of(&mosaic, self.shown_panes().len()) {
            return false;
        }
        if self.arranged != mosaic {
            self.arranged = mosaic;
            cx.emit(ExplorerEvent::TabsChanged);
            self.changed(cx);
        }
        true
    }

    /// A seam between panes is dragged to `to` in `room` ([`Mosaic::drag_seam`]). The session is kept once the seam
    /// is let go of ([`Explorer::seam_released`]), not at every step.
    pub fn drag_seam(&mut self, seam: &Seam, to: f32, room: &Room, cx: &mut Context<Self>) {
        let mut mosaic = self.mosaic();
        if mosaic.drag_seam(seam, to, room) && mosaic != self.arranged {
            self.arranged = mosaic;
            cx.notify();
        }
    }

    /// The seam that was dragged was let go of: the arrangement is kept.
    pub fn seam_released(&mut self, cx: &mut Context<Self>) {
        self.save_session(cx);
    }

    /// Gives the panes at the two sides of `seam`, and the others in its split, as much room as each other.
    pub fn even_out_seam(&mut self, seam: &Seam, cx: &mut Context<Self>) {
        let mut mosaic = self.mosaic();
        if mosaic.even_out_at(seam) {
            self.set_mosaic(mosaic, cx);
        }
    }

    /// Gives pane `pane` the whole room, or gives the room back when it has it. The other panes keep their places.
    pub fn zoom_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        let mut mosaic = self.mosaic();
        if mosaic.zoom(pane) {
            self.arranged = mosaic;
            cx.notify();
        }
    }
}

/// Whether `mosaic` is of exactly the panes 0 to `panes` - 1.
fn is_of(mosaic: &Mosaic<usize>, panes: usize) -> bool {
    mosaic.count() == panes && (0..panes).all(|pane| mosaic.has(pane))
}
