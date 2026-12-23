//! The frame of a window, which Windows draws: its corners and the line round it go with the theme. Windows 10 has neither to
//! choose, and its windows stay as they are.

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
}

impl Frame {
    /// The one that Windows gives a window with a title bar by itself.
    pub const USUAL: Self = Self {
        corners: Corners::Round,
        edge: Edge::Usual,
    };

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
        Self { corners, edge }
    }

    /// Gives it to `window`.
    pub fn give(self, window: Hwnd) {
        // From the message pump: Windows may tell the window of it, which mustn't come into one of GPUI's callbacks.
        core_bridge::post_to_ui(move || {
            unreported(window.set_corners(self.corners), Unreported::Cosmetic);
            unreported(window.set_edge(self.edge), Unreported::Cosmetic);
        });
    }
}
