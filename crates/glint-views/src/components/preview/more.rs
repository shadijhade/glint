//! The "…" menus of the preview: the header's rare actions, the picture's spare chips, the text's encodings.
//!
//! Each is a [`MenuView`] drawn from [`Node`]s, as every other menu of commands is. Each row carries a value of
//! its owner's own type ([`Entry::pick`](crate::components::menus::Entry::pick)): the owner that opened the menu is
//! the one that hears the choice, so nothing here goes through the menus' host.

use crate::components::menus::{Choice, MenuView, MenuViewEvent, Node, visible_items};
use crate::components::preview::cover;
use crate::kit::prelude::*;
use gpui_kit::{Anchor, Subscription, anchored, deferred};

/// A menu on screen: where it opens, and the listening for what is chosen.
pub struct OpenMore {
    view: Entity<MenuView>,
    at: Point<Pixels>,
    _subscription: Subscription,
}

impl OpenMore {
    /// The menu, for tests.
    #[cfg(test)]
    #[must_use]
    pub fn view(&self) -> &Entity<MenuView> {
        &self.view
    }
}

/// Opens a menu of `nodes` at `at`, taking the keyboard. `heard` is told the `P` the row chosen carries, or None
/// when the menu was closed with nothing chosen; the owner drops its [`OpenMore`] then. None when nothing is left
/// to show.
pub fn open<T: 'static, P: Choice + Clone>(
    nodes: Vec<Node>,
    label: SharedString,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<T>,
    heard: impl Fn(&mut T, Option<P>, &mut Window, &mut Context<T>) + 'static,
) -> Option<OpenMore> {
    let nodes = visible_items(nodes);
    if nodes.is_empty() {
        return None;
    }
    let view = cx.new(|cx| MenuView::new(nodes, label, cx));
    view.update(cx, |view, cx| view.focus(window, cx));
    let subscription = cx.subscribe_in(&view, window, move |this, _, event: &MenuViewEvent, window, cx| {
        // A native preview draws above GPUI: it comes back now that the menu is gone.
        crate::components::preview::uncover(cx);
        match event {
            MenuViewEvent::Chose(run) => heard(this, run.picked::<P>().cloned(), window, cx),
            MenuViewEvent::Dismissed => heard(this, None, window, cx),
        }
    });
    // A native preview draws above GPUI: it steps aside while the menu covers it.
    cover(cx);
    Some(OpenMore {
        view,
        at,
        _subscription: subscription,
    })
}

/// The menu as an element, outside whatever clips its owner. It opens below `at`, toward the start edge (the
/// end edge in Arabic: these buttons sit at the end of their line), and stays inside the window.
#[must_use]
pub fn element(open: &OpenMore) -> impl IntoElement {
    let rtl = crate::i18n::is_rtl();
    deferred(
        anchored()
            .position(open.at)
            .anchor(if rtl { Anchor::TopLeft } else { Anchor::TopRight })
            .snap_to_window_with_margin(px(8.))
            .child(open.view.clone()),
    )
    .with_priority(base::POPUP_PRIORITY)
}

/// Where a menu opens for a click on a button: just under the click.
#[must_use]
pub fn below(event: &ClickEvent) -> Point<Pixels> {
    event.position() + point(px(0.), px(16.))
}
