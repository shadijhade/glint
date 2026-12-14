//! The preview's own menus: the item's and the selection's, the picture's spare tools, the text's encodings.
//!
//! Each row carries a value of its owner's own type ([`Entry::pick`](crate::components::menus::Entry::pick)): the owner
//! that opened the menu is the one that hears the choice, so nothing here goes through the menus' host.

use crate::components::menus::{Choice, MenuViewEvent, Node, OpenMenu, Opens, visible_items};
use crate::i18n;
use crate::kit::prelude::*;

/// Opens a menu of `nodes` at `at`, from where it `opens`. It takes the keyboard, which goes back to what had it.
/// `heard` is then told the `P` the row chosen carries, or None when the menu was closed with nothing chosen; the owner
/// drops its [`OpenMenu`]. None when there is nothing to show.
pub fn open<T: 'static, P: Choice + Clone>(
    nodes: Vec<Node>,
    label: SharedString,
    at: Point<Pixels>,
    opens: Opens,
    window: &mut Window,
    cx: &mut Context<T>,
    heard: impl Fn(&mut T, Option<P>, &mut Window, &mut Context<T>) + 'static,
) -> Option<OpenMenu> {
    let nodes = visible_items(nodes);
    if nodes.is_empty() {
        return None;
    }
    let heard = move |this: &mut T, event, window: &mut Window, cx: &mut Context<T>| {
        let choice = match &event {
            MenuViewEvent::Chose(run) => run.picked::<P>().cloned(),
            MenuViewEvent::Dismissed => None,
        };
        heard(this, choice, window, cx);
    };
    Some(OpenMenu::open(nodes, label, at, opens, window, cx, heard))
}

/// Where the menu of a button at the end of its line opens ([`Opens::DownToStart`]): just under the pointer, or under
/// the button when a key pressed it.
#[must_use]
pub fn below(event: &ClickEvent) -> Point<Pixels> {
    match event {
        ClickEvent::Keyboard(pressed) => {
            let end = if i18n::is_rtl() {
                pressed.bounds.bottom_left()
            } else {
                pressed.bounds.bottom_right()
            };
            end + point(px(0.), px(4.))
        }
        ClickEvent::Mouse(_) | ClickEvent::Touch(_) => event.position() + point(px(0.), px(16.)),
    }
}

/// Where the menu of a button at the foot of a view opens ([`Opens::Up`]): just over the pointer, or over the button
/// when a key pressed it.
#[must_use]
pub fn above(event: &ClickEvent) -> Point<Pixels> {
    match event {
        ClickEvent::Keyboard(pressed) => {
            let start = if i18n::is_rtl() {
                pressed.bounds.top_right()
            } else {
                pressed.bounds.origin
            };
            start - point(px(0.), px(4.))
        }
        ClickEvent::Mouse(_) | ClickEvent::Touch(_) => event.position() - point(px(0.), px(16.)),
    }
}

/// Where a menu opens in `area` for a key pressed in it ([`Opens::Down`]): a little inside the corner its first line
/// starts in.
#[must_use]
pub fn inside(area: Bounds<Pixels>) -> Point<Pixels> {
    const INSET: Pixels = px(16.);
    if i18n::is_rtl() {
        area.top_right() + point(-INSET, INSET)
    } else {
        area.origin + point(INSET, INSET)
    }
}
