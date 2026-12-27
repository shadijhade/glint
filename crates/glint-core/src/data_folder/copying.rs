//! The copy of the data to another place, in two goes, and taking data away.

use super::home::{FILE, FINISHING, Home, NAME, is_cut_short, is_one_of, is_ours};
use super::lock::LOCK;
use super::{Error, Place};
use crate::fsx::{held_open, link_target, tidy, write_whole};
use crate::recycle::has_no_bin;
use crate::shell;
use glint_model::paths::into_text;
use glint_win::files::{copy_reporting, make_junction};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, DirEntry, FileType};
use std::io;
use std::ops::ControlFlow;
use std::os::windows::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};

/// The file that is where the data is being copied to until all of it is. It says what the first go copies, and then
/// what it has copied.
pub(super) const COPYING: &str = "glint.copying";

/// What isn't copied, by the names at the data's top.
const LEFT_OUT: [&str; 8] = [
    // About the folder it is in.
    LOCK,
    COPYING,
    FILE,
    FINISHING,
    // Nothing has read them since 0.10 (its web view) and 0.19 (the models of photo search).
    "EBWebView",
    "models",
    // Written again when it isn't there, with the paths that it has then.
    "plugin-engine",
    // A portable copy's own.
    "temp",
];

/// What an item of the data is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    /// A folder.
    Folder,
    /// A folder that is a link to another one, as a plugin's can be while it is being written.
    Link(PathBuf),
    /// A file, with its size and when it was last changed.
    File(u64, u64),
}

/// What was copied, by where it is in the data. A folder comes before what is in it.
type Copied = BTreeMap<PathBuf, Kind>;

/// An item to copy.
#[derive(Debug)]
struct Item {
    from: PathBuf,
    kind: Kind,
}

impl Item {
    /// What `entry` is. None for a link to a file, which Windows lets only some people make.
    ///
    /// # Errors
    ///
    /// When Windows doesn't say.
    fn of(entry: &DirEntry) -> io::Result<Option<Self>> {
        let (from, kind) = (entry.path(), entry.file_type()?);
        let kind = if kind.is_symlink_dir() {
            link_target(&from).map(Kind::Link)
        } else if kind.is_dir() {
            Some(Kind::Folder)
        } else if kind.is_file() {
            let found = entry.metadata()?;
            Some(Kind::File(found.len(), found.last_write_time()))
        } else {
            None
        };
        Ok(kind.map(|kind| Self { from, kind }))
    }

    fn size(&self) -> u64 {
        match self.kind {
            Kind::File(size, _) => size,
            Kind::Folder | Kind::Link(_) => 0,
        }
    }

    /// Copies it to `to`, over a file that is there. `heard` is told how many bytes of it are copied, and ends the
    /// copy.
    ///
    /// # Errors
    ///
    /// When Windows can't copy it.
    fn copy(&self, to: &Path, heard: &dyn Fn(u64) -> ControlFlow<()>) -> io::Result<()> {
        match &self.kind {
            Kind::Folder => fs::create_dir_all(to),
            // Not every drive keeps links. The plugin that is being written is still where it is.
            Kind::Link(target) => {
                tidy(make_junction(to, target));
                Ok(())
            }
            Kind::File(..) => copy_reporting(&self.from, to, true, heard),
        }
    }
}

impl Home {
    /// The items of the data at `place`.
    ///
    /// # Errors
    ///
    /// When a folder can't be read.
    fn items(&self, place: &Place) -> Result<BTreeMap<PathBuf, Item>, Error> {
        let mut items = BTreeMap::new();
        for folder in self.folders(place) {
            let mut unread = vec![PathBuf::new()];
            while let Some(inside) = unread.pop() {
                read_folder(&folder.join(&inside), |entry| {
                    let name = entry.file_name();
                    let is_at_the_top = inside.as_os_str().is_empty();
                    if is_cut_short(&name) || is_at_the_top && is_one_of(&name, &LEFT_OUT) {
                        return Ok(());
                    }
                    if let Some(item) = Item::of(entry)? {
                        let inside = inside.join(name);
                        if item.kind == Kind::Folder {
                            unread.push(inside.clone());
                        }
                        items.insert(inside, item);
                    }
                    Ok(())
                })?;
            }
        }
        Ok(items)
    }

    /// The bytes of the data at `place`.
    ///
    /// # Errors
    ///
    /// When a folder can't be read.
    pub(super) fn size(&self, place: &Place) -> Result<u64, Error> {
        Ok(self.items(place)?.values().map(Item::size).sum())
    }

    /// The first go: copies the data from `from` to `to` while Glint runs. `heard` is told how many bytes are copied so
    /// far, and stops it.
    ///
    /// # Errors
    ///
    /// When it is stopped, or an item can't be copied.
    pub(super) fn copy_first(
        &self,
        from: &Place,
        to: &Place,
        heard: &dyn Fn(u64) -> ControlFlow<()>,
    ) -> Result<(), Error> {
        let items = self.items(from)?;
        for folder in self.folders(to) {
            fs::create_dir_all(folder).map_err(|error| Error::uncopied(folder, error))?;
        }
        // Of a copy that is cut short, all is known.
        self.note(to, items.iter().map(|(inside, item)| (inside, &item.kind)))?;
        let mut copied = Copied::new();
        let copy = || {
            let mut bytes = 0;
            for (inside, item) in items {
                let done = item.copy(&self.at(to, &inside), &|of_it| heard(bytes + of_it));
                if done.is_ok() {
                    bytes += item.size();
                    copied.insert(inside, item.kind);
                }
                if heard(bytes).is_break() {
                    return Err(Error::Cancelled);
                }
                match done {
                    // It has gone since, or is open so that nobody else can read it. The second go sees to it.
                    Err(error) if error.kind() != io::ErrorKind::NotFound && !held_open(&error) => {
                        return Err(Error::uncopied(&item.from, error));
                    }
                    _ => {}
                }
            }
            Ok(())
        };
        copy()?;
        // By this, the second go knows what isn't copied yet.
        self.note(to, &copied)
    }

    /// Writes down at `to` what is `copied` there.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn note<'a>(&self, to: &Place, copied: impl IntoIterator<Item = (&'a PathBuf, &'a Kind)>) -> Result<(), Error> {
        let file = self.at(to, COPYING);
        // What has a name that isn't text is copied again by the second go.
        let copied: BTreeMap<&str, &Kind> = copied
            .into_iter()
            .filter(|(_, kind)| !matches!(kind, Kind::Link(target) if target.to_str().is_none()))
            .filter_map(|(inside, kind)| Some((inside.to_str()?, kind)))
            .collect();
        serde_json::to_vec(&copied)
            .map_err(io::Error::from)
            .and_then(|copied| write_whole(&file, &copied))
            .map_err(|error| Error::uncopied(&file, error))
    }

    /// What was written down at `to`. None when no copy was begun there.
    pub(super) fn noted(&self, to: &Place) -> Option<Copied> {
        serde_json::from_slice(&fs::read(self.at(to, COPYING)).ok()?).ok()
    }

    /// The second go, once no Glint changes the data any more: brings the copy at `to` up to date with `from`. Without
    /// a `from`, the copy is all there is.
    ///
    /// # Errors
    ///
    /// When the copy isn't there, or an item can't be copied.
    pub(super) fn copy_rest(&self, from: Option<&Place>, to: &Place) -> Result<(), Error> {
        let copied = self.noted(to).ok_or(Error::Gone)?;
        // Read as empty, a folder that is gone with its drive would have the copy of all that was in it deleted.
        let is_there = |from: &&Place| {
            let mut gone = self.folders(from).into_iter().filter(|folder| !folder.is_dir());
            !gone.any(|gone| copied.keys().any(|inside| self.at(from, inside).starts_with(gone)))
        };
        if let Some(from) = from.filter(is_there) {
            let items = self.items(from)?;
            for (inside, kind) in copied.iter().rev().filter(|(inside, _)| !items.contains_key(*inside)) {
                tidy(remove(&self.at(to, inside), kind));
            }
            for (inside, item) in items {
                let (at, before) = (self.at(to, &inside), copied.get(&inside));
                if before == Some(&item.kind) {
                    continue;
                }
                if let Some(before) = before {
                    tidy(remove(&at, before));
                }
                match item.copy(&at, &|_| ControlFlow::Continue(())) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => {
                        return Err(Error::uncopied(&item.from, error));
                    }
                    _ => {}
                }
            }
        }
        let note = self.at(to, COPYING);
        fs::remove_file(&note).map_err(|error| Error::uncopied(&note, error))
    }

    /// Deletes what a copy that isn't used put at `to`, and nothing else.
    pub(super) fn take_back(&self, to: &Place) {
        for (inside, kind) in self.noted(to).unwrap_or_default().iter().rev() {
            tidy(remove(&self.at(to, inside), kind));
        }
        tidy(fs::remove_file(self.at(to, COPYING)));
        if let Place::Chosen(folder) = to
            && folder.file_name().is_some_and(|name| name == NAME)
        {
            // It goes only when nothing is in it.
            tidy(fs::remove_dir(folder));
        }
    }

    /// Takes away the data at `place`, and nothing else that is there: to the Recycle Bin, or for good where Windows
    /// has none.
    ///
    /// # Errors
    ///
    /// When Windows doesn't take an item away.
    pub(super) fn clear(&self, place: &Place) -> Result<(), Error> {
        for folder in self.folders(place) {
            let items = data_in(folder)?;
            if has_no_bin(&into_text(folder)) {
                delete(items)?;
            } else if !items.is_empty() {
                (self.recycle)(items.into_iter().map(|(path, _)| path).collect())?;
            }
        }
        Ok(())
    }

    /// Takes away the data that is still where it was before the last move.
    ///
    /// # Errors
    ///
    /// When it can't be taken away, or that can't be written down.
    pub(super) fn delete_left(&self) -> Result<(), Error> {
        let mut entry = self.read();
        let Some(left) = entry.left.take().filter(|left| *left != entry.place) else {
            return Ok(());
        };
        self.clear(&left)?;
        if let Place::Chosen(folder) = &left {
            // It goes only when nothing else is in it.
            tidy(fs::remove_dir(folder));
        }
        self.write(entry).map_err(Error::Unwritten)
    }
}

/// What is Glint's at the top of `folder`.
///
/// # Errors
///
/// When Windows can't read it.
fn data_in(folder: &Path) -> Result<Vec<(PathBuf, FileType)>, Error> {
    let mut items = Vec::new();
    read_folder(folder, |entry| {
        if is_ours(&entry.file_name()) {
            items.push((entry.path(), entry.file_type()?));
        }
        Ok(())
    })?;
    Ok(items)
}

/// Deletes `items` for good, and of a link only the link.
///
/// # Errors
///
/// When Windows doesn't delete one. The others are deleted.
fn delete(items: Vec<(PathBuf, FileType)>) -> Result<(), Error> {
    let gone = |(path, kind): (PathBuf, FileType)| {
        let gone = if kind.is_symlink_dir() {
            fs::remove_dir(&path)
        } else if kind.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        gone.map_err(|error| Error::Undeleted {
            path: into_text(path),
            error,
        })
    };
    items.into_iter().map(gone).fold(Ok(()), Result::and)
}

/// Deletes the data in `folder` for good, and nothing else that is there. The folder goes as well when it is empty then.
///
/// # Errors
///
/// When Windows can't read the folder, or doesn't delete an item. The others are deleted.
pub(super) fn erase(folder: &Path) -> Result<(), Error> {
    delete(data_in(folder)?)?;
    tidy(fs::remove_dir(folder));
    Ok(())
}

/// Moves `items` to the Recycle Bin. Windows asks about one that is too big for it.
///
/// # Errors
///
/// When Windows can't, or the person said no.
pub(super) fn recycle(items: Vec<PathBuf>) -> Result<(), Error> {
    if shell::recycle(0, items)?.completed {
        Ok(())
    } else {
        Err(Error::Cancelled)
    }
}

/// Gives each entry of `folder` to `each`. One that isn't there has none.
///
/// # Errors
///
/// When Windows can't read it, or `each` fails.
fn read_folder(folder: &Path, mut each: impl FnMut(&DirEntry) -> io::Result<()>) -> Result<(), Error> {
    let read = match fs::read_dir(folder) {
        Ok(mut entries) => entries.try_for_each(|entry| each(&entry?)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    };
    read.map_err(|error| Error::Unread {
        path: into_text(folder),
        error,
    })
}

/// Deletes the copy of an item of this `kind`. A folder with something in it stays.
///
/// # Errors
///
/// When Windows can't delete it.
fn remove(at: &Path, kind: &Kind) -> io::Result<()> {
    match kind {
        Kind::Folder | Kind::Link(_) => fs::remove_dir(at),
        Kind::File(..) => fs::remove_file(at),
    }
}
