//! Files dragged over the grid and dropped on it: the tile or folder under them, and what the drop does.

use super::*;

impl FileGrid {
    /// The tile under a window position, if the pointer is over one (not between them, not in the gutter).
    pub(super) fn tile_at(&self, at: Point<Pixels>, count: usize) -> Option<usize> {
        let metrics = self.metrics?;
        let body = self.body.get();
        if !body.contains(&at) || metrics.col_w <= 0.0 || metrics.row_height <= 0.0 {
            return None;
        }
        let point = self.content_point(at);
        let x = if i18n::is_rtl() {
            metrics.content_w - point.x
        } else {
            point.x
        };
        let col = ((x - metrics.pad) / metrics.col_w).floor();
        let row = (point.y / metrics.row_height).floor();
        if !(col >= 0.0 && row >= 0.0 && col < nearest_f32(metrics.cols)) {
            return None;
        }
        // Both are whole and non-negative, and the column is below the column count: the conversions are exact (a row
        // far beyond the rows is cut off by the count below).
        let index = saturating_usize(row)
            .checked_mul(metrics.cols)?
            .checked_add(saturating_usize(col))?;
        (index < count).then_some(index)
    }

    /// What a drop of `dragged` at `at` would go into: the folder tile under the pointer, else the folder shown. `None`
    /// where nothing can be dropped, or where it would do nothing.
    pub(super) fn drop_under(&self, at: Point<Pixels>, dragged: &[String], cx: &App) -> Option<(String, DropOver)> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let over = self
            .tile_at(at, tab.rows.len())
            .and_then(|i| tab.rows.get(i))
            .and_then(drop_folder);
        let (dest, over) = match over {
            Some(path) => (path.to_string(), DropOver::Tile(path.to_string())),
            // Nothing can be dropped into an archive (it is read-only), into a folder Windows keeps closed, or
            // into This PC, a search's results, the Gallery or Recent, which are no folder.
            None if !tab.is_this_pc()
                && tab.find.is_none()
                && tab.archive().is_none()
                && !tab.is_closed()
                && !is_gallery(&tab.path)
                && !is_recent(&tab.path) =>
            {
                (tab.path.clone(), DropOver::Pane)
            }
            None => return None,
        };
        // Where they all are already, or into one of them: nothing to do there.
        let nothing = !dragged.is_empty() && !is_recycle_bin(&dest) && droppable(dragged, &dest).is_empty();
        (!nothing).then_some((dest, over))
    }

    /// The words on the drag's picture for a drop into `dest`, and whether it always moves.
    pub(super) fn drop_words(&self, dest: &str, cx: &App) -> Under {
        // The fixed names ("This PC", "Recycle Bin"...) are translated; a folder's name is as it is.
        drops::into_folder(self.explorer.read(cx).tab_name(dest), is_recycle_bin(dest))
    }

    /// The file tile under the pointer that a File Lego recipe for `dragged` may be armed on: once the pointer has
    /// dwelt on it long enough, the recipe is ready, and this is it with the tile's path and name.
    fn lego_under(
        &mut self,
        position: Point<Pixels>,
        dragged: &[String],
        cx: &mut Context<Self>,
    ) -> Option<(String, String, glint_model::file_lego::LegoRecipe)> {
        let hovered_file = {
            let explorer = self.explorer.read(cx);
            explorer.pane_tab(self.pane).and_then(|tab| {
                self.tile_at(position, tab.rows.len())
                    .and_then(|i| tab.rows.get(i))
                    .filter(|e| !e.dir)
                    .cloned()
            })
        };
        let recipe = hovered_file
            .as_ref()
            .and_then(|entry| glint_model::file_lego::classify_drop(dragged, &entry.path, false));
        let (Some(entry), Some(recipe)) = (hovered_file, recipe) else {
            self.lego_hover = None;
            return None;
        };
        let now = cx.background_executor().now();
        let same = self
            .lego_hover
            .as_ref()
            .is_some_and(|h| h.path.eq_ignore_ascii_case(&entry.path));
        if !same {
            self.start_lego_hover(&entry, recipe, now, cx);
            return None;
        }
        let mut active_lego = None;
        let mut armed_now = false;
        if let Some(hover) = self.lego_hover.as_mut() {
            hover.recipe = recipe;
            if !hover.ready && now.saturating_duration_since(hover.started) >= lego::DWELL {
                hover.ready = true;
                armed_now = true;
            }
            if hover.ready {
                active_lego = Some((hover.path.clone(), hover.name.clone(), hover.recipe.clone()));
            }
        }
        if armed_now {
            lego::snap(cx);
        }
        active_lego
    }

    /// The pointer has come onto a file tile that takes `recipe`: the ring starts filling, and the recipe arms when
    /// the pointer has dwelt.
    fn start_lego_hover(
        &mut self,
        entry: &FileEntry,
        recipe: glint_model::file_lego::LegoRecipe,
        now: Instant,
        cx: &mut Context<Self>,
    ) {
        let timer_path = entry.path.clone();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(lego::DWELL).await;
            let _ = this.update(cx, |this, cx| {
                let Some(hover) = this.lego_hover.as_mut() else {
                    return;
                };
                if !hover.path.eq_ignore_ascii_case(&timer_path) || hover.ready {
                    return;
                }
                hover.ready = true;
                let words = hover.words().to_string();
                drops::answer(
                    cx,
                    Answer::Accept(Under {
                        name: hover.name.clone(),
                        copy: words.clone(),
                        moves: words,
                        always_move: false,
                    }),
                );
                this.drop_over = Some(DropOver::Lego {
                    path: hover.path.clone(),
                    recipe: hover.recipe.clone(),
                });
                // The ring is full as the recipe arms: the cue is felt now.
                lego::snap(cx);
                cx.notify();
            });
        });
        self.lego_hover = Some(GridLegoHover {
            path: entry.path.clone(),
            name: entry.name.clone(),
            recipe,
            started: now,
            ready: false,
            turn: lego::next_turn(),
            _timer: timer,
        });
        // The ring starts filling now.
        cx.notify();
    }

    /// Files dragged over the grid moved (every grid hears every move): answer what a drop at the pointer would
    /// do, and light the place it would go.
    pub(super) fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, cx: &mut Context<Self>) {
        if !event.bounds.contains(&event.event.position) {
            self.lego_hover = None;
            if self.drop_over.take().is_some() {
                cx.notify();
            }
            return;
        }
        let dragged = event
            .dragged_item()
            .downcast_ref::<ExternalPaths>()
            .map(drops::paths)
            .unwrap_or_default();

        // File Lego first: a file's tile may take what is dragged, once the pointer has dwelt on it.
        let active_lego = self.lego_under(event.event.position, &dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            let words = lego::pill_text(&recipe).to_string();
            drops::answer(
                cx,
                Answer::Accept(Under {
                    name,
                    copy: words.clone(),
                    moves: words,
                    always_move: false,
                }),
            );
            let over = Some(DropOver::Lego { path, recipe });
            if self.drop_over != over {
                self.drop_over = over;
                cx.notify();
            }
            return;
        }

        let target = self.drop_under(event.event.position, &dragged, cx);
        if let Some((dest, _)) = &target {
            drops::answer(cx, Answer::Accept(self.drop_words(dest, cx)));
        }
        let over = target.map(|(_, over)| over);
        if self.drop_over != over {
            self.drop_over = over;
            cx.notify();
        }
    }

    /// Files were dropped at `at`: executes a ready File Lego recipe if hovering a matching file
    /// tile, or copies/moves into the folder under the pointer.
    pub(super) fn files_dropped(&mut self, drop: &ExternalPaths, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lego = match self.drop_over.take() {
            Some(DropOver::Lego { path, .. }) => Some(path),
            _ => None,
        };
        self.lego_hover = None;
        cx.notify();
        if drops::effect(cx) == DropEffect::None {
            return;
        }
        let paths = drops::paths(drop);
        if let Some(lego_path) = lego {
            let entry = {
                let explorer = self.explorer.read(cx);
                explorer
                    .pane_tab(self.pane)
                    .and_then(|tab| self.tile_at(at, tab.rows.len()).and_then(|i| tab.rows.get(i)).cloned())
            };
            if let Some(entry) = entry
                && entry.path.eq_ignore_ascii_case(&lego_path)
                && let Some(fresh) = glint_model::file_lego::classify_drop(&paths, &entry.path, entry.dir)
            {
                cx.emit(FileGridEvent::FileLego(fresh));
                return;
            }
        }
        let Some((dest, _)) = self.drop_under(at, &paths, cx) else {
            return;
        };
        let moves = drops::effect(cx) == DropEffect::Move;
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, moves, cx).detach());
    }
}
