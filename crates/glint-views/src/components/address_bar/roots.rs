//! Where a path can start: the drives of this PC, its known folders, the places that are no folder, and the Windows
//! shares with a connection. The menu after "This PC" lists them, and so does each pane's own (`crate::components::places`).

use crate::components::plugin_pages::ways;
use crate::explorer::{self, DriveKind, Explorer};
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_model::location::{Location, Place};
use glint_model::paths::KnownId;

/// What a [`Root`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RootKind {
    Drive(DriveKind),
    Known(KnownId),
    Recent,
    Gallery,
    RecycleBin,
    /// A plugin's page, by the icon it has.
    Plugin(IconName),
    /// A Windows share with a connection.
    Share,
}

/// One of the places a path can start at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Root {
    /// Its name, in the interface's language.
    pub name: String,
    pub location: Location,
    pub kind: RootKind,
    /// A drive's file system ("NTFS").
    pub fs: Option<String>,
    /// The bytes free on a drive; none when that isn't known.
    pub free: Option<u64>,
}

impl Root {
    fn new(name: impl Into<String>, location: Location, kind: RootKind) -> Root {
        Root {
            name: name.into(),
            location,
            kind,
            fs: None,
            free: None,
        }
    }
}

/// Every drive, the known folders, Recent, Gallery, the Recycle Bin, the pages of plugins and the Windows shares with a
/// connection, in that order.
pub(crate) fn roots(explorer: &Explorer, cx: &App) -> Vec<Root> {
    let drives = explorer.drives().iter().map(|drive| Root {
        fs: Some(drive.fs.clone()),
        free: (drive.total > 0).then_some(drive.free),
        // glint-core names a drive's root as text.
        ..Root::new(
            explorer::drive_name(drive),
            Location::parse(&drive.path),
            RootKind::Drive(drive.kind),
        )
    });
    let known = explorer.known_folders().iter().map(|folder| {
        let name = i18n::translate(folder.name).to_string();
        Root::new(name, Location::from_path(&folder.path), RootKind::Known(folder.id))
    });
    let places = [
        (t!("Recent"), Place::Recent, RootKind::Recent),
        (t!("Gallery"), Place::Gallery, RootKind::Gallery),
        (t!("Recycle Bin"), Place::RecycleBin, RootKind::RecycleBin),
    ];
    let places = places.map(|(name, place, kind)| Root::new(name, Location::Place(place), kind));
    let pages = ways(explorer.plugins()).into_iter();
    let pages = pages.map(|way| Root::new(way.name.clone(), way.to(), RootKind::Plugin(way.icon)));
    let remotes = crate::persistence::app(cx).map_or(&[][..], |app| &app.remotes[..]);
    // A Windows share, at its own path, which the connection keeps as text.
    let shares = remotes
        .iter()
        .map(|remote| Root::new(remote.name.clone(), Location::parse(&remote.endpoint), RootKind::Share));
    let places = places.into_iter().chain(pages).chain(shares);
    drives.chain(known).chain(places).collect()
}
