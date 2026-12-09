//! Helpers for the headless window tests (compiled for tests only). The ones that need only the kit and GPUI, the
//! lock among them, are `glint_kit::testing`'s, and those that need nothing above the explorer's modules are
//! `glint_explorer::testing`'s. Both are re-exported here.

pub(crate) use glint_explorer::testing::{marks, name_of, read_of, send_answer, share, under};
pub(crate) use glint_kit::testing::{
    Host, bounds_of, click, click_label, element, frames, has, has_id, lock, open_window, press, role_of, set_rtl,
    settle, settle_notifications, type_into,
};

use crate::components::status_bar::index::{Index, IndexState, Volume};
use crate::kit::prelude::Role;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, AppContext as _, TestAppContext, VisualTestContext};

/// The start-up sequence of `run`, minus what needs the real PC: the explorer's part (`glint_explorer::testing::init`,
/// the kit's part among it) and About. After this a test can open windows.
pub(crate) fn init(cx: &mut App) {
    glint_explorer::testing::init(cx);
    // Hop mode's switch is the process's too: a test that ended with it on would hide the next one's cards.
    crate::components::hop::off_for_tests();
    crate::about::init(cx);
}

/// An app with the skeleton's globals and a window with an empty [`Host`] view.
pub(crate) fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(init);
    open_window(cx, |_, cx| cx.new(|_| Host)).0
}

/// An index status with no version or error.
pub(crate) fn index(state: IndexState, volumes: Vec<Volume>) -> Index {
    Index {
        state,
        version: None,
        volumes,
        error: None,
    }
}

/// Renders a frame, then gives the role and label of the peek card, if it is up.
pub(crate) fn card(cx: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("peek-card")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}
