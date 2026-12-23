//! Settings → Right-click menu: the way to the plugins, which have a dialog of their own (`dialogs::plugin::market`).

use super::widgets;
use crate::dialogs::plugin::market::{self, Place};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::plural;

/// The section: what plugins are, how many of them there is a later release of, and the button that goes to them. Settings
/// closes, as what is chosen there can lead on to a folder.
pub(super) fn section(t: &theme::Tokens, cx: &App) -> AnyElement {
    let updates = market::updates(cx);
    let place = if updates == 0 { Place::Browse } else { Place::Updates };
    let open = widgets::button("plugins", t!("Open"), Some(IconName::Blocks)).on_click(move |_, window, cx| {
        window.close_dialog(cx);
        market::open(place, window, cx);
    });
    let known = (updates > 0).then(|| {
        div()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(plural(updates, "update"))
            .into_any_element()
    });
    let hint = t!(
        "Plugins add commands to the right-click menus and the command palette. Get them from the marketplace, or make your own."
    );
    let controls = known.into_iter().chain([open.into_any_element()]).collect();
    let row = widgets::setting_row(t!("Plugin marketplace"), Some(hint), controls, t);
    widgets::section("plugins", t!("Plugins"), None, vec![row], t)
}
