//! The menu of drives and places a pane opens for itself: where to go, and that it goes there in that pane, which needs
//! no click first. And the place that a folder is in, which gives it its color ([`KnownPlace`]).

use crate::components::address_bar::{Root, RootKind, roots};
use crate::components::menus::{Entry, Node, Run};
use crate::explorer::{Explorer, KnownFolder, NavOptions};
use crate::kit::prelude::*;
use crate::kit::{drive_icon, known_icon};
use crate::{t, theme};
use glint_core::fsx::DriveKind;
use glint_model::format::format_size;
use glint_model::location::{Location, Place};
use glint_model::paths::{KnownId, into_text};
use std::sync::Arc;

/// The deepest known folder a folder is, or is in, kept until the folder or the list of known folders changes. Who draws
/// in a place's color asks on every frame, and each answer compares the folder with every known folder's path.
#[derive(Default)]
pub struct KnownPlace {
    /// The folder and the list the answer is for. Holding the list keeps its allocation from being reused by a
    /// newer list, which would then look like this one.
    asked: Option<(Location, Arc<[KnownFolder]>)>,
    answer: Option<KnownId>,
}

impl KnownPlace {
    /// The deepest of `known` that `folder` is, or is in.
    fn of(&mut self, folder: &Location, known: &Arc<[KnownFolder]>) -> Option<KnownId> {
        let fresh = self
            .asked
            .as_ref()
            .is_some_and(|(asked, list)| asked == folder && Arc::ptr_eq(list, known));
        if !fresh {
            self.answer = deepest_known(folder, known);
            self.asked = Some((folder.clone(), Arc::clone(known)));
        }
        self.answer
    }

    /// The color `location` lights what is round it with: a special place's own, the color of the nearest of the `known`
    /// folders it is in (Documents, and everything under it), else none of its own.
    pub fn light(&mut self, location: &Location, known: &Arc<[KnownFolder]>, cx: &App) -> Option<Hsla> {
        let place = match location {
            Location::Place(Place::ThisPc | Place::Plugin(_)) | Location::Device(_) => return None,
            Location::Place(Place::RecycleBin) => theme::Place::RecycleBin,
            Location::Place(Place::Recent) => theme::Place::Recent,
            Location::Place(Place::Gallery) => theme::Place::Gallery,
            Location::Disk(_) | Location::Archive { .. } => theme::Place::Known(self.of(location, known)?),
        };
        Some(theme::place_light(place, cx))
    }
}

/// The deepest of `known` that `folder` is, or is in.
fn deepest_known(folder: &Location, known: &[KnownFolder]) -> Option<KnownId> {
    // The known folders are compared with the folder's text, in any case.
    let lower = folder.text().to_lowercase();
    known
        .iter()
        .filter(|known| {
            let base = into_text(&known.path).to_lowercase();
            let base = base.trim_end_matches('\\');
            lower == base || lower.strip_prefix(base).is_some_and(|rest| rest.starts_with('\\'))
        })
        .max_by_key(|known| known.path.as_os_str().len())
        .map(|known| known.id)
}

/// What a row of the menu chooses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GoTo(pub Location);

/// Where a root's section is: a line stands between two of them.
fn section(kind: RootKind) -> usize {
    match kind {
        RootKind::Drive(_) => 0,
        RootKind::Known(_) => 1,
        RootKind::Recent | RootKind::Gallery | RootKind::RecycleBin => 2,
        RootKind::Plugin(_) => 3,
        RootKind::Share => 4,
    }
}

fn icon_of(kind: RootKind) -> IconName {
    match kind {
        RootKind::Drive(kind) => drive_icon(kind),
        RootKind::Known(id) => known_icon(id),
        RootKind::Recent => IconName::Clock,
        RootKind::Gallery => IconName::Images,
        RootKind::RecycleBin => IconName::Trash,
        RootKind::Plugin(icon) => icon,
        RootKind::Share => drive_icon(DriveKind::Network),
    }
}

/// The menu's rows: the drives with what is free on each, then the known folders, the places, the pages of plugins and the
/// shares. The one
/// `here` is in (the drive, for a folder on it) is lit.
pub(crate) fn nodes(explorer: &Explorer, here: &Location, cx: &App) -> Vec<Node> {
    let top = here.crumbs().into_iter().next().map(|crumb| crumb.location);
    let mut rows = Vec::new();
    let mut last = None;
    for root in roots(explorer, cx) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_folder_of_a_folder_is_found_again_when_the_folder_or_the_known_folders_change() {
        let documents = |path: &str| -> Arc<[KnownFolder]> {
            Arc::from([KnownFolder {
                id: KnownId::Documents,
                name: "Documents",
                path: path.into(),
            }])
        };
        let mut place = KnownPlace::default();
        let known = documents("C:\\Users\\Ann\\Documents");
        let taxes = Location::parse("C:\\Users\\Ann\\documents\\Taxes");
        assert_eq!(place.of(&taxes, &known), Some(KnownId::Documents));
        assert_eq!(place.of(&taxes, &known), Some(KnownId::Documents));
        // Documents moved: the same folder is looked up in the new list.
        let moved = documents("D:\\Documents");
        assert_eq!(place.of(&taxes, &moved), None);
        // Another folder is looked up in the same list.
        let moved_taxes = Location::parse("D:\\Documents\\Taxes");
        assert_eq!(place.of(&moved_taxes, &moved), Some(KnownId::Documents));
    }
}
