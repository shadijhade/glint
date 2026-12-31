//! The studio in a Glint that isn't there, for the tests of its pages.

use super::studio::Tab;
use crate::making::theme::Theme;
use crate::sdk::test::{Look, Page, Window, keeps};
use serde_json::json;

/// Glint with the plugin, and its place opened at `tab`.
pub(super) fn begun(look: Look, tab: Option<Tab>) -> (Window, Page) {
    let window = Window::new(crate::plugin(), look, keeps(tab.map(|tab| ("tab", json!(tab.name())))));
    let page = window.place("studio");
    (window, page)
}

/// `theme` with this name.
pub(super) fn called(name: &str, theme: &Theme) -> Theme {
    let mut called = theme.clone();
    called.insert("name".into(), json!(name));
    called
}
