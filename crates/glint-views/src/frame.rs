//! What Windows draws of a window: its corners, the line round it and the material behind it go with the theme. Windows 10 has
//! none of it to choose, and its windows stay as they are.

use crate::theme::{self, Region};
use crate::{core_bridge, state};
use glint_core::fsx::{Unreported, unreported};
use glint_model::style::{self, Lines};
use glint_win::window::{Corners, Edge, Hwnd};
use gpui_kit::App;

/// How a window's frame is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    corners: Corners,
    edge: Edge,
    /// Whether the material behind the window is a dark one. It would be as dark as Windows' own windows are, whatever is
    /// written on it.
    is_dark: bool,
}

impl Frame {
    /// The frame that goes with the theme there will be once it has turned.
    #[must_use]
    pub fn of(cx: &App) -> Self {
        let lines = state::try_settings(cx).map(|s| s.style.lines).unwrap_or_default();
        let corners = match theme::size::window_corners() {
            style::Corners::Square => Corners::Square,
            style::Corners::Slight => Corners::Slight,
            // Windows has no rounder ones.
            style::Corners::Soft | style::Corners::Round | style::Corners::Full => Corners::Round,
        };
        let edge = match lines {
            Lines::None => Edge::None,
            Lines::Soft => Edge::Usual,
            Lines::Clear | Lines::Bold => Region::Window.within(|| {
                let t = theme::settled(cx);
                Edge::Color(theme::as_color(t.chrome.blend(t.stroke)).0)
            }),
        };
        // A window can be dark round files that are light: what is written on it goes by its own color.
        let is_dark = Region::Window.within(|| theme::as_color(theme::settled(cx).chrome).is_dark());
        Self { corners, edge, is_dark }
    }

    /// Gives it to `window`.
    pub fn give(self, window: Hwnd) {
        // From the message pump: Windows may tell the window of it, which mustn't come into one of GPUI's callbacks.
        core_bridge::post_to_ui(move || {
            unreported(window.set_corners(self.corners), Unreported::Cosmetic);
            unreported(window.set_edge(self.edge), Unreported::Cosmetic);
            unreported(window.set_dark(self.is_dark), Unreported::Cosmetic);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{state, testing};
    use glint_model::store::Theme;
    use glint_model::style::Color;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_material_behind_a_window_is_as_dark_as_the_windows_own_color(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        for (theme, window, is_dark) in [
            (Theme::Light, None, false),
            (Theme::Dark, None, true),
            // A dark window round files that are light, and the other way round.
            (Theme::Light, Some(0x20), true),
            (Theme::Dark, Some(0xf0), false),
        ] {
            cx.update(|cx| {
                state::update(cx, |s| {
                    s.theme = theme;
                    let window = window.map(|gray| Color([gray; 3]).into());
                    (s.style.light.window, s.style.dark.window) = (window, window);
                });
            });
            cx.run_until_parked();
            let frame = cx.update(|cx| Frame::of(cx));
            assert_eq!(frame.is_dark, is_dark, "{theme:?} with {window:?}");
        }
    }
}
