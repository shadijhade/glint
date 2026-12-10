//! The chrome's own menus (a tab's, a pane's, a tag's, the workspaces'), drawn as `MenuView`s like every other
//! menu in the window.
//!
//! These menus act on a tab, a pane, a tag or a workspace, while a `MenuView` hands back plain data (a
//! [`Run`](crate::components::menus::Run)). So each row carries a value of the opener's own type
//! ([`Entry::pick`]), which [`Popup::show`] hands back to the opener to do the work. Nothing outside the chrome
//! ever sees such a run, because the menu's events come to the chrome alone (never to the window's menu host).
//!
//! The same module keeps count of the menus it has open, so that the rows the menus open over (a tab, a place, a
//! breadcrumb) show no tooltip while one is up: `tip` is the tooltip builder those rows use.

use crate::components::menus::{Choice, Entry, MenuView, MenuViewEvent, Node, tooltip_under};
use crate::kit::prelude::*;
use gpui_kit::AnyView;

/// A row whose choice is a tag and an argument ([`Chose`]), for [`Popup::open`].
pub fn row(label: SharedString, icon: IconName, tag: &str, arg: impl Into<String>) -> Entry {
    Entry::pick(
        label,
        icon,
        Chose {
            tag: tag.to_owned(),
            arg: arg.into(),
        },
    )
}

/// What a row made by [`row`] hands back: what to do, and what to do it to.
// Kept for the window's own menu (glint-ui's mark menu), whose rows still name their items by tag; every menu of the
// views carries a type of its own through `Popup::show`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chose {
    pub tag: String,
    pub arg: String,
}

/// A chrome menu on screen: the view, and where it hangs.
pub struct Popup {
    at: Point<Pixels>,
    upward: bool,
    view: Entity<MenuView>,
    _subscription: Subscription,
}

/// The menus of this module that are on screen, to tell [`tip`] to hold back.
#[derive(Default)]
struct Open(Vec<WeakEntity<MenuView>>);

impl Global for Open {}

/// Whether one of the chrome's menus is on screen.
pub(crate) fn is_open(cx: &App) -> bool {
    cx.try_global::<Open>()
        .is_some_and(|open| open.0.iter().any(|view| view.upgrade().is_some()))
}

impl Popup {
    /// [`Popup::show`] for rows made by [`row`].
    pub fn open<T: 'static>(
        nodes: Vec<Node>,
        label: SharedString,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<T>,
        done: impl Fn(&mut T, Option<Chose>, &mut Window, &mut Context<T>) + 'static,
    ) -> Option<Popup> {
        Popup::show(nodes, label, at, window, cx, done)
    }

    /// Shows `nodes` at `at`, taking the keyboard. `done` hears the `P` the row chosen carries (`None`: Escape or a
    /// press outside); it drops the popup (and gives the keyboard back) itself.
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
                MenuViewEvent::Dismissed => None,
            };
            done(this, chose, window, cx);
        });
        let weak = view.downgrade();
        init(cx);
        cx.update_global::<Open, _>(|open, _| {
            open.0.retain(|view| view.upgrade().is_some());
            open.0.push(weak);
        });
        Some(Popup {
            at,
            upward,
            view,
            _subscription: subscription,
        })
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
