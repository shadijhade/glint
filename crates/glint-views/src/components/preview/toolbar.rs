//! What the previewers' tools have in common: the buttons in a row under a picture or a page, what their zoom is asked
//! for, and the buttons over the corner of a text.

use crate::kit::prelude::*;
use crate::stage::{NOTCH, Notches};
use crate::{t, theme};
use gpui_kit::{ElementId, Keystroke, PinchEvent, ScrollDelta};

/// How much larger a notch of the wheel makes what is zoomed.
const WHEEL: f32 = 1.2;

/// How many times as large the wheel makes what it is turned over with Ctrl: by as much as it was turned, which is less
/// than a notch at a time on a touchpad and on a fine wheel.
pub(super) fn wheel_zoom(delta: &ScrollDelta) -> f32 {
    WHEEL.powf(Notches::of_wheel(delta) / NOTCH)
}

/// How many times as large two fingers on a touchpad make it, going apart or together.
pub(super) fn pinch_zoom(event: &PinchEvent) -> f32 {
    (1. + event.delta).max(0.1)
}

/// What a key or a button asks of the zoom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomCommand {
    /// A step larger: "+", and "=", which is on the same key on many keyboards.
    In,
    /// A step smaller: "-".
    Out,
    /// All of it in its space: "0".
    Fit,
    /// Its own size: "1".
    Actual,
}

impl ZoomCommand {
    /// What `keystroke` asks for. What it types counts before the key it is: "+" is typed with another key, and Shift,
    /// from one keyboard to the next.
    #[must_use]
    pub fn of(keystroke: &Keystroke) -> Option<Self> {
        if keystroke.modifiers.alt || keystroke.modifiers.platform {
            return None;
        }
        match keystroke.key_char.as_deref().unwrap_or(&keystroke.key) {
            "+" | "=" | "plus" => Some(Self::In),
            "-" | "minus" => Some(Self::Out),
            "0" => Some(Self::Fit),
            "1" => Some(Self::Actual),
            _ => None,
        }
    }
}

/// One of the row's icon buttons: what it is called, and what its tooltip says.
pub(super) fn tool_button(id: impl Into<ElementId>, glyph: IconName, name: SharedString, hint: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(glyph)
        .accessibility_label(name)
        .tooltip(hint)
}

/// The buttons over a text, to be placed [`in_corner`].
pub(super) fn corner_tools(id: &'static str, cx: &App) -> impl IntoElement + ParentElement + use<> {
    corner_plate(cx)
        .id(id)
        .role(Role::Toolbar)
        .aria_label(t!("Text tools"))
        .test_support()
        .occlude()
}

/// What buttons stand on that lie over the corner of a preview, which doesn't show through it.
pub(super) fn corner_plate(cx: &App) -> Div {
    let t = theme::tokens(cx);
    row_start()
        .gap(space(0.5))
        .p(space(0.5))
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(t.border)
        .bg(t.card.alpha(1.))
}

/// Places `tools` over the corner of their parent that its first line ends in: the left one where `rtl`, for a line that
/// starts at the right.
pub(super) fn in_corner(tools: impl IntoElement, rtl: bool) -> Div {
    let corner = div().absolute().top(space(2.)).child(tools);
    if rtl {
        corner.left(space(3.))
    } else {
        corner.right(space(3.))
    }
}

/// The zoom in percent, for something drawn `times` its own size.
pub(super) fn percent_of(times: f32) -> f32 {
    (times * 100.).round().max(1.)
}

/// The zoom as the row says it.
pub(super) fn zoom_level(id: &'static str, times: f32) -> impl IntoElement {
    let percent = t!("{n}%", n = percent_of(times));
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(t!("Zoom: {percent}", percent = percent.clone()))
        .test_support()
        .flex_none()
        .min_w(space(9.))
        .text_size(theme::size::XS)
        .text_center()
        .child(percent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::Modifiers;

    fn typed(key: &str, char: Option<&str>, modifiers: Modifiers) -> Option<ZoomCommand> {
        ZoomCommand::of(&Keystroke {
            modifiers,
            key: key.into(),
            key_char: char.map(str::to_owned),
        })
    }

    #[test]
    fn the_zoom_is_asked_for_by_what_a_key_types() {
        let plain = Modifiers::default();
        let shift = Modifiers::shift();
        assert_eq!(typed("=", Some("="), plain), Some(ZoomCommand::In));
        assert_eq!(typed("=", Some("+"), shift), Some(ZoomCommand::In));
        assert_eq!(typed("3", Some("+"), shift), Some(ZoomCommand::In), "Hungarian");
        assert_eq!(typed("-", Some("-"), plain), Some(ZoomCommand::Out));
        assert_eq!(typed("-", Some("_"), shift), None);
        assert_eq!(typed("0", Some("0"), plain), Some(ZoomCommand::Fit));
        assert_eq!(typed("0", Some(")"), shift), None);
        assert_eq!(typed("0", Some("à"), plain), None, "French: a digit needs Shift");
        assert_eq!(typed("1", Some("1"), plain), Some(ZoomCommand::Actual));
        assert_eq!(typed("a", Some("a"), plain), None);
    }

    #[test]
    fn the_zoom_is_asked_for_with_ctrl_too_but_not_with_alt() {
        assert_eq!(typed("=", None, Modifiers::control()), Some(ZoomCommand::In));
        assert_eq!(typed("0", None, Modifiers::control()), Some(ZoomCommand::Fit));
        assert_eq!(typed("1", None, Modifiers::alt()), None);
        assert_eq!(typed("-", None, Modifiers::command()), None);
    }

    #[test]
    fn the_zoom_is_said_in_whole_percent_and_never_as_none() {
        assert_eq!(percent_of(1.), 100.);
        assert_eq!(percent_of(0.126), 13.);
        assert_eq!(percent_of(8.), 800.);
        assert_eq!(percent_of(0.001), 1.);
    }
}
