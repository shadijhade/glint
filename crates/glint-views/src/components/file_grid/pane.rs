//! What a frame of the grid is made from: the pane's tab copied out, the layout measured, the scroll kept and the
//! tiles gathered.

use super::{
    App, Cell, Context, DropOver, FileGrid, GridLayout, LAST_WIDTH, Measured, Metrics, MouseDownEvent, MouseUpEvent,
    PREFETCH_AFTER, PaneView, Path, Rc, SortPlace, SortScope, Window, ahead, empty, grid_columns, handler, keep_place,
    lego, nearest_f32, place_of, state, theme, tile, tile_layout, top_of,
};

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
        let diff_same = diffs
            .as_ref()
            .filter(|_| explorer.dual_view.diff_only)
            .map_or(0, |diffs| diffs.same);
        // A search speaks for itself; a plain folder, the Gallery and Recent by what the listing holds.
        let place = if gallery {
            empty::Place::Gallery
        } else if tab.location.is_recent() {
            empty::Place::Recent
        } else {
            empty::Place::Plain
        };
        let empty = match &tab.find {
            Some(find) => {
                let run = empty::Search {
                    query: find.query.clone(),
                    scope: find.scope.clone(),
                    running: find.running,
                    error: find.error.clone(),
                    skipped: find.skipped.clone(),
                };
                empty::Empty::of_search(&run, tab.rows.is_empty(), state::settings(cx).show_hidden)
            }
            None => (tab.rows.is_empty() && tab.listing.is_some()).then(|| {
                let listed = tab.entries().len();
                empty::Empty::of(&tab.filter, recycled, listed, scope.in_archive, diff_same, place)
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
            inactive: explorer.is_dual() && explorer.active_pane() != self.pane,
            flashed: explorer.flashed().clone(),
            cut: explorer.cut_paths().clone(),
            saved: explorer.saved_scroll(tab.id, &format!("{view_key}:grid")),
            sizes: run.map(|run| run.sizes.clone()),
            measuring: run.is_some_and(|run| run.running),
            diffs,
            renaming: tab.renaming.clone(),
            empty,
            view_key,
        })
    }

    /// The layout of this frame: tiles from the tile-size setting and the text size, as many to a row as the width
    /// holds.
    pub(super) fn measure(&mut self, pane: &PaneView, window: &Window, cx: &App) -> Measured {
        let scale = window.scale_factor();
        let rem = f32::from(window.rem_size());
        let tile_size = state::settings(cx).tile_size;
        let tile = tile_layout(rem, tile_size.as_str());
        // Another size than the one drawn last, in the same folder: the tiles zoom to it about the pointer (the old
        // size grows, or shrinks, into the new one) instead of jumping.
        let same_place = self.placed_for.as_ref() == Some(&(pane.tab_id, pane.grid_key()));
        if let Some(was) = self
            .zoomed_to
            .replace(tile_size)
            .filter(|was| *was != tile_size && same_place)
        {
            self.zooms += 1;
            self.zoom_cue = Some(crate::stage::Cue {
                serial: self.zooms,
                plan: crate::stage::Plan::Resize {
                    ratio: tile.width / tile_layout(rem, was.as_str()).width.max(1.),
                    pivot: Some(window.mouse_position()),
                },
            });
        }
        self.thumb = tile.thumb;
        let body = self.body.get();
        let measured_width = f32::from(body.size.width);
        let width = if measured_width > 0.0 {
            LAST_WIDTH.with(|last| last.borrow_mut().insert(self.pane, measured_width));
            measured_width
        } else {
            LAST_WIDTH
                .with(|last| last.borrow().get(&self.pane).copied())
                .unwrap_or_else(|| f32::from(window.viewport_size().width))
        };
        // The scroll bar sits over a gutter at the end of the list, so the tiles never run under it.
        let gutter = rem * 0.75;
        let inner = (width - gutter - 2.0 * tile.pad).max(0.0);
        let cols = grid_columns(inner, tile.width);
        Measured {
            rem,
            scale,
            tile,
            width,
            gutter,
            cols,
            col_w: inner / nearest_f32(cols),
            layout: GridLayout {
                cols,
                row_height: tile.height,
            },
            line_count: pane.rows.len().div_ceil(cols),
            body_height: f32::from(body.size.height),
        }
    }

    /// Scroll position: restored for a folder just opened; kept (around the focused tile) when the layout changes
    /// under it (a zoom, a resize).
    pub(super) fn keep_scroll(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
        let place_key = (pane.tab_id, pane.grid_key());
        if self.placed_for.as_ref() != Some(&place_key) {
            self.placed_for = Some(place_key);
            self.autoscroll = None;
            self.type_ahead.reset();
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
            pad: m.tile.pad,
            col_w: m.col_w,
            content_w: (m.width - m.gutter).max(0.0),
            inset: m.rem * 0.125,
            rem: m.rem,
        });
    }

    /// The focused item stays in view as the keyboard moves it.
    pub(super) fn follow_focus(&mut self, pane: &PaneView, m: &Measured, cx: &mut Context<Self>) {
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
        if focus != self.scrolled_to {
            if let Ok(row) = usize::try_from(Self::focus_index(&pane.rows, &pane.selection)) {
                self.scroll_to_row(row / m.cols);
            }
            self.scrolled_to.clone_from(&focus);
            // The arrow keys landing on a folder read it ahead: Enter is likely next.
            self.prefetch = focus
                .as_deref()
                .and_then(|path| pane.rows.position_of(path))
                .and_then(|at| pane.rows.get(at))
                .filter(|entry| entry.dir)
                .map(|entry| entry.path.clone())
                .map(|path| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(PREFETCH_AFTER).await;
                        this.update(cx, |this, cx| {
                            this.explorer
                                .update(cx, |explorer, cx| explorer.prefetch_folder(&path, cx));
                        })
                        .ok();
                    })
                });
        }
    }

    /// Where the scroll is heading, one screenful of thumbnails is asked for ahead of it; and the place is
    /// remembered for the next visit.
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
                    m.tile.thumb,
                    m.scale,
                ),
                rows: &pane.rows,
                layout: m.layout,
                top: scroll_top,
                body_height: m.body_height,
                css_box: m.tile.thumb,
                scale: m.scale,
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
    }

    /// Everything the visible tiles need, gathered for this frame.
    pub(super) fn frame(
        &mut self,
        pane: PaneView,
        m: &Measured,
        drop_over: Option<&DropOver>,
        tokens: &theme::Tokens,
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
        Rc::new(tile::Frame {
            morph,
            rem: m.rem,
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
            cols: m.cols,
            lines: m.line_count,
            col_w: m.col_w,
            place: pane.scope,
            sizes: pane.sizes,
            measuring: pane.measuring,
            diffs: pane.diffs,
            scope: pane.searched,
            lane: pane.lane,
            scale: m.scale,
            tokens: tokens.clone(),
            thumbs: self.thumbs.clone(),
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
