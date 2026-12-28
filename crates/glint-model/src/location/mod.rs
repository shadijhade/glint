//! Where a tab is: a folder on a disk or on a phone, a folder in an archive, or a place Glint lists itself.
//!
//! [`Location::parse`] reads the text Glint keeps for a place by the rules of [`crate::paths`], and each method gives
//! what the matching `paths` function gives for that text. A path that isn't valid Unicode keeps every unit, because
//! its unpaired surrogates are swapped for stand-ins while a rule runs (`stand_in.rs`).

mod moves;
#[cfg(test)]
mod proptests;
mod stand_in;
#[cfg(test)]
mod tests;

pub use moves::Moves;
pub(crate) use stand_in::StandIns;

use crate::paths::Keeper;
use crate::plugins::OfPlugin;
use crate::{archives, path_json, paths};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::hash::{Hash, Hasher};
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

/// A folder on a disk or on a phone, a folder in an archive, or a place Glint lists itself.
///
/// [`Location::text`] gives back the text [`Location::parse`] read, except that a place comes back spelled as Glint
/// writes it (`shell:Recent` for `SHELL:RECENT`) and an archive's top comes back without the separators that closed
/// it. For a path that isn't valid Unicode, `text` has U+FFFD for each unpaired surrogate, and [`Location::os_text`]
/// keeps every unit. A value built from a variant directly stays that variant, though `parse` may read its text as
/// another, such as a disk path with a name that ends in `.zip`. Two locations are equal when they hold the same
/// units, and [`Location::same`] compares them as [`paths::same_path`] does.
#[derive(Debug, Clone)]
pub enum Location {
    /// A folder Windows lists by its path, such as a drive's folder, a share, a server's list of shares, a WSL folder
    /// or a shadow copy.
    Disk(PathBuf),
    /// A folder in an archive, or the archive's top.
    Archive {
        /// The archive, up to the end of the first name with an archive's extension.
        file: PathBuf,
        /// The text after the archive's name, starting with a separator, or empty for the archive's top.
        inside: String,
    },
    /// A phone, a camera or a player, or a folder on one, by the path that only Glint reads ([`paths::DEVICES`]).
    Device(PathBuf),
    /// A place Glint lists itself.
    Place(Place),
}

/// A place Glint lists itself rather than a folder on a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    /// The drives and known folders, named by the empty text ([`paths::THIS_PC`]).
    ThisPc,
    /// The Recycle Bin ([`paths::RECYCLE_BIN`]).
    RecycleBin,
    /// Windows' Recent Items ([`paths::RECENT`]).
    Recent,
    /// The photos and videos in the gallery's folders ([`paths::GALLERY`]).
    Gallery,
    /// A page that a plugin adds ([`paths::PLUGIN`]).
    Plugin(OfPlugin),
}

/// One step of a breadcrumb trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    /// What the step shows, a folder's name or a place's own name, with U+FFFD for each unpaired surrogate.
    pub name: String,
    /// Where the step goes.
    pub location: Location,
}

impl Place {
    /// The text that names the place, as Glint writes it.
    #[must_use]
    pub const fn text(self) -> &'static str {
        match self {
            Place::ThisPc => paths::THIS_PC,
            Place::RecycleBin => paths::RECYCLE_BIN,
            Place::Recent => paths::RECENT,
            Place::Gallery => paths::GALLERY,
            Place::Plugin(place) => place.text(),
        }
    }

    /// The place `text` names. The named places match in any ASCII case, as the checks in `paths` do.
    fn named(text: &str) -> Option<Place> {
        if text == paths::THIS_PC {
            Some(Place::ThisPc)
        } else if paths::is_recycle_bin(text) {
            Some(Place::RecycleBin)
        } else if paths::is_recent(text) {
            Some(Place::Recent)
        } else if paths::is_gallery(text) {
            Some(Place::Gallery)
        } else {
            OfPlugin::named(text).map(Place::Plugin)
        }
    }
}

impl Location {
    /// The location `text` names, by these rules in this order. The empty text is This PC. The Recycle Bin, Recent and
    /// the Gallery are named in any ASCII case, and a plugin's page as [`paths::plugin_place`] tells. What is on a phone is
    /// told by [`paths::is_device_path`]. A path with a name
    /// that has an archive's extension is in the archive that the first such name ends ([`archives::archive_in_path`]),
    /// and is the archive's top when only separators follow that name. Any other text is a disk path, taken as it is
    /// written.
    #[must_use]
    pub fn parse(text: &str) -> Location {
        Location::from_path(text)
    }

    /// The location `path` names, by the rules of [`Location::parse`], with every unit kept. Names inside an archive
    /// are text, as the archive reader gives them, so an unpaired surrogate after the archive's name becomes U+FFFD.
    #[must_use]
    pub fn from_path(path: impl Into<PathBuf>) -> Location {
        let path = path.into();
        match off_the_disk(&path) {
            Some(location) => location,
            None => Location::Disk(path),
        }
    }

    /// The location's text, with U+FFFD for each unpaired surrogate. [`Location`] says how it matches what was read.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "the location's text, with U+FFFD as its doc says"
    )]
    pub fn text(&self) -> Cow<'_, str> {
        match self {
            Location::Disk(path) | Location::Device(path) => path.to_string_lossy(),
            Location::Archive { file, inside } => Cow::Owned(format!("{}{inside}", file.to_string_lossy())),
            Location::Place(place) => Cow::Borrowed(place.text()),
        }
    }

    /// The location's path with every unit kept, as [`Location::from_path`] takes it.
    #[must_use]
    pub fn os_text(&self) -> Cow<'_, OsStr> {
        match self {
            Location::Disk(path) | Location::Device(path) => Cow::Borrowed(path.as_os_str()),
            Location::Archive { file, inside } => {
                let mut path = file.as_os_str().to_owned();
                path.push(inside);
                Cow::Owned(path)
            }
            Location::Place(place) => Cow::Borrowed(OsStr::new(place.text())),
        }
    }

    /// [`Location::os_text`] as a [`PathBuf`], for the calls that take a path.
    #[must_use]
    pub fn to_path_buf(&self) -> PathBuf {
        PathBuf::from(self.os_text().into_owned())
    }

    /// Whether this is This PC.
    #[must_use]
    pub fn is_this_pc(&self) -> bool {
        matches!(self, Location::Place(Place::ThisPc))
    }

    /// Whether this is the Recycle Bin, as [`paths::is_recycle_bin`] tells.
    #[must_use]
    pub fn is_recycle_bin(&self) -> bool {
        matches!(self, Location::Place(Place::RecycleBin))
    }

    /// Whether this is Recent, as [`paths::is_recent`] tells.
    #[must_use]
    pub fn is_recent(&self) -> bool {
        matches!(self, Location::Place(Place::Recent))
    }

    /// Whether this is the Gallery, as [`paths::is_gallery`] tells.
    #[must_use]
    pub fn is_gallery(&self) -> bool {
        matches!(self, Location::Place(Place::Gallery))
    }

    /// The plugin's page that this is.
    #[must_use]
    pub fn plugin_place(&self) -> Option<OfPlugin> {
        match self {
            Location::Place(Place::Plugin(place)) => Some(*place),
            _ => None,
        }
    }

    /// Whether a page stands there and no list of items: This PC, and what plugins add.
    #[must_use]
    pub fn is_page(&self) -> bool {
        matches!(self, Location::Place(Place::ThisPc | Place::Plugin(_)))
    }

    /// Whether this is a folder, on a disk, on a phone or in an archive, rather than a place, as
    /// [`paths::is_folder_path`] tells.
    #[must_use]
    pub fn is_folder_path(&self) -> bool {
        !matches!(self, Location::Place(_))
    }

    /// Whether this is in an archive or is an archive's top, as [`paths::in_archive_path`] tells.
    #[must_use]
    pub fn in_archive_path(&self) -> bool {
        matches!(self, Location::Archive { .. })
    }

    /// Whether this is a phone, a camera or a player, or a folder on one, as [`paths::is_device_path`] tells.
    #[must_use]
    pub fn is_on_device(&self) -> bool {
        matches!(self, Location::Device(_))
    }

    /// Whether this is a root, as [`paths::is_root`] tells.
    #[must_use]
    pub fn is_root(&self) -> bool {
        // The rule looks only at separators and ASCII, so U+FFFD can stand for an unpaired surrogate.
        paths::is_root(&self.text())
    }

    /// The server (`\\nas`) or the device (`shell:Devices\Pixel 8`) that this is, as [`Keeper::of_list`] tells: a list of
    /// the folders that server shares, or of the device's storages, which is no folder on a disk.
    #[must_use]
    pub fn keeper(&self) -> Option<Keeper<'_>> {
        match self {
            Location::Disk(path) | Location::Device(path) => path.to_str().and_then(Keeper::of_list),
            Location::Archive { .. } | Location::Place(_) => None,
        }
    }

    /// The folder above, as [`paths::parent_path`] finds it. A root's parent is This PC.
    #[must_use]
    pub fn parent(&self) -> Location {
        let path = self.os_text();
        let stand_ins = StandIns::new(&[&path]);
        Location::from_path(stand_ins.restore(paths::parent_path(&stand_ins.text(&path))))
    }

    /// `name` in this folder, joined as [`paths::join_path`] joins it.
    #[must_use]
    pub fn join(&self, name: impl AsRef<OsStr>) -> Location {
        let (folder, name) = (self.os_text(), name.as_ref());
        let stand_ins = StandIns::new(&[&folder, name]);
        let joined = paths::join_path(&stand_ins.text(&folder), &stand_ins.text(name));
        Location::from_path(stand_ins.restore(joined))
    }

    /// The last name, as [`paths::base_name`] finds it, with U+FFFD for each unpaired surrogate.
    #[must_use]
    pub fn base_name(&self) -> Cow<'_, str> {
        // The rule cuts only at separators, so U+FFFD can stand for an unpaired surrogate.
        match self.text() {
            Cow::Borrowed(text) => Cow::Borrowed(paths::base_name(text)),
            Cow::Owned(text) => Cow::Owned(paths::base_name(&text).to_owned()),
        }
    }

    /// The breadcrumb trail, root first, with a shadow copy's top named as [`paths::shadow_name`] names it.
    #[must_use]
    pub fn crumbs(&self) -> Vec<Crumb> {
        self.crumbs_with(paths::shadow_name)
    }

    /// [`Location::crumbs`], with a shadow copy's top named by `name_of_shadow`, which gets a path in the shadow copy.
    fn crumbs_with(&self, name_of_shadow: impl Fn(&str) -> String) -> Vec<Crumb> {
        let path = self.os_text();
        #[expect(
            clippy::disallowed_methods,
            reason = "a shadow copy's top is ASCII, found and named by its text"
        )]
        let shown = path.to_string_lossy();
        let shadow = if paths::is_shadow_path(&shown) {
            name_of_shadow(&shown)
        } else {
            String::new()
        };
        // The shadow copy's name isn't part of the path, so the stand-ins avoid its characters too.
        let stand_ins = StandIns::new(&[&path, OsStr::new(&shadow)]);
        paths::crumbs_with(&stand_ins.text(&path), |_| shadow.clone())
            .into_iter()
            .map(|crumb| Crumb {
                name: paths::into_text(stand_ins.restore(crumb.name)),
                location: Location::from_path(stand_ins.restore(crumb.path)),
            })
            .collect()
    }

    /// The location as a JSON map key, its text when that is valid Unicode and doesn't start with `wide:`, and
    /// otherwise `wide:` followed by its UTF-16 units in hex ([`path_json::to_key`]).
    #[must_use]
    pub fn map_key(&self) -> Cow<'_, str> {
        match self.os_text() {
            Cow::Borrowed(path) => path_json::to_key(path),
            Cow::Owned(path) => Cow::Owned(path_json::to_key(&path).into_owned()),
        }
    }

    /// The location that a key from [`Location::map_key`] names.
    #[must_use]
    pub fn from_map_key(key: &str) -> Location {
        Location::from_path(path_json::from_key(key))
    }

    /// [`paths::path_key`] of the text, which drops closing separators and folds case, as a map key
    /// ([`path_json::to_key`]). [`Location::same`] compares these keys.
    #[must_use]
    pub fn fold_key(&self) -> String {
        let path = self.os_text();
        let stand_ins = StandIns::new(&[&path]);
        let key = stand_ins.restore(paths::path_key(&stand_ins.text(&path)));
        path_json::to_key(&key).into_owned()
    }

    /// The text in lower case with its closing separators kept, as a map key ([`path_json::to_key`]), which is how
    /// folder views are keyed and saved searches compare folders.
    #[must_use]
    pub fn lower_key(&self) -> String {
        let path = self.os_text();
        let stand_ins = StandIns::new(&[&path]);
        let lower = stand_ins.restore(stand_ins.text(&path).to_lowercase());
        path_json::to_key(&lower).into_owned()
    }

    /// Whether both are the same location in any case, with or without a closing separator, as
    /// [`paths::same_path`] tells. Locations whose paths differ in an unpaired surrogate aren't the same.
    #[must_use]
    pub fn same(&self, other: &Location) -> bool {
        self.fold_key() == other.fold_key()
    }

    /// Whether this is `folder` or in it, in any case and by whole names: `C:\Acme2` isn't in `C:\Acme`.
    #[must_use]
    pub fn is_in(&self, folder: &str) -> bool {
        let folder = paths::path_key(folder);
        let path = self.text().to_lowercase();
        !folder.is_empty()
            && path
                .strip_prefix(&folder)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
    }

    /// Whether a drop of `item` on this folder would do something with it, which is when `item` isn't in this folder
    /// already and is neither this folder nor a folder above it.
    #[must_use]
    pub fn droppable(&self, item: &Path) -> bool {
        let folder = self.os_text();
        let stand_ins = StandIns::new(&[&folder, item.as_os_str()]);
        let item = stand_ins.text(item.as_os_str()).into_owned();
        !paths::droppable(&[item], &stand_ins.text(&folder)).is_empty()
    }
}

/// The place, the phone's folder or the archive's that `path` names, or `None` for a path on a disk.
fn off_the_disk(path: &Path) -> Option<Location> {
    #[expect(
        clippy::disallowed_methods,
        reason = "places, phones and archives are found by their names' text, and the units come from the path"
    )]
    let shown = path.to_string_lossy();
    if let Some(place) = Place::named(&shown) {
        return Some(Location::Place(place));
    }
    if paths::is_device_path(&shown) {
        return Some(Location::Device(path.to_owned()));
    }
    let (file, inside) = split_archive(&shown)?;
    let file = if let Cow::Borrowed(_) = shown {
        PathBuf::from(file)
    } else {
        // U+FFFD stands for one unpaired surrogate, so the archive's name is as many UTF-16 units of the path as of
        // its text.
        let units: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .take(file.encode_utf16().count())
            .collect();
        OsString::from_wide(&units).into()
    };
    // An archive's top is one location, so that `inside` is empty there however the path was closed.
    let inside = if inside.trim_start_matches(['\\', '/']).is_empty() {
        String::new()
    } else {
        inside.to_owned()
    };
    Some(Location::Archive { file, inside })
}

/// `text` cut after the first name with an archive's extension, into the archive and what follows it.
fn split_archive(text: &str) -> Option<(&str, &str)> {
    let mut start = 0;
    for name in text.split(['\\', '/']) {
        let end = start + name.len();
        if archives::archive_in_path(name) {
            return text.split_at_checked(end);
        }
        // A separator is one byte.
        start = end + 1;
    }
    None
}

/// Equal when both hold the same units, where `Path` would compare components and ignore a closing separator.
impl PartialEq for Location {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Location::Disk(a), Location::Disk(b)) | (Location::Device(a), Location::Device(b)) => {
                a.as_os_str() == b.as_os_str()
            }
            (
                Location::Archive { file, inside },
                Location::Archive {
                    file: other_file,
                    inside: other_inside,
                },
            ) => file.as_os_str() == other_file.as_os_str() && inside == other_inside,
            (Location::Place(a), Location::Place(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Location {}

impl Hash for Location {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Location::Disk(path) | Location::Device(path) => path.as_os_str().hash(state),
            Location::Archive { file, inside } => {
                file.as_os_str().hash(state);
                inside.hash(state);
            }
            Location::Place(place) => place.hash(state),
        }
    }
}

/// This PC, which the empty text names.
impl Default for Location {
    fn default() -> Self {
        Location::Place(Place::ThisPc)
    }
}

/// The location's text as a JSON string, or `{"wide": [units]}` when it isn't valid Unicode ([`path_json`]).
impl Serialize for Location {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        path_json::serialize(&*self.os_text(), serializer)
    }
}

/// Either form that [`path_json`] writes, read by [`Location::from_path`].
impl<'de> Deserialize<'de> for Location {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        path_json::deserialize::<D, OsString>(deserializer).map(Location::from_path)
    }
}
