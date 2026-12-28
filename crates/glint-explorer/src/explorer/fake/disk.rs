//! The fake disk's folders, drives and listings, as a test sets them up.

use super::{BIN_STORE, FakeDisk, Folder, empty_folder, key};
use crate::explorer::folder_icons::Reach;
use crate::explorer::source::{Effect, Resolved, Source};
use crate::explorer::types::{Drive, KnownFolder, ListKind};
use glint_core::index::Elsewhere;
use glint_core::thumbs::FolderIcon;
use glint_model::better_names::Told;
use glint_model::entries::{FileEntry, FoldersAt, Sort, SortKey, sort_entries};
use glint_model::location::Location;
use glint_model::paths::RECYCLE_BIN;
use std::path::PathBuf;
use std::rc::Rc;

impl FakeDisk {
    /// A disk with an empty Recycle Bin, a window to watch for, and deletes that go to the bin.
    #[must_use]
    pub fn new() -> Self {
        let disk = FakeDisk::default();
        {
            let mut state = disk.state.borrow_mut();
            state.window = true;
            // The Recycle Bin and where its items really are start empty.
            state.folders.insert(key(RECYCLE_BIN), empty_folder());
            state.folders.insert(key(BIN_STORE), empty_folder());
        }
        disk
    }

    /// Makes a folder, listing `entries` as the engine would (folders first, natural order).
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn folder(&self, path: &str, entries: Vec<FileEntry>) -> &Self {
        let sorted = sort_entries(
            entries,
            Sort {
                key: SortKey::Name,
                desc: false,
            },
            FoldersAt::First,
            false,
            None,
            None,
            None,
        );
        self.state.borrow_mut().folders.insert(
            key(path),
            Folder {
                entries: sorted,
                stamp: 1.0,
                denied: false,
                archive: None,
                from_index: false,
                trouble: None,
                failure: None,
            },
        );
        self
    }

    /// Makes a folder that is listed from instant search's index: the tab opens it as a folder Windows keeps
    /// closed (read-only, with the closed bar), as core's listing says when the disk refuses and the index has it.
    /// Making it again with [`FakeDisk::folder`] is Windows letting this account in.
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn index_folder(&self, path: &str, entries: Vec<FileEntry>) -> &Self {
        self.folder(path, entries);
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.from_index = true;
        }
        self
    }

    /// Makes a Windows share Windows won't open, for `trouble` (a sign-in, a guest-only server, one asleep…).
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn refuse_share(&self, path: &str, trouble: glint_core::remote::smb::Trouble) -> &Self {
        if !self.state.borrow().folders.contains_key(&key(path)) {
            self.folder(path, Vec::new());
        }
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.trouble = Some(trouble);
        }
        self
    }

    /// Opens a share that was refused: its trouble is gone.
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn accept_share(&self, path: &str) -> &Self {
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.trouble = None;
        }
        self
    }

    /// Makes a folder Windows keeps this account out of.
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn deny(&self, path: &str) -> &Self {
        let mut state = self.state.borrow_mut();
        match state.folders.get_mut(&key(path)) {
            Some(folder) => folder.denied = true,
            None => {
                state.folders.insert(
                    key(path),
                    Folder {
                        entries: Vec::new(),
                        stamp: 1.0,
                        denied: true,
                        archive: None,
                        from_index: false,
                        trouble: None,
                        failure: None,
                    },
                );
            }
        }
        drop(state);
        self
    }

    /// Makes listing a folder fail for `kind`, saying `message`: a read that was stopped, an archive that wants its
    /// password. Making it again with [`FakeDisk::folder`] lists it.
    #[expect(clippy::must_use_candidate, reason = "changes the disk and returns it for chaining")]
    pub fn fail_listing(&self, path: &str, kind: ListKind, message: &str) -> &Self {
        if !self.state.borrow().folders.contains_key(&key(path)) {
            self.folder(path, Vec::new());
        }
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.failure = Some((kind, message.to_string()));
        }
        self
    }

    /// Changes a folder's date, as an add, delete or rename in it does.
    pub fn touch(&self, path: &str) {
        if let Some(folder) = self.state.borrow_mut().folders.get_mut(&key(path)) {
            folder.stamp += 1.0;
        }
    }

    /// Removes a folder from the disk.
    pub fn remove(&self, path: &str) {
        self.state.borrow_mut().folders.remove(&key(path));
    }

    /// Instant search knows that what was at `item` is at `now`, or in the Recycle Bin without one.
    pub fn set_elsewhere(&self, item: &str, now: Option<&str>) {
        self.state.borrow_mut().elsewhere = Some(Elsewhere {
            item: item.into(),
            now: now.map(PathBuf::from),
        });
    }

    /// Holds listings of `path` back until the returned sender sends (or is dropped).
    #[must_use]
    pub fn hold(&self, path: &str) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().gates.insert(key(path), wait);
        gate
    }

    /// Holds reads of `path` as a row ([`Source::entries_of`]), and the question whether it is a folder, back until the
    /// returned sender sends (or is dropped).
    #[must_use]
    pub fn hold_row(&self, path: &str) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().row_gates.insert(key(path), wait);
        gate
    }

    /// Sets the drives that reading the drives answers.
    pub fn set_drives(&self, drives: Vec<Drive>) {
        self.state.borrow_mut().drives = drives;
    }

    /// Holds reading the drives back until the returned sender sends (or is dropped).
    #[must_use]
    pub fn hold_drives(&self) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().drives_gate = Some(wait);
        gate
    }

    /// What is sent is a drive that has answered after the drives were read.
    #[must_use]
    pub fn late_drives(&self) -> async_channel::Sender<Drive> {
        let (sender, late) = async_channel::unbounded();
        self.state.borrow_mut().late_drives = Some(late);
        sender
    }

    /// Sets the known folders that reading them answers.
    pub fn set_known(&self, known: Vec<KnownFolder>) {
        self.state.borrow_mut().known = known;
    }

    /// Makes resolving the typed `text` answer `path`, a folder when `dir` is true.
    pub fn on_resolve(&self, text: &str, path: &str, dir: bool) {
        let found = if dir {
            Resolved::Folder(Location::parse(path))
        } else {
            Resolved::File(PathBuf::from(path))
        };
        self.state.borrow_mut().resolves.insert(text.to_string(), found);
    }

    /// The file at `path` says this of itself.
    pub fn on_told(&self, path: impl Into<PathBuf>, told: Told) {
        self.state.borrow_mut().told.insert(path.into(), told);
    }

    /// Makes opening `path` succeed. `folder` is the folder it turns out to be (a shortcut's target), or `None` when
    /// an app opens it.
    pub fn on_open(&self, path: impl Into<PathBuf>, folder: Option<&str>) {
        self.state
            .borrow_mut()
            .opens
            .insert(path.into(), folder.map(PathBuf::from));
    }

    /// Whether `watch` has a window to watch for.
    pub fn set_window(&self, there: bool) {
        self.state.borrow_mut().window = there;
    }

    /// How many times each folder was listed, in order.
    #[must_use]
    pub fn listed(&self) -> Vec<String> {
        self.state.borrow().listed.clone()
    }

    /// The folders that were looked into for what stands for them, in order.
    #[must_use]
    pub fn looked_into(&self) -> Vec<PathBuf> {
        self.state.borrow().looked_into.clone()
    }

    /// The folder at `path` was given this icon in Windows, or has it no more.
    pub fn give_icon(&self, path: impl Into<PathBuf>, icon: Option<FolderIcon>) {
        let (path, icons) = (path.into(), &mut self.state.borrow_mut().folder_icons);
        match icon {
            Some(icon) => icons.insert(path, icon),
            None => icons.remove(&path),
        };
    }

    /// The folders that were asked for their icons since the last call, and how far that was to go.
    #[must_use]
    pub fn take_icons_asked(&self) -> Vec<(PathBuf, Reach)> {
        std::mem::take(&mut self.state.borrow_mut().icons_asked)
    }

    /// The last set of watched folders.
    #[must_use]
    pub fn watched(&self) -> Vec<PathBuf> {
        self.state.borrow().watched.last().cloned().unwrap_or_default()
    }

    /// How many times a set of folders was watched.
    #[must_use]
    pub fn watch_calls(&self) -> usize {
        self.state.borrow().watched.len()
    }

    /// How many times the watched folders were to be looked at again.
    #[must_use]
    pub fn looks(&self) -> usize {
        self.state.borrow().looks
    }

    /// The effects the model sent, in order.
    #[must_use]
    pub fn effects(&self) -> Vec<Effect> {
        self.state.borrow().effects.clone()
    }

    /// A [`Source`] reading this disk.
    #[must_use]
    pub fn source(&self) -> Rc<dyn Source> {
        Rc::new(self.clone())
    }
}
