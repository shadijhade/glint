//! The quiet line at the foot of a preview: how much of the file is shown, and what it is read as.

use crate::components::menus::{Choice, Entry, Node};
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};

/// The line, for what is at its start and what is at its end.
pub(super) fn foot(id: &'static str, t: &Tokens) -> impl ParentElement + IntoElement + use<> {
    row_start()
        .id(id)
        .test_support()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .min_h(space(7.))
        .px(space(1.))
        .border_t_1()
        .border_color(t.border)
        .text_size(theme::size::XS)
        .text_color(t.muted_foreground)
}

/// A button of the line.
pub(super) fn quiet(id: &'static str, label: SharedString, t: &Tokens) -> Button {
    Button::new(id)
        .ghost()
        .xsmall()
        .label(label)
        .text_color(t.muted_foreground)
}

/// A button of the line that opens a menu, which is `open` now.
pub(super) fn menu_button(id: &'static str, label: SharedString, hint: SharedString, open: bool, t: &Tokens) -> Button {
    quiet(id, label, t).tooltip(hint).selected(open).aria_expanded(open)
}

/// A word of the line that can't be pressed, and what a screen reader says for it.
pub(super) fn word(
    id: &'static str,
    role: Role,
    shown: impl Into<SharedString>,
    said: SharedString,
) -> impl StatefulInteractiveElement + IntoElement {
    div()
        .id(id)
        .role(role)
        .aria_label(said)
        .test_support()
        .px(space(1.))
        .child(shown.into())
}

/// A row of one of the line's menus, which is on or off.
pub(super) fn choice(name: SharedString, choice: impl Choice, on: bool) -> Node {
    // The check stands where the others' icons do.
    let mut entry = Entry::pick(name, IconName::Check, choice).checked(on);
    entry.icon = None;
    entry.node()
}
