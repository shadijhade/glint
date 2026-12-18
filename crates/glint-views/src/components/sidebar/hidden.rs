//! What of the sidebar is hidden ([#23](https://github.com/shadijhade/glint/issues/23)): Quick access' places, the
//! Recycle Bin, the labels and the tags, each a [`SidebarPart`].
//!
//! *Hide from sidebar* on a place's own menu ([`Task::HideInSidebar`]) hides it, with Undo ([`hide`]). A right-click
//! on a section's title lists every part, checked while it is shown, and Settings → Files has the same choice. Which
//! are hidden is kept in the settings (`Settings::sidebar_hidden`).
//!
//! [`Task::HideInSidebar`]: crate::components::menus::Task::HideInSidebar

use crate::components::menus::{Entry, Node};
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::{state, t};
use glint_model::sidebar::SidebarPart;

/// The parts the sidebar of this PC has: every one, without the known folders that Windows doesn't have here.
#[must_use]
pub fn parts(cx: &App) -> Vec<SidebarPart> {
    let known = try_explorer(cx).map(|explorer| explorer.read(cx).known_folders().clone());
    // Until the known folders are read, all of them are taken to be here.
    let here = |id| {
        known
            .as_ref()
            .is_none_or(|known| known.is_empty() || known.iter().any(|folder| folder.id == id))
    };
    SidebarPart::ALL
        .into_iter()
        .filter(|part| !matches!(part, SidebarPart::Known(id) if !here(*id)))
        .collect()
}

/// Hides `part`, or shows it again.
pub fn set(part: SidebarPart, hide: bool, cx: &mut App) {
    state::update(cx, |s| part.set_hidden(&mut s.sidebar_hidden, hide));
}

/// Hides `part`, and says so in `window` with Undo and with where it is shown again.
pub fn hide(part: SidebarPart, window: &mut Window, cx: &mut App) {
    set(part, true, cx);
    window.push_notification(
        Notification::success(t!(
            "Right-click a section's title in the sidebar to choose what it shows."
        ))
        .title(t!("{name} is hidden from the sidebar", name = t!(part.name())))
        .action(move |_, _, cx| {
            Button::new("sidebar-undo-hide")
                .label(t!("Undo"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    set(part, false, cx);
                    this.dismiss(window, cx);
                }))
        }),
        cx,
    );
}

/// The rows of a section title's menu: every part, checked while the sidebar shows it.
pub(super) fn menu_rows(cx: &App) -> Vec<Node> {
    let hidden = &state::settings(cx).sidebar_hidden;
    let mut rows = vec![Node::Heading(t!("Shown in the sidebar"))];
    for part in parts(cx) {
        // Quick access' places, then This PC's, then what finds things.
        if matches!(part, SidebarPart::RecycleBin | SidebarPart::Labels) {
            rows.push(Node::Separator);
        }
        let row = Entry::pick(t!(part.name()), IconName::Check, part).checked(!part.is_hidden(hidden));
        rows.push(row.node());
    }
    rows
}
