//! Helpers for the headless window tests (compiled for tests only). The ones that need nothing above the views are
//! `glint_views::testing`'s, which has the explorer's and the kit's too, and are re-exported here.

pub(crate) use glint_views::testing::{
    AtWork, Board, Host, Scratch, bounds_of, by_id, click, click_label, clipboard_text, element, frame_after, frames,
    has, has_id, heard, held_clipboard, idle_plugin, index, notices, open_window, passes_on, press, press_at, role_of,
    second_click_at, set_rtl, settle, settle_notifications, take_down_not_copied, until, written::on_letter,
};

use gpui_kit::App;
use std::sync::MutexGuard;

/// The lock every window test takes first (glint-kit's). Taking it here also has the views' `init` add About, so
/// that Settings opened by the views' fixtures (`open_settings`, which the About tests use) has its About card.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    glint_views::testing::set_top_init(crate::about::init);
    glint_views::testing::lock()
}

/// The start-up sequence of `run`, minus what needs the real PC: the views' part (`glint_views::testing::init`, the
/// explorer's and the kit's among it) and About. After this a test can open windows.
pub(crate) fn init(cx: &mut App) {
    glint_views::testing::set_top_init(crate::about::init);
    glint_views::testing::init(cx);
}
