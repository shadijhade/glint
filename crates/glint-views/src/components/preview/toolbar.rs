//! What the previewers that zoom have in common: what their zoom is asked for, and the parts of the row of tools under
//! them.

use crate::kit::prelude::*;
use crate::{t, theme};
use gpui_kit::Keystroke;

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
pub(super) fn tool_button(id: &'static str, glyph: IconName, name: SharedString, hint: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .small()
        .icon(glyph)
        .accessibility_label(name)
        .tooltip(hint)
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
