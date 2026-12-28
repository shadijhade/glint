//! A second click on a name renames the item, as in File Explorer, unless Settings say not to. The first one selected it:
//! the item was the only one selected before the button went down, in a view that had the keyboard. The click may be the
//! first half of a double click, so the rename box waits until the time for that is over, and stays shut if anything else
//! was done meanwhile. The list and the grid share this.

use crate::explorer::Explorer;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::state;
use std::path::{Path, PathBuf};

/// The clicks on the names in one view.
pub(crate) struct NameClick {
    explorer: Entity<Explorer>,
    pane: usize,
    /// The view's keyboard focus.
    focus: FocusHandle,
    /// The view's scroll.
    scroll: UniformListScrollHandle,
    /// The item on whose name the button is down.
    pressed: Option<PathBuf>,
    /// The wait for the second half of a double click.
    waiting: Keep<Task<()>>,
    /// The keys, any of which ends the wait.
    keys: Keep<Subscription>,
}

impl NameClick {
    /// The clicks in the view of `pane` that has `focus` and `scroll`.
    pub(crate) fn new(
        explorer: Entity<Explorer>,
        pane: usize,
        focus: FocusHandle,
        scroll: UniformListScrollHandle,
    ) -> Self {
        Self {
            explorer,
            pane,
            focus,
            scroll,
            pressed: None,
            waiting: Keep::default(),
            keys: Keep::default(),
        }
    }

    /// `name`, which shows the name of `path`, listening for its press. Only for the one item selected.
    pub(crate) fn on<E: InteractiveElement>(click: &Entity<Self>, path: &Path, name: E) -> E {
        let (click, path) = (click.clone(), path.to_path_buf());
        name.on_mouse_down(MouseButton::Left, move |event, window, cx| {
            click.update(cx, |click, cx| click.press(&path, event, window, cx));
        })
    }

    /// Hears every press in the window, before what is under the pointer does: it ends a wait. For the view to call
    /// while it is painted.
    pub(crate) fn hear_presses(click: &Entity<Self>, window: &mut Window) {
        let click = click.downgrade();
        window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                click.update(cx, |click, _| click.call_off()).ok();
            }
        });
    }

    /// The name of `path` was pressed. The view hasn't acted on it yet: a press that gives it the keyboard, or only brings
    /// the window to the front, isn't a second one.
    fn press(&mut self, path: &Path, event: &MouseDownEvent, window: &Window, cx: &App) {
        let single = event.click_count == 1 && !event.first_mouse && !event.modifiers.modified();
        if single && self.focus.is_focused(window) && state::settings(cx).naming.slow_click {
            self.pressed = Some(path.to_path_buf());
        }
    }

    /// The button was let go, and nothing was dragged with it.
    pub(crate) fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.pressed.take() else { return };
        let (this, ours) = (cx.weak_entity(), window.window_handle().window_id());
        self.keys.hold(cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle().window_id() == ours {
                this.update(cx, |click, _| click.call_off()).ok();
            }
        }));
        let scrolled = self.scrolled();
        self.waiting.hold(cx.spawn_in(window, async move |this, cx| {
            let time = glint_win::input::double_click_time();
            cx.background_executor().timer(time).await;
            this.update_in(cx, |click, window, cx| click.rename(&path, scrolled, window, cx))
                .ok();
        }));
    }

    /// Something else was done: nothing is renamed.
    fn call_off(&mut self) {
        self.pressed = None;
        self.waiting.hold(None);
        self.keys.hold(None);
    }

    /// The time for a double click is over. The box opens on `path` if the view is as it was, with the keyboard and
    /// `scrolled` as far, and no key is held for a shortcut.
    fn rename(&mut self, path: &Path, scrolled: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        self.keys.hold(None);
        let still = self.focus.is_focused(window) && window.is_window_active() && self.scrolled() == scrolled;
        if still && !window.modifiers().modified() {
            let pane = self.pane;
            self.explorer
                .update(cx, |explorer, cx| explorer.rename_clicked(pane, path, cx));
        }
    }

    fn scrolled(&self) -> Point<Pixels> {
        self.scroll.0.borrow().base_handle.offset()
    }
}
