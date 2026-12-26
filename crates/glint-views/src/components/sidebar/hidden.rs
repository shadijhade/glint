//! What of the sidebar is hidden ([#23](https://github.com/shadijhade/glint/issues/23)): whole sections, and the places
//! that are there by themselves, each a [`SidebarPart`].
//!
//! *Hide from sidebar* on a place's own menu ([`Task::HideInSidebar`]) and on a section title's hides it, with Undo
//! ([`hide`]). While the sidebar is edited (`edit.rs`) everything is listed, and a press hides it or shows it again.
//! Which are hidden is kept in the settings (`Settings::sidebar_hidden`).
//!
//! [`Task::HideInSidebar`]: crate::components::menus::Task::HideInSidebar

use crate::explorer::{drive_name, try_explorer};
use crate::kit::prelude::*;
use crate::notices::OFFER_FOR;
use crate::{state, t};
use glint_model::location::{Location, Place};
use glint_model::paths::into_text;
use glint_model::sidebar::{SidebarPart, SidebarSection};
use std::path::Path;

/// Hides `part`, or shows it again.
pub fn set(part: &SidebarPart, hide: bool, cx: &mut App) {
    state::update(cx, |s| part.set_hidden(&mut s.sidebar_hidden, hide));
}

/// Shows `section` again if it is hidden: something was just added to it, to be seen there.
pub fn show_section(section: SidebarSection, cx: &mut App) {
    let part = SidebarPart::Section(section);
    if part.is_hidden(&state::settings(cx).sidebar_hidden) {
        set(&part, false, cx);
    }
}

/// Hides `part`, and says so in `window` with Undo, and with the way to show it again later.
pub fn hide(part: SidebarPart, window: &mut Window, cx: &mut App) {
    set(&part, true, cx);
    let name = name_of(&part, cx);
    window.push_notification(
        Notification::success(t!("Edit sidebar shows it again: right-click the sidebar."))
            .title(t!("{name} is hidden from the sidebar", name = isolate(name)))
            .action(move |_, _, cx| {
                let part = part.clone();
                Button::new("sidebar-undo-hide")
                    .label(t!("Undo"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        set(&part, false, cx);
                        this.dismiss(window, cx);
                    }))
            })
            .hide_after(OFFER_FOR),
        cx,
    );
}

/// What `part` is called in the sidebar.
fn name_of(part: &SidebarPart, cx: &App) -> SharedString {
    match part {
        SidebarPart::Recent => t!("Recent"),
        SidebarPart::Gallery => t!("Gallery"),
        SidebarPart::Known(id) => t!(id.name()),
        SidebarPart::RecycleBin => t!("Recycle Bin"),
        SidebarPart::Section(section) => t!(section.title()),
        SidebarPart::Workspaces => t!("Workspaces"),
        SidebarPart::AddConnection => t!("Add a connection"),
        SidebarPart::Foot(foot) => t!(foot.title()),
        SidebarPart::Plugin(place) => {
            let location = Location::Place(Place::Plugin(*place));
            let named = try_explorer(cx).map(|explorer| explorer.read(cx).tab_name(&location));
            named.map_or_else(|| place.label().into(), Into::into)
        }
        SidebarPart::Drive(root) => {
            let explorer = try_explorer(cx).map(|explorer| explorer.read(cx));
            let drive = explorer.and_then(|e| e.drives().iter().find(|drive| drive.path == *root));
            // A cloud drive is called by its folder, and a drive that is gone by now by its root.
            let folder = || Path::new(root).file_name().map_or_else(|| root.clone(), into_text);
            drive.map_or_else(folder, drive_name).into()
        }
    }
}
