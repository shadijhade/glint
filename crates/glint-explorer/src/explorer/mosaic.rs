//! How the panes on screen are laid out: which is beside which, and how much room each has.

use super::model::Explorer;
use super::types::ExplorerEvent;
use glint_model::mosaic::{Arrangement, Mosaic, Rect, Room, Saved, Seam, Side, Spot};
use glint_model::num::nearest_f32;
use gpui_kit::Context;

impl Explorer {
    /// How the panes on screen are laid out, each by its number.
    #[must_use]
    pub fn mosaic(&self) -> &Mosaic<usize> {
        &self.arranged
    }

    /// Whether pane `pane` comes before pane `other` in the order they read in.
    #[must_use]
    pub fn reads_before(&self, pane: usize, other: usize) -> bool {
        let first = self.arranged.panes().into_iter().find(|&at| at == pane || at == other);
        first == Some(pane)
    }

    /// The side that list `index` of the two is at: 0 is the first, and 1 the second pane's of dual-pane view. None while
    /// there is one list.
    #[must_use]
    pub fn list_side(&self, index: usize) -> Option<Side> {
        (self.lists().len() > 1).then(|| self.beside.along(index)).flatten()
    }

    /// How the two panes with a list are laid out, to keep with the session: none while there is one.
    pub(super) fn arranged_saved(&self) -> Option<Saved> {
        (self.lists.len() > 1).then(|| self.beside.saved())
    }

    /// Takes the arrangement of the two panes with a list that a session was kept with, if it is one.
    pub(super) fn arrange_as_saved(&mut self, saved: Option<&Saved>) {
        let kept = saved.and_then(|saved| Mosaic::from_saved(saved, 2));
        self.beside = kept.unwrap_or_else(|| side_by_side(2));
    }

    /// Lays the panes on screen out as `mosaic` has them. False, with nothing changed, when it isn't a mosaic of
    /// exactly those panes.
    pub fn set_mosaic(&mut self, mosaic: Mosaic<usize>, cx: &mut Context<Self>) -> bool {
        let shown = self.on_screen();
        if mosaic.count() != shown.len() || shown.iter().any(|&pane| !mosaic.has(pane)) {
            return false;
        }
        if self.arranged != mosaic {
            self.arranged = mosaic;
            self.keep_arranged();
            cx.emit(ExplorerEvent::TabsChanged);
            self.changed(cx);
        }
        true
    }

    /// A seam between panes is dragged to `to` in `room` ([`Mosaic::drag_seam`]). The session is kept once the seam
    /// is let go of ([`Explorer::seam_released`]), not at every step.
    pub fn drag_seam(&mut self, seam: &Seam, to: f32, room: &Room, cx: &mut Context<Self>) {
        if self.arranged.drag_seam(seam, to, room) {
            self.keep_arranged();
            cx.notify();
        }
    }

    /// The seam that was dragged was let go of: the arrangement is kept.
    pub fn seam_released(&mut self, cx: &mut Context<Self>) {
        self.save_session(cx);
        cx.notify();
    }

    /// Gives the panes at the two sides of `seam`, and the others in its split, as much room as each other.
    pub fn even_out_seam(&mut self, seam: &Seam, cx: &mut Context<Self>) {
        let mut mosaic = self.arranged.clone();
        if mosaic.even_out_at(seam) {
            self.set_mosaic(mosaic, cx);
        }
    }

    /// Gives every pane as much room as the others, as far as the way they are laid out allows.
    pub fn even_out(&mut self, cx: &mut Context<Self>) {
        let mut mosaic = self.arranged.clone();
        mosaic.even_out();
        self.set_mosaic(mosaic, cx);
    }

    /// Whether some panes have more room than others though they needn't.
    #[must_use]
    pub fn is_uneven(&self) -> bool {
        let mut even = self.arranged.clone();
        even.even_out();
        let off = |pane: usize| {
            let share = |mosaic: &Mosaic<usize>| mosaic.share_of(pane).unwrap_or_default();
            (share(&even) - share(&self.arranged)).abs() > 0.002
        };
        self.arranged.panes().into_iter().any(off)
    }

    /// Lays all the panes on screen out anew, in the order they read in. Where one has more room than the others that is
    /// the active one, which comes first.
    pub fn arrange(&mut self, how: Arrangement, cx: &mut Context<Self>) {
        let has_main = matches!(how, Arrangement::MainAndStack | Arrangement::Spiral);
        let mut mosaic = self.arranged.clone();
        mosaic.arrange(how, has_main.then_some(self.active_pane));
        self.set_mosaic(mosaic, cx);
    }

    /// The arrangement after the one the panes are in, of those that differ for as many panes: the first after the last,
    /// and for panes that a person laid out some way of their own.
    pub fn arrange_next(&mut self, cx: &mut Context<Self>) {
        let ways = Arrangement::for_count(self.arranged.count());
        let now = self.arranged.arrangement();
        let at = ways.iter().position(|way| Some(*way) == now).map_or(0, |at| at + 1);
        if let Some(&how) = ways.get(at % ways.len().max(1)) {
            // In the order they read in, or the main pane would be another one with every step.
            let first = self.arranged.panes().first().copied();
            let mut mosaic = self.arranged.clone();
            mosaic.arrange(how, first);
            self.set_mosaic(mosaic, cx);
        }
    }

    /// Gives pane `pane` the whole room, or gives the room back when it has it. The other panes keep their places.
    pub fn zoom_pane(&mut self, pane: usize, cx: &mut Context<Self>) {
        let mut mosaic = self.arranged.clone();
        if mosaic.zoom(pane) {
            self.set_mosaic(mosaic, cx);
            self.focus_pane(pane, cx);
        }
    }

    /// Moves the active pane to `side`: beside the pane there, or along that whole side of the window when it is at
    /// the edge already.
    pub fn move_pane(&mut self, side: Side, cx: &mut Context<Self>) {
        let pane = self.active_pane;
        let mut mosaic = self.arranged.clone();
        let moved = match self.pane_toward(side) {
            Some(there) => mosaic.swap(pane, there),
            None => mosaic.move_to(pane, &Spot::Edge(side)),
        };
        if moved {
            self.set_mosaic(mosaic, cx);
        }
    }

    /// Gives the keyboard to the pane next to the active one at `side`.
    pub fn focus_toward(&mut self, side: Side, cx: &mut Context<Self>) {
        if let Some(pane) = self.pane_toward(side) {
            self.focus_pane(pane, cx);
        }
    }

    /// The pane next to the active one at `side`.
    fn pane_toward(&self, side: Side) -> Option<usize> {
        glint_model::mosaic::toward(&self.arranged.laid(&SOME_ROOM).panes, self.active_pane, side, false)
    }

    /// Where a folder that is opened beside pane `pane` goes: beside it, or under it when it is taller than it is wide.
    #[must_use]
    pub fn spot_beside(&self, pane: usize) -> Spot<usize> {
        let mut unzoomed = self.arranged.clone();
        if let Some(zoomed) = unzoomed.zoomed() {
            unzoomed.zoom(zoomed);
        }
        let rect = unzoomed.laid(&SOME_ROOM).rect_of(pane);
        let side = if rect.is_some_and(|rect| rect.h > rect.w) {
            Side::Bottom
        } else {
            Side::End
        };
        Spot::Beside(pane, side)
    }

    /// How much of the room it shares with the other one the first of the two panes with a list has, while they are what
    /// is on screen: what Settings keep as their split.
    #[must_use]
    pub fn first_share(&self) -> Option<f64> {
        let two = self.dual_view.shown && self.on_screen().len() == 2;
        let first = self.beside.panes().first().copied()?;
        self.beside.share_of(first).filter(|_| two).map(f64::from)
    }

    /// Settings' split of two panes changed: the first one gets `share` of the room they share, or half of it. That
    /// holds for two panes opened later too.
    pub fn set_first_share(&mut self, share: Option<f64>, cx: &mut Context<Self>) {
        let Some(first) = self.beside.panes().first().copied() else {
            return;
        };
        let before = self.beside.clone();
        self.beside.set_share_of(first, nearest_f32(share.unwrap_or(0.5)));
        if self.beside != before && self.dual_view.shown {
            self.lay_out();
            self.save_session(cx);
            cx.notify();
        }
    }
}

/// A room to ask which pane is next to which in, and which is taller than it is wide: the files' as most windows have it.
const SOME_ROOM: Room = Room {
    rect: Rect {
        x: 0.,
        y: 0.,
        w: 1200.,
        h: 800.,
    },
    gap: 0.,
    least: 0.,
    rtl: false,
};

/// `panes` panes side by side, each as wide as the others, by their numbers from 0.
pub(super) fn side_by_side(panes: usize) -> Mosaic<usize> {
    let mut mosaic = Mosaic::of(0);
    for pane in 1..panes {
        mosaic.place(pane, &Spot::Edge(Side::End));
    }
    mosaic
}
