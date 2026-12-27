//! What each pane shows, and the cue its stage is given when that changes.

use crate::components::mosaic::shuts;
use crate::components::shown::{Shown, shown_in};
use crate::kit::prelude::*;
use crate::platform::haptics;
use crate::platform::haptics::HapticCue;
use crate::workspace::{PaneSlot, Showing, Workspace};
use crate::{explorer, stage, state};
use glint_model::mosaic::Mosaic;
use glint_model::store::ViewMode;
use std::path::Path;
use std::rc::Rc;

impl Workspace {
    /// What pane `pane` shows, as its stage tells one view from the next.
    fn showing(pane: usize, cx: &App) -> Option<Showing> {
        let shown = shown_in(pane, cx)?;
        let tab = explorer::explorer(cx).read(cx).pane_tab(pane)?;
        Some(Showing {
            tab: tab.id,
            key: tab.view_key(),
            // The stage steps between folders by their text.
            path: tab.location.text().into_owned(),
            find: tab.find.is_some(),
            shown: Some(shown),
            ready: tab.ready,
        })
    }

    /// Each pane that shows something else than at the last frame gets its stage's cue: into a folder, out of
    /// one, the list for the grid, or over to somewhere else. Called at the start of a frame, before the views
    /// have drawn the new place: they still know where they drew the old one's rows.
    pub(super) fn cue_stages(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.follow_tiles(cx);
        for pane in 0..self.panes.len() {
            let now = Self::showing(pane, cx);
            let slot = &mut self.panes[pane];
            let before = std::mem::replace(&mut slot.stage.showing, now.clone());
            // Where the zoom asked the next view to be: for the view this frame brings, or nobody.
            let anchor = slot.anchor.take();
            // And where the grid that went out of sight had its tiles: for this frame's list, or nobody.
            let tiles = slot.tiles_left.take();
            let (Some(before), Some(now)) = (before, now) else {
                continue;
            };
            // Nothing flies from a tab that had nothing to show yet (the window's first folder simply appears).
            if before == now || !before.ready {
                continue;
            }
            if let Some(plan) = self.plan(pane, &before, &now, window, cx) {
                if matches!(plan, stage::Plan::Morph) {
                    self.morph(pane, now.shown == Some(Shown::Grid), anchor, tiles, window, cx);
                }
                self.cue(pane, plan);
            }
        }
    }

    /// Which panes came and which went since the last frame, and how the ones that went go.
    fn follow_tiles(&mut self, cx: &App) {
        let explorer = explorer::explorer(cx).read(cx);
        let (now, fronts) = (explorer.mosaic().clone(), Self::fronts(explorer));
        let same_tab = self.tiled.fronts.iter().zip(&fronts).all(|(before, now)| before == now);
        self.tiled.fronts = fronts;
        let before = self.tiled.laid_out.take();
        let was = |pane: &usize| before.as_ref().is_some_and(|before| before.has(*pane));
        self.tiled.new = now.panes();
        self.tiled.new.retain(|pane| !same_tab || !was(pane));
        self.tiled.gone.clear();
        for pane in before.iter().flat_map(Mosaic::panes).filter(|pane| !now.has(*pane)) {
            if same_tab && before.as_ref().is_some_and(|before| shuts(before, pane)) {
                self.tiled.closed = Some(pane);
            } else {
                self.tiled.gone.push(pane);
            }
        }
        if !same_tab {
            self.tiled.closed = None;
        }
        self.tiled.laid_out = Some(now);
    }

    /// Pane `pane`'s list has given way to its grid (`to_grid`) or its grid to its list, in the same folder: the
    /// view that arrives shows the same items (`anchor`: the one the zoom was over and how far down the view it
    /// was; else the first one the old view showed), and flies each from where the old view drew it. The grid
    /// has let go of its tiles by now: `tiles` is where it had them.
    fn morph(
        &mut self,
        pane: usize,
        to_grid: bool,
        anchor: Option<stage::Anchor>,
        tiles: Option<crate::components::file_grid::Tiles>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(views) = self.views(pane) else {
            return;
        };
        let (list, grid) = (views.list.clone(), views.grid.clone());
        // Under reduced motion the place is kept and nothing flies.
        let flies = !cx.reduce_motion();
        let now = cx.background_executor().now();
        if to_grid {
            let anchor = anchor.or_else(|| list.read(cx).anchor_at(None, window));
            let (from, rem) = (list.clone(), window.rem_size());
            let morph = flies.then(|| stage::Morph::new(move |path, cx| from.read(cx).picture_of(path, rem), now));
            grid.update(cx, |grid, cx| grid.arrive(anchor, morph, cx));
        } else {
            let anchor = anchor.or_else(|| tiles.as_ref()?.first());
            let morph = tiles
                .filter(|_| flies)
                .map(|tiles| stage::Morph::new(move |path, _| tiles.picture_of(path), now));
            list.update(cx, |list, cx| list.arrive(anchor, morph, cx));
        }
    }

    /// The zoom in pane `pane` goes from the list to the smallest tiles (`to_tiles`: the grid's, or photos where it came
    /// from those) or from them back to the list: the tab's view changes, and the view that comes is asked to show
    /// `anchor` where it was.
    pub(in crate::workspace) fn zoom_view(
        &mut self,
        pane: usize,
        to_tiles: bool,
        anchor: Option<stage::Anchor>,
        cx: &mut Context<Self>,
    ) {
        haptics::trigger(
            HapticCue::ZoomDetent,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        let place = explorer::explorer(cx).read(cx).pane_tab(pane);
        let (Some(slot), Some(tab)) = (self.panes.get_mut(pane), place) else {
            return;
        };
        slot.anchor = anchor;
        let (tab, key, view) = (tab.id, tab.view_key(), tab.view);
        let to = if to_tiles {
            let left = slot
                .zoomed_out
                .take()
                .filter(|(of, there, _)| (*of, there) == (tab, &key));
            left.map_or(ViewMode::Grid, |(.., view)| view)
        } else {
            slot.zoomed_out = Some((tab, key, view));
            ViewMode::List
        };
        Self::explorer(cx, |e, cx| {
            if to_tiles {
                // The tiles begin where the list leaves off: a notch back is the list again.
                e.set_tile_size(glint_model::grid::TileSize::Small, Some(tab), cx);
            }
            e.set_view(to, Some(tab), cx);
        });
    }

    /// Pane `pane`'s stage flies `plan`.
    fn cue(&mut self, pane: usize, plan: stage::Plan) {
        crate::perf::say(|| format!("cue pane={pane} plan={}", plan.name()));
        let Some(PaneSlot { stage: staged, .. }) = self.panes.get_mut(pane) else {
            return;
        };
        staged.cues += 1;
        staged.cue = Some(stage::Cue {
            serial: staged.cues,
            plan,
        });
    }

    /// [`Self::bump`], for the self-test's tour of how panes move.
    pub(crate) fn nudge(&mut self, pane: usize, inward: bool, window: &Window, cx: &mut Context<Self>) {
        self.bump(pane, inward, window, cx);
    }

    /// The zoom has nowhere to go in pane `pane`: its view gives a little about the pointer and comes back.
    pub(in crate::workspace) fn bump(&mut self, pane: usize, inward: bool, window: &Window, cx: &mut Context<Self>) {
        haptics::trigger(
            HapticCue::BumpLimit,
            state::try_settings(cx).is_none_or(|s| s.app.haptics),
        );
        self.cue(
            pane,
            stage::Plan::Bump {
                inward,
                pivot: Some(window.mouse_position()),
            },
        );
        cx.notify();
    }

    /// How pane `pane`'s view gives way, going from what it showed to what it shows now.
    fn plan(&self, pane: usize, before: &Showing, now: &Showing, window: &Window, cx: &App) -> Option<stage::Plan> {
        use stage::Plan;
        let views = self.views(pane)?;
        if before.tab != now.tab {
            // Another tab on the same folder, shown the same way, draws most of what this one does.
            let twin = before.key == now.key && before.shown == now.shown;
            return Some(if twin { Plan::Twin } else { Plan::Swap });
        }
        if before.key != now.key {
            if before.find || now.find {
                return Some(Plan::Swap);
            }
            // In columns the folders stand side by side, the one gone into at the end: into it or out of it,
            // they move on one, and the views step that way. A zoom about a row would draw each column
            // twice, the one where it was and the other where it went.
            let columns = before.shown == Some(Shown::Columns) && now.shown == Some(Shown::Columns);
            let to_the_start = !crate::i18n::is_rtl();
            if columns && stage::step_toward(&before.path, &now.path).is_some() {
                return Some(Plan::Sidestep {
                    to_the_left: to_the_start,
                });
            }
            if columns && stage::step_toward(&now.path, &before.path).is_some() {
                return Some(Plan::Sidestep {
                    to_the_left: !to_the_start,
                });
            }
            // Another folder of the same column: the column they are both in stays as it is.
            if columns
                && Path::new(&before.path)
                    .parent()
                    .is_some_and(|above| Path::new(&now.path).parent() == Some(above))
            {
                return Some(Plan::Twin);
            }
            // Into a folder the old view showed (or one inside it): from its row or tile.
            if let Some(step) = stage::step_toward(&before.path, &now.path) {
                let step = Path::new(&step);
                let spot = match before.shown {
                    Some(Shown::List | Shown::Columns) => views.list.read(cx).spot_of(step, window),
                    Some(Shown::Grid) => views.grid.read(cx).spot_of(step),
                    // This PC has a tile for the folder itself (Documents) or for its drive.
                    Some(Shown::ThisPc) => {
                        let this_pc = views.this_pc.read(cx);
                        this_pc.spot_of(Path::new(&now.path)).or_else(|| this_pc.spot_of(step))
                    }
                    _ => None,
                };
                return Some(Plan::Dive(spot));
            }
            // Out to a folder above: onto the row or tile of the one left, once the new view has placed it.
            if let Some(step) = stage::step_toward(&now.path, &before.path) {
                let (list, grid, this_pc) = (views.list.clone(), views.grid.clone(), views.this_pc.clone());
                let (shown, left) = (now.shown, before.path.clone());
                let spot: stage::Spot = Rc::new(move |window, cx| match shown {
                    Some(Shown::List | Shown::Columns) => list.read(cx).spot_of(Path::new(&step), window),
                    Some(Shown::Grid) => grid.read(cx).spot_of(Path::new(&step)),
                    Some(Shown::ThisPc) => {
                        let this_pc = this_pc.read(cx);
                        this_pc
                            .spot_of(Path::new(&left))
                            .or_else(|| this_pc.spot_of(Path::new(&step)))
                    }
                    _ => None,
                });
                return Some(Plan::Rise(Some(spot)));
            }
            return Some(Plan::Swap);
        }
        // The same place seen another way. Between the list and the grid its items fly from the one's places to
        // the other's; the map and the columns give way where they are. The tiles' sizes are the grid's own to
        // zoom between.
        match (before.shown, now.shown) {
            (before, now) if before == now => None,
            (Some(Shown::List), Some(Shown::Grid)) | (Some(Shown::Grid), Some(Shown::List)) => Some(Plan::Morph),
            // The folder's head is the same over the columns as over the list: it is drawn once, where it is.
            (Some(Shown::Columns), Some(Shown::List | Shown::Grid))
            | (Some(Shown::List | Shown::Grid), Some(Shown::Columns)) => Some(Plan::Twin),
            _ => Some(Plan::Swap),
        }
    }
}
