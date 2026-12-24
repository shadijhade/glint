//! The chrome's own menus (a tab's, a pane's, a tag's, the workspaces', the one under Glint's mark), drawn as
//! `MenuView`s like every other menu in the window.
//!
//! These menus act on a tab, a pane, a tag or a workspace, while a `MenuView` hands back plain data (a
//! [`Run`](crate::components::menus::Run)). So each row carries a value of the opener's own type
//! ([`Entry::pick`](crate::components::menus::Entry::pick)), which [`Popup::show`] hands back to the opener to do the
//! work. The menu's events come to the chrome alone, never to the window's menu host, so no other code sees a run.
//!
//! The module counts the menus it has open, so that the rows they open over (a tab, a place, a breadcrumb) show no
//! tooltip while one is up. `tip` is the tooltip builder those rows use.

use crate::components::menus::{Choice, MenuView, MenuViewEvent, Node, SAME_PRESS, tooltip_under};
use crate::kit::prelude::*;
use gpui_kit::AnyView;
use std::time::Instant;

/// A chrome menu on screen: the view, and where it hangs.
pub struct Popup {
    at: Point<Pixels>,
    upward: bool,
    view: Entity<MenuView>,
    _subscription: Subscription,
}

/// The menus of this module.
#[derive(Default)]
struct Open {
    /// The ones on screen, to tell [`tip`] to hold back.
    views: Vec<WeakEntity<MenuView>>,
    /// Where the last one was that a press closed, and when.
    pressed_shut: Option<(Point<Pixels>, Instant)>,
}

impl Global for Open {}

/// Whether one of the chrome's menus is on screen.
#[must_use]
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<Open>()
        .is_some_and(|open| open.views.iter().any(|view| view.upgrade().is_some()))
}

impl Popup {
    /// Shows `nodes` at `at`, taking the keyboard. `done` hears the `P` the row chosen carries (`None`: Escape or a
    /// press outside); it drops the popup (and gives the keyboard back) itself. None where the menu is under a button and
    /// this is the press of it that closed the menu.
    pub fn show<T: 'static, P: Choice + Clone>(
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
        done: impl Fn(&mut T, Option<P>, &mut Window, &mut Context<T>) + 'static,
    ) -> Option<Popup> {
        let nodes = crate::components::menus::visible_items(nodes);
        if nodes.is_empty() {
            return None;
        }
        init(cx);
        let pressed = cx.background_executor().now();
        let shut = cx.global_mut::<Open>().pressed_shut.take();
        if shut.is_some_and(|(was, when)| was == at && pressed.saturating_duration_since(when) < SAME_PRESS) {
            return None;
        }
        window.dismiss_tooltips();
        let upward = at.y > window.viewport_size().height * 0.6;
        let view = cx.new(|cx| MenuView::new(nodes, label, cx));
        view.update(cx, |view, cx| {
            view.anchored_at(at);
            view.focus(window, cx);
        });
        let subscription = cx.subscribe_in(&view, window, move |this, _, event: &MenuViewEvent, window, cx| {
            let chose = match event {
                MenuViewEvent::Chose(run) => run.picked::<P>().cloned(),
                MenuViewEvent::Dismissed => {
                    let by_a_press = !window.last_input_was_keyboard();
                    let now = cx.background_executor().now();
                    cx.global_mut::<Open>().pressed_shut = by_a_press.then_some((at, now));
                    None
                }
            };
            done(this, chose, window, cx);
        });
        let views = &mut cx.global_mut::<Open>().views;
        views.retain(|view| view.upgrade().is_some());
        views.push(view.downgrade());
        Some(Popup {
            at,
            upward,
            view,
            _subscription: subscription,
        })
    }

    /// Whether it has the keyboard still. A press outside may have given that to something else, a box say, before `done`
    /// hears of it.
    pub(crate) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.view.focus_handle(cx).contains_focused(window, cx)
    }

    /// The menu, to put among the owner's children (outside anything that clips).
    #[must_use]
    pub fn element(&self) -> impl IntoElement {
        let rtl = crate::i18n::is_rtl();
        let anchor = match (self.upward, rtl) {
            (false, false) => Anchor::TopLeft,
            (false, true) => Anchor::TopRight,
            (true, false) => Anchor::BottomLeft,
            (true, true) => Anchor::BottomRight,
        };
        deferred(
            anchored()
                .position(self.at)
                .anchor(anchor)
                .snap_to_window_with_margin(px(8.))
                .child(self.view.clone()),
        )
        .with_priority(crate::kit::Z_POPUP)
    }

    /// The view, for tests.
    #[cfg(test)]
    pub(crate) fn view(&self) -> &Entity<MenuView> {
        &self.view
    }
}

/// Makes the global the count lives in; called once as the chrome's first menu opens.
pub(crate) fn init(cx: &mut App) {
    if cx.try_global::<Open>().is_none() {
        cx.set_global(Open::default());
    }
}

/// The tooltip of a row that a menu opens over: the kit's, and nothing while any menu is on screen or about to be
/// (the pointer rests where the right-click was, so the row's name would open over the menu's rows).
pub(crate) fn tip(text: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| tooltip_under(text.clone(), window, cx)
}
