//! The head's smart button: History appears at the end of a folder's head only when Time Machine would have something
//! to scrub (`glint_core::lens::has_history`: a shadow copy), asked once per folder in the
//! background and kept a minute; never as an always-on icon that opens an empty panel.
//!
//! While its panel is open the button stays, lit, so it can be closed where it was opened. Until the answer is known
//! the button isn't there; when it comes it fades in. The key, the palette and the menus reach Time Machine everywhere.

use crate::components::keyed::keyed;
use crate::{actions, t};
use gpui_kit::SharedString;
use std::time::Duration;

/// How long a folder's "has a history" answer is trusted.
pub const HISTORY_KEPT: Duration = Duration::from_secs(60);

/// One of the head's smart buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lens {
    History,
}

impl Lens {
    /// The order they sit in at the end of the head.
    pub const ALL: [Lens; 1] = [Lens::History];

    /// The element id's number, and so each pill's own animation.
    #[must_use]
    pub fn index(self) -> usize {
        match self {
            Lens::History => 0,
        }
    }

    /// The pill's id (pane-wide unique).
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Lens::History => "pane-head-time-machine",
        }
    }

    /// The word on the pill.
    #[must_use]
    pub fn label(self) -> SharedString {
        match self {
            Lens::History => t!("History"),
        }
    }

    /// What the tooltip says, with the key.
    #[must_use]
    pub fn tip(self) -> SharedString {
        match self {
            Lens::History => keyed(
                "Time Machine: scrub back through this folder's history ({0})",
                &[&actions::ToggleTimeMachine],
            ),
        }
    }

    /// Roughly how wide the pill is, in rem (an icon, the word, the padding), so the chips beside it can be fitted
    /// before it is measured.
    #[must_use]
    pub fn width_rems(self) -> f32 {
        glint_model::num::nearest_f32(self.label().chars().count()) * 0.5 + 3.2
    }
}
