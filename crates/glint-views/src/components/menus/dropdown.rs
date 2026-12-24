//! A menu that hangs from a button: where the button was painted, the menu while it is open, and the press that closes
//! it, which is also the button's click and must not open it again.

use super::{MenuViewEvent, Node, OpenMenu, Opens, Run};
use crate::i18n;
use crate::kit::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A press that closed the menu is the press of the button that opened it if it comes this soon after.
pub(crate) const SAME_PRESS: Duration = Duration::from_millis(300);

/// A button's menu.
#[derive(Default)]
pub(crate) struct Dropdown {
    menu: Option<OpenMenu>,
    /// Where the button was painted, for the menu to open under it.
    button: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The menu opens no higher than this, wherever the button is.
    pub(crate) below: Rc<Cell<Pixels>>,
    /// When a press on the button closed its menu.
    dismissed: Option<Instant>,
}

impl Dropdown {
    /// Closes the menu without choosing anything.
    pub(crate) fn close(&mut self) {
        self.menu = None;
        self.dismissed = None;
    }

    /// Whether the menu is there.
    pub(crate) fn is_open(&self) -> bool {
        self.menu.is_some()
    }

    /// The menu, in a layer over the window.
    pub(crate) fn layer(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(OpenMenu::layer)
    }

    /// The menu on screen, for tests.
    #[cfg(test)]
    pub(crate) fn menu(&self) -> Option<&OpenMenu> {
        self.menu.as_ref()
    }

    /// A child of the box around the button (which is `relative`) that keeps where it is painted.
    pub(crate) fn place(&self) -> impl IntoElement + use<> {
        let button = self.button.clone();
        canvas(move |bounds, _, _| button.set(Some(bounds)), |_, (), _, _| {})
            .absolute()
            .inset_0()
    }

    /// Shows `nodes` under the button, or over it where the menu `opens` up, taking the keyboard, unless this is the
    /// press that closed the menu. `heard` is told what came of it, and gives it to [`Dropdown::heard`].
    pub(crate) fn open<T: 'static>(
        &mut self,
        nodes: Vec<Node>,
        label: SharedString,
        opens: Opens,
        window: &mut Window,
        cx: &mut Context<T>,
        heard: impl Fn(&mut T, MenuViewEvent, &mut Window, &mut Context<T>) + 'static,
    ) {
        let pressed = cx.background_executor().now();
        let closed = self.dismissed.take();
        if closed.is_some_and(|at| pressed.saturating_duration_since(at) < SAME_PRESS) {
            return;
        }
        // At the button's edge that the menu opens from, the end of its line or the start.
        let from_right = (opens == Opens::DownToStart) != i18n::is_rtl();
        let at = self.button.get().map_or_else(
            || window.mouse_position(),
            |button| {
                let edge = if from_right { button.right() } else { button.left() };
                let height = match opens {
                    Opens::Up => button.top() - px(6.),
                    Opens::Down | Opens::DownToStart => (button.bottom() + px(4.)).max(self.below.get()),
                };
                point(edge, height)
            },
        );
        self.menu = Some(OpenMenu::open(nodes, label, at, opens, window, cx, heard));
        cx.notify();
    }

    /// The menu said `event`, and is gone: what was chosen in it, if anything was.
    pub(crate) fn heard(&mut self, event: MenuViewEvent, window: &Window, cx: &App) -> Option<Run> {
        self.menu = None;
        match event {
            MenuViewEvent::Chose(run) => Some(run),
            MenuViewEvent::Dismissed => {
                // A press on the button closed the menu: that button's click is the same press.
                let on_button = self
                    .button
                    .get()
                    .is_some_and(|button| button.contains(&window.mouse_position()));
                self.dismissed = on_button.then(|| cx.background_executor().now());
                None
            }
        }
    }
}
