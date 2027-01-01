//! Put in a new folder (F7), and the opposite: Take everything out of a folder.
//!
//! Each is several steps on the disk that Ctrl+Z takes back as one. The items go through Windows' file engine from here,
//! never through the copy queue: a job of the queue is an Undo step of its own, and what goes one folder down or up stays
//! on its drive, where a move is only a rename. A folder goes to the Recycle Bin only when a listing finds nothing in it,
//! hidden files included, but for the one that has its items' marks (`.glint-marks`) and those that say how it looks.

use super::create::new_folder_name;
use super::errors::FileOpError;
use super::model::{Explorer, Prefs, Seen, let_go, mover};
use super::nav::same_item;
use super::ops::{done_before, in_folder, notify_failed};
use super::ops_types::{Confirmation, Deleting, Failing, FileOp, JobKind, MoveItem, NewItem, Performed, Working};
use super::rename::clean_name;
use super::source::Source;
use super::types::{ExplorerEvent, Notice, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use glint_core::cleanup::off_limits;
use glint_core::fsx;
use glint_core::shell::Mover;
use glint_core::thumbs::folder_icon;
use glint_model::better_names::in_common;
use glint_model::entries::{FileEntry, attr, child_path};
use glint_model::location::Location;
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::{into_text, split_extension};
use gpui_kit::{AsyncApp, Context, Task, WeakEntity};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The folder that `items` are in, when it is one and the same.
fn one_folder(items: &[&FileEntry]) -> Option<PathBuf> {
    let folder = items.first()?.path.parent()?;
    let all_in_it = items.iter().all(|item| in_folder(&item.path, folder));
    all_in_it.then(|| folder.to_path_buf())
}

/// What a new folder of `items` is called: what their names have in common, or the name of the only one without its
/// extension. Where that says nothing, it is a "New folder", and so for one item that has no extension, as the item has
/// that name itself when the folder is made.
fn name_for(items: &[&FileEntry]) -> String {
    let own = match items {
        [file] if !file.ext().is_empty() => {
            let (stem, _) = split_extension(&file.name, false);
            clean_name(stem).and_then(Result::ok).map(str::to_owned)
        }
        _ => in_common(items.iter().map(|item| (item.name.as_str(), item.dir))),
    };
    own.unwrap_or_else(new_folder_name)
}

/// Whether `item` counts as something in its folder. The file with the marks of a folder's items doesn't: a move takes
/// each item's marks along, and Windows would ask whether that file replaces the one of the folder they go to. Nor do those
/// that say how the folder looks: the one they would go to would look so.
fn counts(item: &FileEntry) -> bool {
    item.dir || !(item.name.eq_ignore_ascii_case(BESIDE_NAME) || folder_icon::is_of_the_look(&item.name))
}

/// Moves `folder` to the Recycle Bin if nothing in it [counts]. One that can't be listed stays, and so does one listed
/// from instant search's index, which may be behind. The operation and what it did, if there was one: without a Recycle
/// Bin, Windows asks and deletes the folder for good.
///
/// # Errors
///
/// Why the file engine failed.
pub(super) async fn recycle_if_empty(
    source: &dyn Source,
    mover: Mover,
    folder: &Path,
) -> Result<Option<(FileOp, Performed)>, FileOpError> {
    let listed = source.list(&Location::from_path(folder)).await;
    if !listed.is_ok_and(|listed| !listed.from_index && !listed.entries.iter().any(counts)) {
        return Ok(None);
    }
    let op = FileOp::Delete {
        paths: vec![folder.to_path_buf()],
        how: Deleting::ToRecycleBinAlone,
        confirm: Confirmation::Skip,
    };
    let done = source.file_op(op.clone(), mover).await?;
    Ok(Some((op, done)))
}

/// What brings each item of `done` back to where it was.
pub(super) fn ways_back(done: &Performed) -> Vec<MoveItem> {
    let items = done.items.iter();
    items
        .filter_map(|item| MoveItem::back(&item.from, item.to.clone()?))
        .collect()
}

/// Gives the item at `path` the name `name`. Where it is then, or `None` when the person said no in Windows' dialog.
///
/// # Errors
///
/// Why the file engine failed.
async fn rename(source: &dyn Source, mover: Mover, path: &Path, name: &OsStr) -> Result<Option<PathBuf>, FileOpError> {
    let op = FileOp::Rename {
        path: path.to_path_buf(),
        name: name.to_os_string(),
    };
    let done = source.file_op(op, mover).await?;
    Ok(done.items.into_iter().find_map(|item| item.to))
}

/// Has `folder` out of the way of what is `inside`, which is about to be beside it: it takes a free name when one of those
/// has its own, as in "photos\photos". Where it is then, or `None` when the person said no in Windows' dialog.
///
/// # Errors
///
/// Why the file engine failed, or that no name is free.
async fn make_way(
    source: &dyn Source,
    mover: Mover,
    folder: &FileEntry,
    inside: &[&FileEntry],
) -> Result<Option<PathBuf>, FileOpError> {
    let is_inside = |name: &str| {
        let name = name.to_lowercase();
        inside.iter().any(|item| item.lower == name)
    };
    if !is_inside(&folder.name) {
        return Ok(Some(folder.path.clone()));
    }
    let numbered = (2..100).map(|n| format!("{} ({n})", folder.name));
    let places = numbered
        .filter(|name| !is_inside(name))
        .map(|name| folder.path.with_file_name(name));
    let free = source.missing(places.collect()).await;
    let Some(name) = free.first().and_then(|place| place.file_name()) else {
        return Err(FileOpError::Shell(fsx::Error::NoFreeName.into()));
    };
    rename(source, mover, &folder.path, name).await
}

/// Gives the folder at `at`, which was at `was`, its name again if it had to make way for one that has stayed inside.
/// Where it is then.
async fn name_again(source: &dyn Source, mover: Mover, was: &Path, at: &Path) -> PathBuf {
    if at != was
        && let Some(name) = was.file_name()
        && !source.missing(vec![was.to_path_buf()]).await.is_empty()
        && let Ok(Some(named)) = rename(source, mover, at, name).await
    {
        return named;
    }
    at.to_path_buf()
}

/// What takes back that `items` came out of a folder that was at `was`. It was at `at` then and is at `now`, or in the
/// Recycle Bin as `recycled`. The steps are in the order they were done, as the last one is taken back first.
fn put_back(was: &Path, at: &Path, now: &Path, items: Vec<MoveItem>, recycled: Vec<MoveItem>) -> UndoAction {
    let mut steps = Vec::new();
    if at != was {
        steps.push(UndoAction::renamed(was, at));
    }
    steps.push(UndoAction::MoveBack(items));
    if now != at {
        steps.push(UndoAction::renamed(at, now));
    }
    steps.push(UndoAction::BringBack {
        folder: now.to_path_buf(),
        from: recycled,
    });
    UndoAction::Sequence(steps)
}

/// Moves `paths` into the folder `dest` as slow work, and says why some didn't go and whose marks stayed behind. The ways
/// back of those that went.
async fn move_all(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, paths: Vec<PathBuf>, dest: PathBuf) -> Vec<MoveItem> {
    let count = paths.len();
    let op = FileOp::Move { sources: paths, dest };
    let started = this.update(cx, |this, cx| {
        let busy = this.begin_busy(Working::Moving(count), cx);
        (busy, this.source.file_op(op.clone(), Prefs::one(cx, mover)))
    });
    let Ok((busy, moving)) = started else {
        return Vec::new();
    };
    let done = moving.await.unwrap_or_else(|error| {
        let done = done_before(&error);
        let kind = JobKind::Move;
        notify_failed(this, cx, Failing::CopyOrMove { kind, count }, error);
        done
    });
    this.update(cx, |this, cx| {
        this.end_busy(busy, cx);
        // Before the lists: a tab in a folder that went would leave it for the nearest one still there.
        this.take_along(&done.went().into_iter().collect(), cx);
        this.follow(&op, &done, cx);
        Explorer::tell_marks_left(&done, cx);
    })
    .ok();
    ways_back(&done)
}

/// Tells the person `notice`.
fn say(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, notice: Notice) {
    this.update(cx, |_, cx| cx.emit(ExplorerEvent::Notice(notice))).ok();
}

impl Explorer {
    /// The active tab, where its items can be put in a folder or taken out of one: it shows a folder that can be changed
    /// ([`Explorer::new_item_folder`]), not a search's results. Says why not when it can't.
    fn rearranged_tab(&mut self, cx: &mut Context<Self>) -> Option<TabId> {
        let (tab, folder) = self.new_item_folder(cx)?;
        if Self::device_notice(&[folder.to_path_buf()], cx) {
            return None;
        }
        if self.tabs.get(&tab)?.find.is_some() {
            let why = crate::t!("Not while a search's results are shown").to_string();
            cx.emit(ExplorerEvent::Notice(Notice::Message(why)));
            return None;
        }
        Some(tab)
    }

    /// [`Explorer::seen`] if `tab` shows `folder`. Without it nothing is shown there afterwards
    /// ([`Explorer::show_made`]).
    pub(super) fn seen_in(&self, tab: TabId, folder: &Path) -> Option<Seen> {
        self.shows(tab, folder).then(|| self.seen(tab)).flatten()
    }

    /// Puts `items` (the selection by default) in a new folder beside them, named by what their names have in common, and
    /// opens the rename box on it. If nothing goes in, the folder goes again. Items of several folders stay where they
    /// are, and those on their way into a folder already go on.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn put_in_new_folder(&mut self, items: Option<&[FileEntry]>, cx: &mut Context<Self>) -> Task<()> {
        let Some(tab) = self.rearranged_tab(cx) else {
            return Task::ready(());
        };
        let items = match (items, self.tabs.get(&tab)) {
            (Some(items), _) => items.iter().collect(),
            (None, Some(tab)) => tab.rows.chosen(&tab.selection),
            (None, None) => Vec::new(),
        };
        let Some(parent) = one_folder(&items) else {
            return Task::ready(());
        };
        let name = name_for(&items);
        let paths: Vec<PathBuf> = items.into_iter().map(|item| item.path.clone()).collect();
        if paths.iter().any(|path| self.ops.gathering.contains(path)) {
            return Task::ready(());
        }
        self.ops.gathering.extend(paths.iter().cloned());
        let gathered = self.gather(tab, parent, name, paths.clone(), cx);
        cx.spawn(async move |this, cx| {
            gathered.await;
            this.update(cx, |this, _| {
                for path in &paths {
                    this.ops.gathering.remove(path);
                }
            })
            .ok();
        })
    }

    /// Makes the folder `name` in `parent`, moves `paths` into it and shows it in `tab`, for
    /// [`Explorer::put_in_new_folder`].
    fn gather(
        &self,
        tab: TabId,
        parent: PathBuf,
        name: String,
        paths: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let seen = self.seen_in(tab, &parent);
        let (source, mover) = (self.source.clone(), Prefs::one(cx, mover));
        cx.spawn(async move |this, cx| {
            let folder = match source.create_entry(&parent, &name, NewItem::Folder).await {
                Ok(folder) => folder,
                Err(error) => return notify_failed(&this, cx, Failing::Create(NewItem::Folder), error),
            };
            let back = move_all(&this, cx, paths, folder.clone()).await;
            if back.is_empty() {
                // What went wrong is said already.
                recycle_if_empty(&*source, mover, &folder).await.ok();
                this.update(cx, Explorer::reload_recycle_bins).ok();
                return;
            }
            let showing = this.update(cx, |this, cx| {
                let count = back.len();
                let undo = vec![UndoAction::RecycleIfEmpty(folder.clone()), UndoAction::MoveBack(back)];
                let undo = UndoAction::Sequence(undo);
                if this.still_shows(tab, seen.as_ref()) {
                    // The folder with its name open says it, as for New folder. A notice would offer an Undo that no
                    // longer finds the items once the folder has another name.
                    this.remember_undo(UndoWhat::Move(count), undo, cx);
                } else {
                    this.remember_moved(count, &folder, Some(undo), cx);
                }
                let made = Some(vec![folder.clone()]);
                this.show_made(tab, seen, Location::from_path(&parent), made, cx)
            });
            if let Ok(showing) = showing
                && showing.await
            {
                this.update(cx, |this, cx| this.rename_made(tab, &folder, cx)).ok();
            }
        })
    }

    /// Whether [`Explorer::take_out`] is for `folder`. It isn't for a link, as that would empty the folder it leads to, nor
    /// for a folder the PC needs where it is (Windows' own, a known one such as Documents, one with a known one in it), nor
    /// for the folder shown, nor for one that a place such as Recent lists, nor on a phone.
    #[must_use]
    pub fn can_take_out(&self, folder: &FileEntry) -> bool {
        let path = folder.path.as_path();
        let holds = |known: &Path| known.ancestors().any(|above| same_item(above, path));
        folder.dir
            && folder.attrs & attr::REPARSE_POINT == 0
            && self.current_location().is_folder_path()
            && !self.current_location().is_on_device()
            && !self.known.iter().any(|known| holds(&known.path))
            && !off_limits(&into_text(path))
            && !self.shows(self.active_tab_id(), path)
    }

    /// Takes everything out of `folder`, up into the folder it is in, and moves it to the Recycle Bin once nothing is in it.
    /// What came out is selected. Does nothing with a folder it isn't for ([`Explorer::can_take_out`]).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn take_out(&mut self, folder: &FileEntry, cx: &mut Context<Self>) -> Task<()> {
        let Some(tab) = self.rearranged_tab(cx) else {
            return Task::ready(());
        };
        let Some(parent) = folder.path.parent().filter(|_| self.can_take_out(folder)) else {
            return Task::ready(());
        };
        let (folder, parent) = (folder.clone(), parent.to_path_buf());
        let seen = self.seen_in(tab, &parent);
        let (source, mover) = (self.source.clone(), Prefs::one(cx, mover));
        cx.spawn(async move |this, cx| {
            let listed = match source.list(&Location::from_path(&folder.path)).await {
                Ok(listed) => listed.entries,
                Err(error) => {
                    let (path, message) = (into_text(&folder.path), error.message);
                    return say(&this, cx, Notice::CannotOpen { path, message });
                }
            };
            let inside: Vec<&FileEntry> = listed.iter().filter(|item| counts(item)).collect();
            if inside.is_empty() {
                let why = crate::t!("This folder is empty").to_string();
                return say(&this, cx, Notice::Message(why));
            }
            let at = match make_way(&*source, mover, &folder, &inside).await {
                Ok(Some(at)) => at,
                Ok(None) => return,
                Err(error) => {
                    let (kind, count) = (JobKind::Move, inside.len());
                    return notify_failed(&this, cx, Failing::CopyOrMove { kind, count }, error);
                }
            };
            let names = inside.iter().filter_map(|item| item.path.file_name());
            let paths = names.map(|name| child_path(&at, name)).collect();
            this.update(cx, |_, cx| let_go(Some(listed), cx)).ok();
            let back = move_all(&this, cx, paths, parent.clone()).await;
            let recycled = match &back[..] {
                [] => Ok(None),
                _ => recycle_if_empty(&*source, mover, &at).await,
            };
            let recycled = recycled.unwrap_or_else(|error| {
                notify_failed(&this, cx, Failing::Delete, error);
                None
            });
            let now = name_again(&*source, mover, &folder.path, &at).await;
            if back.is_empty() && now == folder.path {
                return;
            }
            let showing = this.update(cx, |this, cx| {
                let shown = if back.is_empty() {
                    this.remember_renamed(&folder.path, &now, cx);
                    vec![now]
                } else {
                    // What is in a folder that was there already came out of one of its name.
                    let right_here = |item: &MoveItem| {
                        let place = item.path.ancestors().find(|path| in_folder(path, &parent));
                        place.map(Path::to_path_buf)
                    };
                    let (out, count) = (back.iter().filter_map(right_here).collect(), back.len());
                    let from = recycled.as_ref().map(|(_, done)| ways_back(done)).unwrap_or_default();
                    let undo = put_back(&folder.path, &at, &now, back, from);
                    this.remember_moved(count, &parent, Some(undo), cx);
                    if let Some((op, done)) = &recycled {
                        this.follow(op, done, cx);
                    }
                    this.reload_recycle_bins(cx);
                    out
                };
                this.show_made(tab, seen, Location::from_path(&parent), Some(shown), cx)
            });
            if let Ok(showing) = showing {
                showing.await;
            }
        })
    }
}
