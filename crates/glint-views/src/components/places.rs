//! The menu of drives and places a pane opens for itself: where to go, and that it goes there in that pane, which needs
//! no click first.

use crate::components::address_bar::{Root, RootKind, roots};
use crate::components::menus::{Entry, Node, Run};
use crate::explorer::{Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::kit::{drive_icon, known_icon};
use crate::t;
use glint_core::fsx::DriveKind;
use glint_model::format::format_size;
use glint_model::location::Location;

/// What a row of the menu chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GoTo(pub Location);

/// Where a root's section is: a line stands between two of them.
fn section(kind: RootKind) -> usize {
    match kind {
        RootKind::Drive(_) => 0,
        RootKind::Known(_) => 1,
        RootKind::Recent | RootKind::Gallery | RootKind::RecycleBin => 2,
        RootKind::Share => 3,
    }
}

fn icon_of(kind: RootKind) -> IconName {
    match kind {
        RootKind::Drive(kind) => drive_icon(kind),
        RootKind::Known(id) => known_icon(id),
        RootKind::Recent => IconName::Clock,
        RootKind::Gallery => IconName::Images,
        RootKind::RecycleBin => IconName::Trash,
        RootKind::Share => drive_icon(DriveKind::Network),
    }
}

/// The menu's rows: the drives with what is free on each, then the known folders, the places and the shares. The one
/// `here` is in (the drive, for a folder on it) is lit.
pub(crate) fn nodes(explorer: &Explorer, here: &Location, cx: &App) -> Vec<Node> {
    let top = here.crumbs().into_iter().next().map(|crumb| crumb.location);
    let mut rows = Vec::new();
    let mut last = None;
    for root in roots(explorer.drives(), explorer.known_folders(), cx) {
        let section = section(root.kind);
        if last.replace(section).is_some_and(|last| last != section) {
            rows.push(Node::Separator);
        }
        rows.push(row(root, here, top.as_ref()).node());
    }
    rows
}

fn row(root: Root, here: &Location, top: Option<&Location>) -> Entry {
    let lit = root.location.same(here) || top.is_some_and(|top| root.location.same(top));
    let free = root.free.map(|free| t!("{size} free", size = format_size(free)));
    let mut row = Entry::new(root.name.into(), icon_of(root.kind), Run::pick(GoTo(root.location))).active(lit);
    row.hint = free;
    row
}

/// Goes where `chosen` in the menu says, in `pane`.
pub(crate) fn chosen(explorer: &Entity<Explorer>, pane: usize, chosen: Option<&Run>, cx: &mut App) {
    if let Some(GoTo(location)) = chosen.and_then(Run::picked::<GoTo>) {
        go(explorer, pane, location.clone(), cx);
    }
}

/// Opens `location` in `pane`, which becomes the one the keyboard is in.
pub(crate) fn go(explorer: &Entity<Explorer>, pane: usize, location: Location, cx: &mut App) {
    explorer.update(cx, |explorer, cx| {
        explorer.focus_pane(pane, cx);
        explorer.navigate(location, NavOptions::default(), cx);
    });
}
