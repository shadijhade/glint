//! A menu that a view opens in its own layer (the command bar's, the compare bar's, the list header's), and what
//! every menu does with the keyboard when it goes.

use super::spec::Node;
use super::view::{MenuView, MenuViewEvent};
use crate::components::preview;
use crate::i18n;
use crate::kit::prelude::*;
use gpui_kit::{Anchor, anchored, deferred};

/// A menu on screen: where it is, and what had the keyboard before it.
pub struct OpenMenu {
    view: Entity<MenuView>,
    at: Point<Pixels>,
    focus: Option<FocusHandle>,
    _subscription: Subscription,
}

impl OpenMenu {
    /// Shows `nodes` at `at`, taking the keyboard. `heard` is told what the person does with the menu: it takes
    /// the menu out of its owner and calls [`Self::ended`].
    pub fn open<T: 'static>(
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
        heard: impl Fn(&mut T, MenuViewEvent, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        let focus = window.focused(cx);
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        view.update(cx, |view, cx| view.focus(window, cx));
        let subscription = cx.subscribe_in(&view, window, move |this, _, event: &MenuViewEvent, window, cx| {
            heard(this, event.clone(), window, cx);
        });
        // A native preview draws above GPUI: it steps aside while the menu covers it.
        preview::cover(cx);
        Self {
            view,
            at,
            focus,
            _subscription: subscription,
        }
    }

    /// Closes the menu with nothing chosen. The keyboard stays where it is.
    pub fn close(self, cx: &mut App) {
        preview::uncover(cx);
        drop(self);
    }

    /// The menu said `event` and is gone: the keyboard goes back as [`give_back`] says.
    pub fn ended(&self, event: &MenuViewEvent, window: &mut Window, cx: &mut App) {
        preview::uncover(cx);
        give_back(&self.view, self.focus.as_ref(), event, window, cx);
    }

    /// The menu in a layer over the window, outside its owner's flow: below its point, or above it when `upward`.
    /// In the Arabic interface its end edge meets the point, so it opens toward the start.
    #[must_use]
    pub fn layer(&self, upward: bool) -> impl IntoElement + use<> {
        let anchor = match (upward, i18n::is_rtl()) {
            (false, false) => Anchor::TopLeft,
            (false, true) => Anchor::TopRight,
            (true, false) => Anchor::BottomLeft,
            (true, true) => Anchor::BottomRight,
        };
        deferred(
            anchored()
                .position(self.at)
                .anchor(anchor)
                .snap_to_window_with_margin(px(4.))
                .child(self.view.clone()),
        )
        .with_priority(gpui_kit::base::POPUP_PRIORITY)
    }

    /// The view, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn view(&self) -> &Entity<MenuView> {
        &self.view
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
