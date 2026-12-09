//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it. The ones that need only the kit and GPUI, the lock among them, are `glint_kit::testing`'s
//! and are re-exported here, so a test process has one lock.

pub use glint_kit::testing::{lock, open_window, set_rtl};

use crate::{core_bridge, state};
use glint_core::aware::Answer;
use glint_model::aware::Part;
use glint_model::store::Backdrop;
use gpui_kit::App;
use std::cell::RefCell;

/// The explorer's part of the app's start, minus what needs the real PC: the kit's part
/// (`glint_kit::testing::init`), the settings without Mica, and core without its housekeeping threads. After this a
/// test can open windows.
pub fn init(cx: &mut App) {
    glint_kit::testing::init(cx);
    state::init(cx);
    state::update(cx, |settings| settings.backdrop = Backdrop::Solid);
    core_bridge::init_with(cx, false);
}

/// Answers the `call`th probe a fake aware source was asked, as its worker would.
///
/// # Panics
///
/// When there is no `call`th probe, or its channel is closed.
pub fn send_answer(senders: &RefCell<Vec<async_channel::Sender<Answer>>>, call: usize, path: &str, part: Part) {
    let sender = senders.borrow()[call].clone();
    assert!(
        sender
            .try_send(Answer {
                path: path.into(),
                part
            })
            .is_ok()
    );
}
