//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it. The ones that need only the kit and GPUI, the lock among them, are `glint_kit::testing`'s,
//! and those that need nothing above the explorer's modules are `glint_explorer::testing`'s. Both are re-exported
//! here, so a test process has one lock.

pub use glint_explorer::testing::{marks, name_of, read_of, send_answer, share, under};
pub use glint_kit::testing::{
    Host, bounds_of, click, click_label, element, frames, has, has_id, lock, open_window, press, role_of, set_rtl,
    settle, settle_notifications, type_into, until,
};

use crate::components::status_bar::index::{Index, IndexState, Volume};
use crate::kit::prelude::Role;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{App, AppContext as _, TestAppContext, VisualTestContext};
use std::sync::OnceLock;

/// The top crate's part of the start, which [`init`] runs once it is set (glint-ui's About card).
static TOP_INIT: OnceLock<fn(&mut App)> = OnceLock::new();

/// Has every later [`init`] in this process also run `top`, the top crate's part of the start. glint-ui's tests set
/// About's, which this crate can't make, so that the views' fixtures (Settings' `open_settings`) open what the app
/// opens.
pub fn set_top_init(top: fn(&mut App)) {
    TOP_INIT.get_or_init(|| top);
}

/// The views' part of the app's start, minus what needs the real PC: the explorer's part
/// (`glint_explorer::testing::init`, the kit's part among it) with hop mode off, then the top crate's part if one is
/// set ([`set_top_init`]). After this a test can open windows.
pub fn init(cx: &mut App) {
    glint_explorer::testing::init(cx);
    // Hop mode's switch is the process's too: a test that ended with it on would hide the next one's cards.
    crate::components::hop::off_for_tests();
    if let Some(top) = TOP_INIT.get() {
        top(cx);
    }
}

/// An app with the skeleton's globals and a window with an empty [`Host`] view.
pub fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(init);
    open_window(cx, |_, cx| cx.new(|_| Host)).0
}

/// An index status with no version or error.
#[must_use]
pub fn index(state: IndexState, volumes: Vec<Volume>) -> Index {
    Index {
        state,
        version: None,
        volumes,
        error: None,
    }
}

/// Renders a frame, then gives the role and label of the peek card, if it is up.
pub fn card(cx: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("peek-card")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}
