//! What a frame of the grid is made from: the pane's tab copied out, the layout measured, the scroll kept and the
//! tiles gathered.

use super::{
    App, Cell, Context, DropOver, FileGrid, GridRoom, Held, LAST_SIZE, Measured, MouseDownEvent, MouseUpEvent,
    PaneView, Path, Pixels, Rc, Size, SortPlace, SortScope, Tiles, Tiling, Window, ahead, empty, handler, lego,
    nearest_f32, photos, px, settle, size, state, tile,
};
use crate::components::dragged_mark;
use crate::components::file_list::calm::{Bare, LeftOut};
use crate::plugins::Signs;
use crate::stage::Morph;
use glint_model::grid::GridFit;
use glint_model::paths::RelativeTo;
use glint_model::store::ViewMode;
use std::path::PathBuf;

impl FileGrid {
    /// What the pane's active tab holds, or `None` when the pane has no tab.
    pub(super) fn pane_view(&self, cx: &App) -> Option<PaneView> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let view_key = tab.view_key();
        let recycled = tab.is_recycle_bin();
        let gallery = tab.location.is_gallery();
        let search = tab.find.is_some();
        let scope = SortScope {
            place: if recycled {
                SortPlace::RecycleBin
            } else if gallery {
                SortPlace::Gallery
            } else if tab.location.is_recent() {
                SortPlace::Recent
            } else {
                SortPlace::Folder
            },
            in_search: search,
            in_archive: tab.archive().is_some(),
            on_disk: tab.says_on_disk(state::settings(cx)),
        };
        // The sizes "Folder sizes" measured for this folder (a search's results come from many folders).
        let run = explorer.size_run(&tab.location).filter(|_| !search);
        // How the items differ from the other pane's (search results have none).
        let diffs = explorer.comparison_of(tab.id).filter(|_| !search);
        let alike = diffs
            .as_ref()
            .filter(|_| explorer.dual_view.diff_only)
            .map(|diffs| diffs.alike())
            .unwrap_or_default();
        // A search speaks for itself; a plain folder, the Gallery and Recent by what the listing holds.
        let place = if gallery {
            empty::Place::Gallery
        } else if tab.location.is_recent() {
            empty::Place::Recent
        } else {
            empty::Place::Plain
        };
        let left_out = LeftOut::of(explorer, tab).map(empty::Empty::LeftOut);
        let empty = match &tab.find {
            Some(find) if left_out.is_some() && !find.running && !find.inside.running && find.error.is_none() => {
                left_out
            }
            Some(find) => {
                let run = empty::Search {
                    query: find.query.clone(),
                    scope: find.scope.clone(),
                    running: find.running || find.inside.running,
                    error: find.error.clone(),
                    skipped: find.skipped.clone(),
                    lines: find.inside.looked(),
                    not_inside: find.inside.left_out(),
                };
                let none = tab.rows.is_empty();
                if none && !run.running && run.error.is_none() && tab.narrows_results() {
                    Some(empty::Empty::NoMatch {
                        filter: tab.filter.clone(),
                        among: empty::Narrowed::Results(run.scope),
                    })
                } else {
                    // A search that ran before hidden items were shown didn't look at them.
                    let hidden = state::settings(cx).show_hidden && !find.caveats.no_hidden;
                    empty::Empty::of_search(&run, none, hidden)
                }
            }
            None => (tab.rows.is_empty() && tab.listing.is_some()).then(|| {
                let listed = tab.entries().len();
                left_out.unwrap_or_else(|| empty::Empty::of(&tab.filter, recycled, listed, Bare::of(tab), alike, place))
            }),
        };
        Some(PaneView {
            tab_id: tab.id,
            rows: tab.rows.clone(),
            selection: tab.selection.clone(),
            sort: tab.sort,
            lane: tab.id.to_string(),
            scope,
            // The tiles say where each result is from the folder's text.
            searched: tab
                .find
                .as_ref()
                .map(|find| find.scope.text().into_owned())
                .unwrap_or_default(),
            inactive: explorer.is_split() && explorer.active_pane() != self.pane,
            tile_size: tab.tile_size(state::settings(cx)),
            view: tab.view,
            // A photo has no room for its name but over it.
            names: state::settings(cx).grid.names && tab.view != ViewMode::Photos,
            flashed: explorer.flashed().clone(),
            cut: explorer.cut_paths().clone(),
            rest: explorer.rest_of(tab.id).cloned(),
            saved: explorer.saved_scroll(tab.id, &format!("{view_key}:grid")),
            sizes: run.map(|run| run.sizes.clone()),
            measuring: run.is_some_and(|run| run.running),
            diffs,
            signs: if search {
                Signs::default()
            } else {
                self.marks.read(cx).signs(&tab.location)
            },
            empty,
            view_key,
        })
    }

    /// Whether what `pane` shows is where this grid was scrolled last.
    pub(super) fn is_placed(&self, pane: &PaneView) -> bool {
        self.placed_for
            .as_ref()
            .is_some_and(|(tab, key)| *tab == pane.tab_id && *key == pane.grid_key())
    }

    /// The tiles are not the ones drawn last. Where they are the same ones with a few more or fewer, in the
    /// same layout, the tiles in view go to their places from where they were (`settle.rs`); anything else is
    /// simply shown. Before the scroll is kept: it is told from what was drawn last.
    pub(super) fn settle_tiles(&mut self, pane: &PaneView, m: &Measured, window: &Window, cx: &App) {
        let same_place = self.is_placed(pane);
        let same_order = self.settle.order.replace(pane.sort) == Some(pane.sort);
        let was = self.metrics.as_ref().map(|was| &was.tiling);
        let same_layout = was.is_some_and(|was| was.is_laid_as(&m.tiling));
        let Some(old) = self.drawn.as_ref().filter(|old| !old.same_lists(&pane.rows)) else {
            // The same tiles, laid out anew: they are where that puts them.
            if !same_layout {
                self.settle.tiles = None;
            }
            return;
        };
        // A folder being read and a search still finding bring their tiles in as they come.
        let tab = self.explorer.read(cx).pane_tab(self.pane);
        let coming = tab.is_none_or(|tab| tab.loading || tab.find.as_ref().is_some_and(|find| find.running));
        let settles = same_place && same_order && same_layout && !coming && !cx.reduce_motion();
        // Photos have no columns to go on in.
        let fit = match &m.tiling {
            Tiling::Even { fit, .. } if settles => Some(fit),
            _ => None,
        };
        self.settle.tiles = fit
            .and_then(|fit| {
                let view = settle::View {
                    top: self.scroll_top(),
                    tall: m.body_height,
                    row: fit.tile.height,
                    cols: fit.cols,
                    lines: m.tiling.rows(),
                    drawn: self.settle.painted.lines(),
                };
                let (before, now) = (self.settle.tiles.as_deref(), cx.background_executor().now());
                settle::Settle::between(old, &pane.rows, &view, before, now)
            })
            .map(|settle| Rc::new(settle.with_images(&self.settle.painted, window)));
    }

    /// The layout of this frame: tiles of the tab's size, as they fill the room the pane has. The view's box is
    /// `wide` in this frame, and so is the body under the header: the tiles are laid out for the width there is
    /// now, not for the one the body was drawn at last (a pane opened beside this one would show one frame of
    /// tiles in the rows of the wider grid).
    pub(super) fn measure(
        &mut self,
        pane: &PaneView,
        wide: Pixels,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Measured {
        let mut body = self.body.get().size;
        if body.width > px(0.) && wide > px(0.) {
            body.width = wide;
        }
        let last = LAST_SIZE.with_borrow_mut(|last| {
            if body.width > px(0.) {
                last.insert(self.pane, body);
            } else if wide > px(0.) {
                // Not drawn yet: as high as the pane's grid was last.
                let height = last.get(&self.pane).map_or(px(0.), |size| size.height);
                last.insert(self.pane, size(wide, height));
            }
            last.get(&self.pane).copied()
        });
        let guess = || size(window.viewport_size().width, px(0.));
        let Size { width, height } = last.unwrap_or_else(guess).map(f32::from);
        let rem = f32::from(window.rem_size());
        // The scroll bar sits over a gutter at the end of the list, so the tiles never run under it.
        let gutter = rem * 0.75;
        let room = GridRoom {
            width: (width - gutter).max(0.0),
            height: (height > 0.0).then_some(height),
            rem,
            scale: window.scale_factor(),
            names: pane.names,
            photos: pane.is_photos(),
        };
        self.cue_zoom(pane, &room, window);
        self.cue_flight(pane, cx);
        let mut body_height = f32::from(body.height);
        let (tiling, held, tile, square) = if room.photos {
            // Not drawn yet: as high as the pane's grid was last, or as the window is.
            if body_height <= 0.0 {
                body_height = room.height.unwrap_or_else(|| f32::from(window.viewport_size().height));
            }
            let (tiling, wall, held) = self.lay_photos(pane, &room, body_height, cx);
            let side = wall.row_height();
            (tiling, held, room.tile_in(side, side), wall.usual_square())
        } else {
            let fit = room.fit(pane.tile_size);
            let count = pane.rows.len();
            let tiling = Tiling::Even { fit, count }.in_groups(pane.rows.headers(), photos::title_height(&room));
            if pane.rows.is_grouped() && body_height <= 0.0 {
                body_height = room.height.unwrap_or_else(|| f32::from(window.viewport_size().height));
            }
            let held = self.held(pane, &tiling, body_height);
            let square = self.settled_size(pane, room, fit.tile.thumb, last.is_some(), cx);
            (tiling, held, fit.tile, square)
        };
        self.thumb = if room.photos { square } else { tile.thumb };
        Measured {
            width,
            gutter,
            body_height,
            room,
            guessed: last.is_none(),
            tiling,
            held,
            tile,
            square,
        }
    }

    /// Another size than the one drawn last, in the same folder: the tiles zoom to it about the pointer (the old size
    /// grows, or shrinks, into the new one) instead of jumping.
    fn cue_zoom(&mut self, pane: &PaneView, room: &GridRoom, window: &Window) {
        let same_place = self.is_placed(pane);
        let Some(was) = self.zoomed_to.replace(pane.tile_size).filter(|_| same_place) else {
            return;
        };
        let ratio = if room.photos {
            room.wall(pane.tile_size).row_height() / room.wall(was).row_height()
        } else {
            let width = |fit: GridFit| fit.tile.width.max(1.);
            width(room.fit(pane.tile_size)) / width(room.fit(was))
        };
        if (ratio - 1.).abs() > f32::EPSILON {
            self.zooms += 1;
            self.zoom_cue = Some(crate::stage::Cue {
                serial: self.zooms,
                plan: crate::stage::Plan::Resize {
                    ratio,
                    pivot: Some(window.mouse_position()),
                },
            });
        }
    }

    /// The grid gives way to the photos, or they to it, in the same folder: each picture flies from where the one had it to
    /// where the other has it.
    fn cue_flight(&mut self, pane: &PaneView, cx: &App) {
        let was_other = self
            .metrics
            .as_ref()
            .is_some_and(|was| was.room.photos != pane.is_photos());
        if !was_other || !self.is_placed(pane) || cx.reduce_motion() {
            return;
        }
        let now = cx.background_executor().now();
        let flight = |tiles: Tiles| Morph::new(move |path, _| tiles.picture_of(path), now);
        self.morph = self.tiles().map(flight);
    }

    /// What stays where it is as the tiles are laid out as `tiling` in a view `view` high: the place a folder that was
    /// just opened was left at, and what was in view where another layout comes under it (a zoom, a resize).
    fn held(&self, pane: &PaneView, tiling: &Tiling, view: f32) -> Option<Held> {
        if !self.is_placed(pane) {
            return Some(Held::at(pane.saved));
        }
        let was = self.metrics.as_ref().filter(|was| !was.tiling.is_laid_as(tiling))?;
        // Groups move as an item comes or goes, and the one that was in view is another one in number then.
        let old = self.drawn.as_ref()?;
        let top = self.scroll_top();
        if matches!((&was.tiling, tiling), (Tiling::Parts(_), Tiling::Parts(_))) && top < 1. {
            return Some(Held::Top(0, 0.));
        }
        // Looking the focused item up is a scan of the rows, so it is done only when it is needed.
        let focus = Self::focus_index(old, &pane.selection);
        self.held_among(was.tiling.held(top, view, focus), old, pane)
    }

    /// Scroll position: restored for a folder just opened; kept (around the focused tile) when the layout changes
    /// under it (a zoom, a resize, the shape of a photo).
    pub(super) fn keep_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let is_placed = self.is_placed(pane);
        if let Some(held) = m.held {
            let top = m.tiling.top_with(held, m.body_height);
            if m.room.photos {
                self.hold_photos(held, top, &m.room, is_placed);
            } else {
                self.set_scroll_top(top);
            }
        }
        if !is_placed {
            self.placed_for = Some((pane.tab_id, pane.grid_key()));
            self.autoscroll = None;
            self.type_ahead.update(cx, |typed, _| typed.clear());
            self.scrolled_to = None;
            self.shown.set(0);
            self.saved_place = Some(pane.saved);
            let (thumbs, scope_key) = (self.thumbs.clone(), pane.grid_key());
            // The tab's folder changed: what it waited for is dropped, and the burst is timed from here.
            thumbs.update(cx, |thumbs, cx| {
                thumbs.forget_lane(&pane.lane, cx);
                thumbs.time(&pane.lane, &scope_key, cx);
            });
        }
        self.drawn = Some(pane.rows.clone());
        self.metrics = Some(m.metrics());
    }

    /// The focused item stays in view as the keyboard moves it.
    pub(super) fn follow_focus(&mut self, pane: &PaneView, m: &Measured) {
        let focus = pane.selection.focus().map(Path::to_path_buf);
        // The list gave way to the grid. Where the grid was left already shows the item the zoom was over: it
        // stays there, so going to the list and back comes back to the same place. Otherwise that item's row
        // goes under the pointer, where the list had it (the first one the list showed, with no pointer: to the
        // top), as near as the grid's ends allow.
        let band_of = |path: &Path| m.tiling.band(pane.rows.position_of(path)?);
        if let Some((path, under)) = self.landing.take()
            && let Some((begins, height)) = band_of(&path)
        {
            let row_top = nearest_f32(begins);
            let shown_at = row_top - self.scroll_top();
            if shown_at < 0.0 || shown_at + height > m.body_height {
                let top = under.map_or(row_top, |y| row_top + height / 2.0 - y);
                self.set_scroll_top(m.wanted_top(top));
            }
            // The zoom keeps what the pointer is on in view, not what the keyboard is on.
            if under.is_some() {
                self.scrolled_to.clone_from(&focus);
            }
        }
        if let Some((begins, _)) = self.to_top.take().and_then(|path| band_of(&path)) {
            self.set_scroll_top(m.wanted_top(nearest_f32(begins)));
        }
        if focus != self.scrolled_to {
            let at = Self::focus_index(&pane.rows, &pane.selection);
            if let Some(at) = at {
                self.scroll_to(at, m);
            }
            self.awaits_row = focus.is_some() && at.is_none();
            self.scrolled_to.clone_from(&focus);
        }
    }

    /// Where the scroll is heading, one screenful of thumbnails is asked for ahead of it; and the place is
    /// remembered for the next visit, and the room there is for the next zoom.
    pub(super) fn track_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let scroll_top = self.scroll_top();
        let cols = match &m.tiling {
            Tiling::Even { fit, .. } => fit.cols,
            Tiling::Wall(_) | Tiling::Parts(_) => 0,
        };
        self.scroll_ahead.follow(
            &self.thumbs,
            ahead::Scrolled {
                lane: &pane.lane,
                context: ahead::context_of(
                    &pane.lane,
                    &pane.view_key,
                    pane.rows.len(),
                    cols,
                    m.square,
                    m.room.scale,
                ),
                rows: &pane.rows,
                tiling: &m.tiling,
                laid: self.photos.laid(),
                top: scroll_top,
                body_height: m.body_height,
                square: m.square,
                room: m.room,
            },
            cx,
        );

        let place = m.tiling.place_of(scroll_top);
        if self.saved_place != Some(place) {
            self.saved_place = Some(place);
            self.explorer.update(cx, |explorer, _| {
                explorer.save_scroll(pane.tab_id, &pane.grid_key(), place);
            });
        }
        if !m.guessed && self.room.replace(m.room) != Some(m.room) {
            self.explorer
                .update(cx, |explorer, _| explorer.set_grid_room(self.pane, m.room));
        }
    }

    /// Everything the visible tiles need, gathered for this frame.
    pub(super) fn frame(
        &mut self,
        pane: PaneView,
        m: &Measured,
        drop_over: Option<&DropOver>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<tile::Frame> {
        let (fresh, fresh_turn) = self.eased.read(pane.tab_id, &pane.selection, cx);
        let peeks = self.peeks.read(self.explorer.read(cx), state::settings(cx).show_hidden);
        // The tiles on their way from the list's rows: drawn again each frame until they are in.
        let morph = self.morph.take().and_then(|morph| {
            let along = morph.progress(cx.background_executor().now())?;
            Some((morph, along))
        });
        if let Some((flying, _)) = &morph {
            self.morph = Some(flying.clone());
            window.request_animation_frame();
        }
        // And the ones on their way to their places since a few items came or went, unless they are flying.
        let settle = self.settle.tiles.take().filter(|_| morph.is_none()).and_then(|settle| {
            let along = settle.progress(cx.background_executor().now())?;
            Some((settle, along))
        });
        if let Some((settling, _)) = &settle {
            self.settle.tiles = Some(settling.clone());
            window.request_animation_frame();
        }
        // One more row is a lot where a row is over half the view: fewer, larger thumbnails.
        let tall = m.room.height.is_some_and(|height| m.tiling.row_height() * 2. > height);
        Rc::new(tile::Frame {
            morph,
            settle,
            painted: self.settle.painted.clone(),
            metrics: m.metrics(),
            waits: self.photos.waits(),
            peeks,
            focus: pane.selection.focus().map(Path::to_path_buf),
            focus_at: pane
                .rows
                .has_folds()
                .then(|| Self::focus_index(&pane.rows, &pane.selection))
                .flatten(),
            rows: pane.rows,
            selection: pane.selection,
            fresh,
            fresh_turn,
            inactive: pane.inactive,
            flashed: pane.flashed,
            cut: pane.cut,
            rest: pane.rest,
            dragging: self.dragging.clone(),
            drop_tile: match drop_over {
                Some(DropOver::Tile(path) | DropOver::Lego { path, .. }) => Some(path.clone()),
                _ => None,
            },
            onto: dragged_mark::held_onto(self.onto.as_ref(), cx),
            opening: self.held.waits_for().map(Path::to_path_buf),
            drop_pill: match drop_over {
                Some(DropOver::Lego { path, recipe }) => Some((path.clone(), lego::pill_text(recipe).to_string())),
                _ => None,
            },
            lego_arming: self
                .lego_hover
                .as_ref()
                .filter(|hover| !hover.ready && cx.has_active_drag())
                .map(|hover| (hover.path.clone(), hover.turn)),
            tile: m.tile,
            square: m.square,
            beyond: (!m.guessed).then_some(if tall { 1 } else { 2 }),
            place: pane.scope,
            sizes: pane.sizes,
            measuring: pane.measuring,
            diffs: pane.diffs,
            signs: pane.signs,
            scope: RelativeTo::new(&pane.searched),
            lane: pane.lane,
            thumbs: self.thumbs.clone(),
            // A theme's own drawing of a folder has no pocket for them, but where it has drawn one open too.
            covers: (super::folder_picture::have_pictures(cx) && crate::art::some_folder_opens(cx))
                .then(|| self.covers.clone()),
            facts: self.facts.clone(),
            facts_key: pane.view_key,
            asked: self.asked.clone(),
            viewer: cx.entity_id(),
            shown: self.shown.clone(),
            arriving: Cell::new(false),
            scrub: self.scrub.current(),
            on_down: handler(cx, |this, (i, event): &(usize, MouseDownEvent), window, cx| {
                this.tile_down(*i, event, window, cx);
            }),
            on_pick: handler(cx, |this, path: &PathBuf, window, cx| this.pick(path, window, cx)),
            name_click: self.name_click.clone(),
            on_right_up: handler(cx, |this, (i, event): &(usize, MouseUpEvent), _, cx| {
                this.tile_context_menu(*i, event, cx);
            }),
            on_hover: handler(cx, |this, (i, hovered): &(usize, bool), window, cx| {
                this.tile_hover(*i, *hovered, window, cx);
            }),
            rename: self.rename_view(cx),
        })
    }
}
