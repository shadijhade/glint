//! The scrubber view: its keyboard, the playhead's drag, and what restoring, comparing and looking at an entry do.

use super::{
    App, Context, DRAG_SETTLE, FocusHandle, KeyDownEvent, Pixels, Rc, ScrollStrategy, TabId, TimeEntry,
    TimeMachineEvent, TimeMachineView, UniformListScrollHandle, Window, detent, explorer, i18n, into_text, join_path,
    look, rail, set, shared, t,
};

impl TimeMachineView {
    pub fn new(pane: usize, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = shared(cx);
        let sub = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            pane,
            focus_handle: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            geom: Rc::default(),
            dragging: Rc::default(),
            _sub: sub,
        }
    }

    #[must_use]
    pub fn focus_handle(&self) -> &FocusHandle {
        &self.focus_handle
    }

    pub(super) fn tab_id(&self, cx: &App) -> Option<TabId> {
        explorer(cx).read(cx).pane_tab(self.pane).map(|t| t.id)
    }

    pub(super) fn close(&self, cx: &mut App) {
        if let Some(tab) = self.tab_id(cx) {
            set(cx, tab, false);
        }
    }

    pub(super) fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_id(cx) else {
            return;
        };
        if shared(cx).update(cx, |m, cx| m.step_moment(tab, delta, None, cx)) {
            detent(cx);
        }
    }

    pub(super) fn jump(&mut self, oldest: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_id(cx) else {
            return;
        };
        if shared(cx).update(cx, |m, cx| m.jump_moment(tab, oldest, cx)) {
            detent(cx);
        }
    }

    /// The pointer is on the rail at `x` (a press, or a move with the button down): the playhead goes to the
    /// stop nearest to it. While dragging, the stop is read once the pointer has rested a moment.
    pub(super) fn playhead_to(&mut self, x: Pixels, dragging: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_id(cx) else {
            return;
        };
        let target = {
            let geom = self.geom.borrow();
            let width = f32::from(geom.bounds.size.width);
            if width <= 1.0 {
                return;
            }
            let frac = (f32::from(x - geom.bounds.origin.x) / width).clamp(0.0, 1.0);
            let frac = if i18n::is_rtl() { 1.0 - frac } else { frac };
            rail::nearest(&geom.positions, frac).and_then(|v| geom.visible.get(v).copied())
        };
        let Some(target) = target else {
            return;
        };
        let model = shared(cx);
        if model
            .read(cx)
            .tabs
            .get(&tab)
            .is_none_or(|s| s.selected == target && s.started)
        {
            return;
        }
        let delay = dragging.then_some(DRAG_SETTLE);
        model.update(cx, |m, cx| m.select_with(tab, target, delay, cx));
        detent(cx);
    }

    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        if !self.dragging.replace(false) {
            return;
        }
        if let Some(tab) = self.tab_id(cx) {
            shared(cx).update(cx, |m, cx| m.settle(tab, cx));
        }
    }

    /// Moves the keyboard's row, keeping it in view.
    pub(super) fn move_row(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_id(cx) else {
            return;
        };
        if let Some(at) = shared(cx).update(cx, |m, cx| m.move_row(tab, delta, cx)) {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let rtl = i18n::is_rtl();
        match key {
            "escape" => {
                cx.stop_propagation();
                self.close(cx);
            }
            "left" => {
                cx.stop_propagation();
                self.step(if rtl { 1 } else { -1 }, cx);
            }
            "right" => {
                cx.stop_propagation();
                self.step(if rtl { -1 } else { 1 }, cx);
            }
            "home" => {
                cx.stop_propagation();
                self.jump(!rtl, cx);
            }
            "end" => {
                cx.stop_propagation();
                self.jump(rtl, cx);
            }
            "up" => {
                cx.stop_propagation();
                self.move_row(-1, cx);
            }
            "down" => {
                cx.stop_propagation();
                self.move_row(1, cx);
            }
            "space" => {
                cx.stop_propagation();
                // Held, it repeats while the version is copied out, and each repeat would open a box of its own.
                if !event.is_held {
                    self.quick_look_row(window, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn restore_entry(folder: String, entry: TimeEntry, cx: &mut Context<Self>) {
        let source = shared(cx).read(cx).source();
        cx.spawn(async move |this, cx| {
            let res = (source.restore)(folder.clone(), entry).await;
            this.update(cx, |_, cx| match res {
                Ok(path) => cx.emit(TimeMachineEvent::Restored { folder, path }),
                Err(error) => cx.emit(TimeMachineEvent::Error {
                    title: t!("Couldn't restore"),
                    message: error.to_string(),
                }),
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn compare_entry(folder: &str, entry: TimeEntry, cx: &mut Context<Self>) {
        let current = join_path(folder, &entry.name);
        let source = shared(cx).read(cx).source();
        cx.spawn(async move |this, cx| {
            let res = (source.stage)(entry).await;
            this.update(cx, |_, cx| match res {
                // The compare dialog opens files by their paths as text.
                Ok(staged) => cx.emit(TimeMachineEvent::Compare {
                    current,
                    staged: into_text(staged.path),
                }),
                Err(error) => cx.emit(TimeMachineEvent::Error {
                    title: t!("Couldn't open historical version"),
                    message: error.to_string(),
                }),
            })
            .ok();
        })
        .detach();
    }

    /// Space: stages the row's historical version read-only in the background and shows it in Quick Look,
    /// over Time Machine. Escape closes it and the keyboard is back on the row.
    pub(super) fn quick_look_row(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_id(cx) else {
            return;
        };
        let model = shared(cx);
        let Some(entry) = model
            .read(cx)
            .tabs
            .get(&tab)
            .and_then(|s| s.row.and_then(|r| s.entries.get(r).cloned()))
        else {
            return;
        };
        if !look::can_look(&entry) {
            return;
        }
        let source = model.read(cx).source();
        cx.spawn_in(window, async move |this, cx| {
            let res = (source.stage)(entry.clone()).await;
            this.update_in(cx, |_, window, cx| match res {
                Ok(staged) => look::open(&entry, staged, window, cx),
                Err(error) => cx.emit(TimeMachineEvent::Error {
                    title: t!("Couldn't open historical version"),
                    message: error.to_string(),
                }),
            })
            .ok();
        })
        .detach();
    }
}
