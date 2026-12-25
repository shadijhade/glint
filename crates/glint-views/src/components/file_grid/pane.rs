//! What a frame of the grid is made from: the pane's tab copied out, the layout measured, the scroll kept and the
//! tiles gathered.

use super::{
    App, Cell, Context, DropOver, FileGrid, GridLayout, GridRoom, LAST_SIZE, Measured, Metrics, MouseDownEvent,
    MouseUpEvent, PaneView, Path, Pixels, Rc, Size, SortPlace, SortScope, Window, ahead, empty, handler, keep_place,
    lego, nearest_f32, place_of, px, settle, size, state, tile, top_of,
};
use crate::components::file_list::calm::{Bare, LeftOut};
use crate::plugins::Signs;
use glint_model::paths::RelativeTo;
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
            names: state::settings(cx).grid.names,
            flashed: explorer.flashed().clone(),
            cut: explorer.cut_paths().clone(),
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

    /// The tiles are not the ones drawn last. Where they are the same ones with a few more or fewer, in the
    /// same layout, the tiles in view go to their places from where they were (`settle.rs`); anything else is
    /// simply shown. Before the scroll is kept: it is told from what was drawn last.
    pub(super) fn settle_tiles(&mut self, pane: &PaneView, m: &Measured, window: &Window, cx: &App) {
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        let same_order = self.settle.order.replace(pane.sort) == Some(pane.sort);
        let same_layout = self.layout == Some(m.layout);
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
        self.settle.tiles = settles
            .then(|| {
                let view = settle::View {
                    top: self.scroll_top(),
                    tall: m.body_height,
                    row: m.layout.row_height,
                    cols: m.cols,
                    lines: m.line_count,
                    drawn: self.settle.painted.lines(),
                };
                let (before, now) = (self.settle.tiles.as_deref(), cx.background_executor().now());
                settle::Settle::between(old, &pane.rows, &view, before, now)
            })
            .flatten()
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
        };
        let fit = room.fit(pane.tile_size);
        // Another size than the one drawn last, in the same folder: the tiles zoom to it about the pointer (the old
        // size grows, or shrinks, into the new one) instead of jumping.
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        let drawn = self.zoomed_to.replace(pane.tile_size).filter(|_| same_place);
        if let Some(was) = drawn.map(|size| room.fit(size)).filter(|was| *was != fit) {
            self.zooms += 1;
            self.zoom_cue = Some(crate::stage::Cue {
                serial: self.zooms,
                plan: crate::stage::Plan::Resize {
                    ratio: fit.tile.width / was.tile.width.max(1.),
                    pivot: Some(window.mouse_position()),
                },
            });
        }
        self.thumb = fit.tile.thumb;
        Measured {
            width,
            gutter,
            body_height: f32::from(body.height),
            room,
            guessed: last.is_none(),
            cols: fit.cols,
            tile: fit.tile,
            square: self.settled_size(pane, room, fit.tile.thumb, last.is_some(), cx),
            layout: GridLayout {
                cols: fit.cols,
                row_height: fit.tile.height,
            },
            line_count: pane.rows.len().div_ceil(fit.cols),
        }
    }

    /// Scroll position: restored for a folder just opened; kept (around the focused tile) when the layout changes
    /// under it (a zoom, a resize).
    pub(super) fn keep_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let place_key = (pane.tab_id, pane.grid_key());
        if self.placed_for.as_ref() != Some(&place_key) {
            self.placed_for = Some(place_key);
            self.autoscroll = None;
            self.type_ahead.update(cx, |typed, _| typed.clear());
            self.scrolled_to = None;
            self.shown.set(0);
            self.set_scroll_top(if pane.saved > 0.0 {
                m.wanted_top(top_of(pane.saved, m.layout))
            } else {
                0.0
            });
            self.saved_place = Some(pane.saved);
            let (thumbs, scope_key) = (self.thumbs.clone(), pane.grid_key());
            // The tab's folder changed: what it waited for is dropped, and the burst is timed from here.
            thumbs.update(cx, |thumbs, cx| {
                thumbs.forget_lane(&pane.lane, cx);
                thumbs.time(&pane.lane, &scope_key, cx);
            });
        } else if let Some(was) = self.layout.filter(|was| *was != m.layout) {
            // Looking the focused item up is a scan of the rows, so it is done only when it is needed.
            let focus_row = Self::focus_index(&pane.rows, &pane.selection);
            let next = keep_place(was, m.layout, self.scroll_top(), m.body_height, m.line_count, focus_row);
            self.set_scroll_top(next);
        }
        self.layout = Some(m.layout);
        self.drawn = Some(pane.rows.clone());
        self.metrics = Some(Metrics {
            cols: m.cols,
            row_height: m.layout.row_height,
            pad: m.room.pad(),
            col_w: m.tile.width,
            content_w: m.room.width,
            gutter: m.gutter,
            inset: m.room.rem * 0.125,
            rem: m.room.rem,
        });
    }

    /// The focused item stays in view as the keyboard moves it.
    pub(super) fn follow_focus(&mut self, pane: &PaneView, m: &Measured) {
        let focus = pane.selection.focus().map(Path::to_path_buf);
        // The list gave way to the grid. Where the grid was left already shows the item the zoom was over: it
        // stays there, so going to the list and back comes back to the same place. Otherwise that item's row
        // goes under the pointer, where the list had it (the first one the list showed, with no pointer: to the
        // top), as near as the grid's ends allow.
        if let Some((path, under)) = self.landing.take()
            && let Some(at) = pane.rows.position_of(&path)
        {
            let row_top = nearest_f32(at / m.cols) * m.layout.row_height;
            let shown_at = row_top - self.scroll_top();
            if shown_at < 0.0 || shown_at + m.layout.row_height > m.body_height {
                let top = under.map_or(row_top, |y| row_top + m.layout.row_height / 2.0 - y);
                self.set_scroll_top(m.wanted_top(top));
            }
            // The zoom keeps what the pointer is on in view, not what the keyboard is on.
            if under.is_some() {
                self.scrolled_to.clone_from(&focus);
            }
        }
        if let Some(path) = self.to_top.take()
            && let Some(at) = pane.rows.position_of(&path)
        {
            self.set_scroll_top(m.wanted_top(nearest_f32(at / m.cols) * m.layout.row_height));
        }
        if focus != self.scrolled_to {
            let row = Self::focus_index(&pane.rows, &pane.selection);
            if let Some(row) = row {
                self.scroll_to_row(row / m.cols);
            }
            self.awaits_row = focus.is_some() && row.is_none();
            self.scrolled_to.clone_from(&focus);
        }
    }

    /// Where the scroll is heading, one screenful of thumbnails is asked for ahead of it; and the place is
    /// remembered for the next visit, and the room there is for the next zoom.
    pub(super) fn track_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let scroll_top = self.scroll_top();
        self.scroll_ahead.follow(
            &self.thumbs,
            ahead::Scrolled {
                lane: &pane.lane,
                context: ahead::context_of(
                    &pane.lane,
                    &pane.view_key,
                    pane.rows.len(),
                    m.cols,
                    m.square,
                    m.room.scale,
                ),
                rows: &pane.rows,
                layout: m.layout,
                top: scroll_top,
                body_height: m.body_height,
                square: m.square,
                scale: m.room.scale,
            },
            cx,
        );

        let place = place_of(self.scroll_top(), m.layout);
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
        let peeks = self.peeks.read(self.explorer.read(cx));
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
        let tall = m.room.height.is_some_and(|height| m.layout.row_height * 2. > height);
        Rc::new(tile::Frame {
            morph,
            settle,
            painted: self.settle.painted.clone(),
            rem: m.room.rem,
            peeks,
            focus: pane.selection.focus().map(Path::to_path_buf),
            rows: pane.rows,
            selection: pane.selection,
            fresh,
            fresh_turn,
            inactive: pane.inactive,
            flashed: pane.flashed,
            cut: pane.cut,
            dragging: self.dragging.clone(),
            drop_tile: match drop_over {
                Some(DropOver::Tile(path) | DropOver::Lego { path, .. }) => Some(path.clone()),
                _ => None,
            },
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
            names: pane.names,
            cols: m.cols,
            lines: m.line_count,
            beyond: (!m.guessed).then_some(if tall { 1 } else { 2 }),
            pad: m.room.pad(),
            gutter: m.gutter,
            place: pane.scope,
            sizes: pane.sizes,
            measuring: pane.measuring,
            diffs: pane.diffs,
            signs: pane.signs,
            scope: RelativeTo::new(&pane.searched),
            lane: pane.lane,
            scale: m.room.scale,
            thumbs: self.thumbs.clone(),
            // A theme's own drawing of a folder has no pocket for them.
            covers: (state::settings(cx).grid.folder_pictures && !crate::art::has_own_folder(cx))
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
