//! A menu that a view opens in its own layer (the command bar's, the compare bar's, the list header's, the preview's),
//! and what every menu does with the keyboard when it goes.

use super::spec::Node;
use super::view::{MenuView, MenuViewEvent};
use crate::components::preview::Cover;
use crate::i18n;
use crate::kit::prelude::*;
use gpui_kit::{Anchor, anchored, deferred};

/// Which way a menu opens from its point. The end of a line is its left in the Arabic interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// Down, toward the end of the line: at the pointer, or under a button at the start of its line.
    Down,
    /// Down, toward the start of the line: under a button at the end of its line.
    DownToStart,
    /// Up, toward the end of the line: over a button at the foot of the window.
    Up,
}

/// A menu on screen. Dropped, it closes with nothing chosen, and the keyboard stays where it is.
pub struct OpenMenu {
    view: Entity<MenuView>,
    at: Point<Pixels>,
    opens: Opens,
    /// What had the keyboard before it.
    focus: Option<FocusHandle>,
    _cover: Cover,
    _subscription: Subscription,
}

impl OpenMenu {
    /// Shows `nodes` at `at`, from where the menu `opens`. It takes the keyboard, which goes back as `give_back` says
    /// when the menu goes. `heard` is then told what the person did with the menu, and takes it out of its owner.
    pub fn open<T: 'static>(
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        opens: Opens,
        window: &mut Window,
        cx: &mut Context<T>,
        heard: impl Fn(&mut T, MenuViewEvent, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let focus = window.focused(cx);
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        view.update(cx, |view, cx| view.focus(window, cx));
        let gives_back = focus.clone();
        let subscription = cx.subscribe_in(&view, window, move |this, view, event: &MenuViewEvent, window, cx| {
            give_back(view, gives_back.as_ref(), event, window, cx);
            heard(this, event.clone(), window, cx);
        });
        Self {
            view,
            at,
            opens,
            focus,
            _cover: Cover::new(cx),
            _subscription: subscription,
        }
    }

    /// Closes it with nothing chosen, because what it is of is gone. The keyboard goes back to what had it.
    pub fn close(self, window: &mut Window, cx: &mut App) {
        if self.view.focus_handle(cx).is_focused(window)
            && let Some(focus) = &self.focus
        {
            focus.focus(window, cx);
        }
    }

    /// The menu in a layer over the window, outside its owner's flow.
    #[must_use]
    pub fn layer(&self) -> impl IntoElement + use<> {
        // The menu's corner that is at its point.
        let anchor = match (self.opens, i18n::is_rtl()) {
            (Opens::Down, false) | (Opens::DownToStart, true) => Anchor::TopLeft,
            (Opens::Down, true) | (Opens::DownToStart, false) => Anchor::TopRight,
            (Opens::Up, false) => Anchor::BottomLeft,
            (Opens::Up, true) => Anchor::BottomRight,
        };
        deferred(
            anchored()
                .position(self.at)
                .anchor(anchor)
                .snap_to_window_with_margin(px(4.))
                .child(self.view.clone()),
        )
        .with_priority(base::POPUP_PRIORITY)
    }

    /// The view, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn view(&self) -> &Entity<MenuView> {
        &self.view
    }

    /// The names of its rows, and which of them are checked, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn rows(&self, cx: &App) -> Vec<(String, Option<bool>)> {
        let row = |node: &Node| match node {
            Node::Item(entry) => Some((entry.label.to_string(), entry.check)),
            _ => None,
        };
        self.view.read(cx).nodes().iter().filter_map(row).collect()
    }

    /// The names of those that are checked, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn checked(&self, cx: &App) -> Vec<String> {
        let checked = |(name, check): (String, Option<bool>)| (check == Some(true)).then_some(name);
        self.rows(cx).into_iter().filter_map(checked).collect()
    }

    /// Where it opened, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn at(&self) -> Point<Pixels> {
        self.at
    }
}

/// The menu `view` said `event`: the keyboard goes back to `focus`, which had it before the menu. After a choice at
/// once. After Escape it goes back too; a press outside lets the thing pressed have it, unless that took nothing.
pub(super) fn give_back(
    view: &Entity<MenuView>,
    focus: Option<&FocusHandle>,
    event: &MenuViewEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(focus) = focus.cloned() else { return };
    match event {
        MenuViewEvent::Chose(_) => focus.focus(window, cx),
        MenuViewEvent::Dismissed => {
            let menu = view.read(cx).focus_handle(cx);
            window.defer(cx, move |window, cx| {
                if window.focused(cx).is_none_or(|now| now == menu) {
                    focus.focus(window, cx);
                }
            });
        }
    }
}
