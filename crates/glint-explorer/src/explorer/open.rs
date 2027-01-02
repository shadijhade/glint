//! Opening things: files, entries, typed locations, and Get access. The notices raise a [`Notice`] for a view to show.
//!
//! What opening a file does is Windows' business: [`Source::open_item`](super::source::Source::open_item)
//! runs the shell's default action (the file's app, Windows' app picker, a shortcut's target). A shortcut to
//! a folder comes back as that folder, and a tab opens it.

use super::actions_types::Request;
use super::archive_types::OpenHow;
use super::errors::{AccessError, OpenWithError, ResolveError};
use super::model::Explorer;
use super::source::Resolved;
use super::types::{ExplorerEvent, Handoff, LoadState, NavOptions, NoAccess, Notice, TabId};
use crate::aware;
use crate::platform::launch;
use crate::state::settings;
use glint_core::access::Access;
use glint_core::fsx;
use glint_model::aware::Clip;
use glint_model::cut::after_prefix;
use glint_model::entries::{
    FileEntry, RawEntry, attr, is_archive_file, is_browsable, is_closed, is_off_disk, is_recycled, with_details,
};
use glint_model::location::{Location, Place};
use glint_model::paths::{Keeper, device_name, into_text, is_gallery, is_recent, is_recycle_bin, is_shadow_path};
use glint_win::shell::device::is_on_device;
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::fmt::Display;
use std::path::Path;

/// The most files, or folders in tabs, that open at once without being asked about first.
pub const OPENED_UNASKED: usize = 10;

/// Whether `entry` is a disc or virtual-disk image Windows can mount as a drive (.iso, .img, .vhd, .vhdx).
#[must_use]
pub fn is_disk_image(entry: &FileEntry) -> bool {
    !entry.dir && !is_off_disk(entry) && !is_recycled(entry) && ["iso", "img", "vhd", "vhdx"].contains(&entry.ext())
}

impl Explorer {
    /// Says Windows keeps a folder closed when something would open or change what's in it, with Get access where it
    /// can help.
    pub fn closed_notice(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(t) = self.tabs.get(&id) else {
            return;
        };
        let can_get_access = t.no_access().is_some_and(NoAccess::can_get);
        cx.emit(ExplorerEvent::Notice(Notice::Closed {
            // The notice names the folder as text.
            path: t.location.text().into_owned(),
            tab: id,
            from_index: t.listing.as_ref().is_some_and(|l| l.from_index),
            can_get_access,
        }));
    }

    /// Says what's in the Recycle Bin is restored, or deleted for good, when something would open, copy or
    /// change it there.
    pub fn recycled_notice(cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Notice(Notice::InRecycleBin));
    }

    /// What is in an archive can't be changed: says so when something would.
    pub fn read_only_notice(cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Notice(Notice::ReadOnly));
    }

    /// Says that `keeper`, when there is one, changes its list of folders itself, as something would add to them or rename,
    /// move or delete one. Whether it said so, for the caller to leave them alone.
    pub(super) fn kept_notice(keeper: Option<Keeper<'_>>, cx: &mut Context<Self>) -> bool {
        let notice = match keeper {
            Some(Keeper::Server(server)) => Notice::SharedBy {
                server: server.to_owned(),
            },
            Some(Keeper::Device(device)) => Notice::StoragesOf {
                device: device.to_owned(),
            },
            None => return false,
        };
        cx.emit(ExplorerEvent::Notice(notice));
        true
    }

    /// Says that what was asked for can't be done on a phone, when one of `paths` is on one. Whether it said so, for the
    /// caller to leave it.
    pub(super) fn device_notice(paths: &[impl AsRef<Path>], cx: &mut Context<Self>) -> bool {
        let device = paths
            .iter()
            .find_map(|path| path.as_ref().to_str().and_then(device_name));
        if let Some(device) = device {
            let device = device.to_owned();
            cx.emit(ExplorerEvent::Notice(Notice::NotOnDevice { device }));
        }
        device.is_some()
    }

    /// Opens a file with its app, as a double-click in File Explorer does; a shortcut to a folder opens the
    /// folder in `tab` (the active one by default). Resolves whether it opened.
    #[must_use = "dropping the task cancels opening; `.detach()` it to let it run"]
    pub fn open_file(
        &mut self,
        path: &(impl AsRef<Path> + ?Sized),
        tab: Option<TabId>,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let path = path.as_ref().to_path_buf();
        let opening = self.source.open_item(&path);
        cx.spawn(async move |this, cx| match opening.await {
            Ok(Some(folder)) => {
                let folder = Location::from_path(folder);
                match this.update(cx, |this, cx| this.navigate_task(folder, NavOptions::in_tab(id), cx)) {
                    Ok(navigation) => navigation.await,
                    Err(_) => false,
                }
            }
            Ok(None) => {
                this.update(cx, |this, cx| this.reload_other_recents(id, cx)).ok();
                true
            }
            Err(error) => {
                could_not_open(&this, cx, &path, error);
                false
            }
        })
    }

    /// Opens the file at `path` as a double click on its row does ([`Explorer::open_entry`]), where no list has it.
    #[must_use = "dropping the task cancels opening; `.detach()` it to let it run"]
    pub fn open_at(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<bool> {
        // What opens it is told by its name and its place alone.
        let file = with_details(
            RawEntry {
                name: path.file_name().unwrap_or_default().to_os_string(),
                path: Some(path.to_path_buf()),
                attrs: if is_on_device(path) { attr::ON_DEVICE } else { 0 },
                ..RawEntry::default()
            },
            "",
        );
        self.open_entry(&file, cx)
    }

    /// Enter or double-click on a row. A folder opens, and so does an archive unless Settings say that its app opens it; a
    /// file opens with its app. The Recycle Bin's items are looked at, not opened; items listed from the index in a closed
    /// folder can't be opened. Resolves whether something opened.
    ///
    /// A previous version of a file, a disk image and a file in an archive or on a phone are [`Handoff`]s: the parts
    /// that own those (previous versions, mounting, archive extraction) act on the event.
    #[must_use = "dropping the task cancels opening; `.detach()` it to let it run"]
    pub fn open_entry(&mut self, entry: &FileEntry, cx: &mut Context<Self>) -> Task<bool> {
        // Listed from the index: its folders open the same way, its files not at all.
        if is_closed(entry) && !entry.dir {
            self.closed_notice(None, cx);
            return Task::ready(false);
        }
        // In the Recycle Bin, an item is looked at, not opened: what's done to it there would be lost.
        if is_recycled(entry) {
            let id = self.active_tab_id();
            self.update_tab(id, |t| {
                t.selection.focus = Some(entry.path.clone());
            });
            self.set_quick_look(true, cx);
            cx.emit(ExplorerEvent::SelectionChanged(id));
            cx.notify();
            return Task::ready(true);
        }
        // What another window opens, one that answers a program's dialog hands to the program.
        if self.choosing().is_some() && !entry.dir {
            return Self::choose(vec![entry.clone()], cx);
        }
        // An archive opens like a folder, for whoever doesn't have its app open it.
        if entry.dir || (is_archive_file(entry) && !settings(cx).archives.in_their_app) {
            return self.navigate_task(Location::from_path(entry.path.clone()), NavOptions::default(), cx);
        }
        self.open_in_its_app(entry, cx)
    }

    /// Opens the one selected archive, whatever a double-click does with one: like a folder, or with the app that Windows has
    /// for it when `in_its_app` (issue #233). A document that is an archive by another name opens like a folder too. Nothing
    /// happens for any other selection, nor in the Recycle Bin.
    pub fn open_archive(&mut self, in_its_app: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else { return };
        let chosen = tab.rows.chosen(&tab.selection);
        let [entry] = chosen.as_slice() else { return };
        let is_one = is_archive_file(entry) || is_browsable(entry);
        if !is_one || is_recycled(entry) || is_closed(entry) {
            return;
        }
        let entry = (*entry).clone();
        if in_its_app && self.choosing().is_none() {
            self.open_in_its_app(&entry, cx).detach();
        } else {
            self.navigate(Location::from_path(entry.path), NavOptions::default(), cx);
        }
    }

    /// Opens the file `entry` with its app, or hands it to the part that has to make a file of it first.
    fn open_in_its_app(&mut self, entry: &FileEntry, cx: &mut Context<Self>) -> Task<bool> {
        // A previous version opens as a read-only copy: apps can't open it where it is. A shadow copy is told
        // by the path's text.
        if is_shadow_path(&into_text(entry.path.as_path())) {
            cx.emit(ExplorerEvent::Handoff(Handoff::VersionFile(entry.path.clone())));
            return Task::ready(true);
        }
        if is_disk_image(entry) {
            cx.emit(ExplorerEvent::Handoff(Handoff::DiskImage(entry.path.clone())));
            return Task::ready(true);
        }
        if is_off_disk(entry) {
            cx.emit(ExplorerEvent::Handoff(Handoff::ArchivedFile(Box::new(entry.clone()))));
            return Task::ready(true);
        }
        self.open_file(&entry.path, None, cx)
    }

    /// Opens what is selected in `pane` ([`Explorer::open_chosen`]).
    pub fn open_selection(&mut self, pane: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.pane_tab(pane) else {
            return;
        };
        let chosen = tab.rows.chosen(&tab.selection).into_iter().cloned().collect();
        self.open_chosen(chosen, cx);
    }

    /// Opens what a person `chose`. One item opens as a double-click opens it ([`Explorer::open_entry`]). Of several the
    /// files do, or the first folder when there are only folders. More than [`OPENED_UNASKED`] files are asked about first
    /// ([`Request::OpenMany`]). In a window that answers a program's dialog the files are chosen together
    /// ([`Request::Choose`]).
    pub fn open_chosen(&mut self, mut chosen: Vec<FileEntry>, cx: &mut Context<Self>) {
        if chosen.len() > 1 {
            if chosen.iter().all(|entry| entry.dir) {
                chosen.truncate(1);
            } else {
                chosen.retain(|entry| !entry.dir);
            }
        }
        if self.choosing().is_some() && chosen.len() > 1 {
            chosen.retain(|entry| !is_recycled(entry) && !is_closed(entry));
            Self::choose(chosen, cx).detach();
        } else if chosen.len() > OPENED_UNASKED {
            cx.emit(ExplorerEvent::Request(Request::OpenMany { files: chosen }));
        } else {
            self.open_entries(&chosen, cx);
        }
    }

    /// Opens each of `entries`, as a double-click on it does ([`Explorer::open_entry`]).
    pub fn open_entries(&mut self, entries: &[FileEntry], cx: &mut Context<Self>) {
        for entry in entries {
            self.open_entry(entry, cx).detach();
        }
    }

    /// Opens each folder and archive that is selected in `pane` in a tab of its own. More than [`OPENED_UNASKED`] are asked
    /// about first ([`Request::OpenTabs`]). A window that answers a program's dialog has one tab, which goes to the first.
    pub fn open_selection_in_tabs(&mut self, pane: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.pane_tab(pane) else {
            return;
        };
        let chosen = tab.rows.chosen(&tab.selection).into_iter();
        let mut folders: Vec<Location> = chosen
            .filter(|entry| (entry.dir || is_archive_file(entry)) && !is_recycled(entry))
            .map(|entry| Location::from_path(entry.path.clone()))
            .collect();
        if self.choosing().is_some() {
            folders.truncate(1);
        }
        if folders.len() > OPENED_UNASKED {
            cx.emit(ExplorerEvent::Request(Request::OpenTabs { folders }));
        } else {
            self.open_in_tabs(folders, cx);
        }
    }

    /// `typed` as a whole path: a name, `..` or `\Windows` is read from the folder shown, as a prompt there reads it.
    /// `None` for one of those where no folder is shown.
    fn read_from_shown(&self, typed: &str) -> Option<String> {
        let part = typed.trim().trim_matches('"');
        if launch::says_where(part) {
            return Some(typed.to_owned());
        }
        let shown = self.active_tab().filter(|tab| tab.location.is_folder_path())?;
        Some(into_text(shown.location.to_path_buf().join(part)))
    }

    /// Opens what someone typed: "This PC", "Recycle Bin", a folder, or a file (its folder, with it selected). A web
    /// address opens in the browser. The task resolves whether it opened.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_to(&mut self, text: &str, cx: &mut Context<Self>) -> Task<bool> {
        let value = text.trim();
        if value.is_empty() || value.eq_ignore_ascii_case("this pc") {
            return self.navigate_task(Location::Place(Place::ThisPc), NavOptions::default(), cx);
        }
        if value.eq_ignore_ascii_case("recycle bin") || is_recycle_bin(value) {
            return self.navigate_task(Location::Place(Place::RecycleBin), NavOptions::default(), cx);
        }
        if value.eq_ignore_ascii_case("recent") || is_recent(value) {
            return self.navigate_task(Location::Place(Place::Recent), NavOptions::default(), cx);
        }
        if value.eq_ignore_ascii_case("gallery") || is_gallery(value) {
            return self.navigate_task(Location::Place(Place::Gallery), NavOptions::default(), cx);
        }
        if let page @ Location::Place(Place::Plugin(_)) = Location::parse(value) {
            return self.navigate_task(page, NavOptions::default(), cx);
        }
        if ["http://", "https://"]
            .iter()
            .any(|web| after_prefix(value, web).is_some())
        {
            cx.open_url(value);
            return Task::ready(true);
        }
        let not_found = fsx::Error::NotFound(value.to_owned()).to_string();
        let Some(whole) = self.read_from_shown(text) else {
            cx.emit(ExplorerEvent::Notice(Notice::Message(not_found)));
            return Task::ready(false);
        };
        let id = self.active_tab_id();
        let resolving = self.source.resolve(&whole);
        cx.spawn(async move |this, cx| match resolving.await {
            Ok(target) => {
                let options = NavOptions::in_tab(id);
                let navigation = match target {
                    Resolved::Folder(folder) => this.update(cx, |this, cx| this.navigate_task(folder, options, cx)),
                    Resolved::File(file) => {
                        let folder = Location::from_path(&file).parent();
                        let options = options.selecting(file);
                        this.update(cx, |this, cx| this.navigate_task(folder, options, cx))
                    }
                };
                match navigation {
                    Ok(navigation) => navigation.await,
                    Err(_) => false,
                }
            }
            Err(ResolveError::Cancelled) => false,
            Err(error) => {
                this.update(cx, |this, cx| {
                    // The path that what was typed stands for.
                    if let ResolveError::Disk(fsx::Error::NotFound(path)) = &error {
                        cx.emit(ExplorerEvent::Notice(Notice::Message(not_found)));
                        this.say_where_it_went(id, &Location::parse(path), cx);
                    } else {
                        cx.emit(ExplorerEvent::Notice(Notice::Message(error.to_string())));
                    }
                })
                .ok();
                false
            }
        })
    }

    /// Goes to the path copied as text, read from the clipboard now, as if it were typed ([`go_to`](Self::go_to)).
    /// Without one nothing happens. The task resolves whether a folder opened.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_to_copied(cx: &mut Context<Self>) -> Task<bool> {
        let reading = aware::clip_now(cx);
        cx.spawn(async move |this, cx| {
            let Clip::Path(path) = reading.await else {
                return false;
            };
            match this.update(cx, |this, cx| this.go_to(&path, cx)) {
                Ok(going) => going.await,
                Err(_) => false,
            }
        })
    }

    /// Get access, as File Explorer's Continue button does: this account may open the tab's folder, and
    /// everything in it, from then on. Windows asks for administrator approval, unless the folder is the
    /// account's own to change. The folder opens if it worked; otherwise the tab says why not.
    #[must_use = "dropping the task cancels the request; `.detach()` it to let it run"]
    pub fn get_access(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) -> Task<()> {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(t) = self.tabs.get(&id).filter(|t| t.no_access().is_some()) else {
            return Task::ready(());
        };
        let location = t.location.clone();
        let asking = self.source.grant_access(Path::new(&location.os_text()));
        cx.spawn(async move |this, cx| {
            let result = asking.await;
            // The tab may have closed or moved on while Windows asked.
            let still_here = this
                .update(cx, |this, _| {
                    this.tabs
                        .get(&id)
                        .is_some_and(|t| t.no_access().is_some() && t.location.same(&location))
                })
                .unwrap_or(false);
            if !still_here {
                return;
            }
            match result {
                Ok(Access::Granted) => {
                    let options = NavOptions {
                        no_history: true,
                        quiet: true,
                        ..NavOptions::in_tab(id)
                    };
                    if let Ok(navigation) = this.update(cx, |this, cx| this.navigate_task(location, options, cx)) {
                        navigation.await;
                    }
                }
                Ok(denied) => {
                    this.update(cx, |this, cx| {
                        this.update_tab(id, |t| {
                            if let LoadState::NoAccess(no_access) = &mut t.load {
                                no_access.refused = denied == Access::Refused;
                                no_access.still_denied = denied == Access::StillDenied;
                            }
                        });
                        this.tab_changed(id, cx);
                    })
                    .ok();
                }
                Err(AccessError::Cancelled) => {}
                Err(error) => {
                    let message = error.to_string();
                    this.update(cx, |_, cx| {
                        cx.emit(ExplorerEvent::Notice(Notice::CouldNotGetAccess {
                            // The notice names the folder as text.
                            path: location.text().into_owned(),
                            message,
                        }));
                    })
                    .ok();
                }
            }
        })
    }
}

/// Opens the file at `path` the way `how` says. What is picked in Windows' app picker can be made to open every file of
/// the kind, so the apps named before are forgotten once it closes.
///
/// # Errors
///
/// Why it didn't open.
pub(super) async fn open_with(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    path: &Path,
    how: &OpenHow,
) -> Result<(), OpenWithError> {
    let Ok(source) = this.read_with(cx, |this, _| this.source.clone()) else {
        return Ok(());
    };
    let opened = source.open_with(path, how).await;
    if matches!(how, OpenHow::Picker) {
        cx.update(aware::apps_changed);
    }
    opened
}

/// Says the file at `path` couldn't be opened, and why in `error`'s words.
pub(super) fn could_not_open(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, path: &Path, error: impl Display) {
    // The path is only shown.
    let path = into_text(path);
    let message = error.to_string();
    this.update(cx, |_, cx| {
        cx.emit(ExplorerEvent::Notice(Notice::CouldNotOpenFile { path, message }));
    })
    .ok();
}
