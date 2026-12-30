//! What goes into a zip or a 7z that is there already: files dropped on it or in its window, pasted there, or copied or
//! moved there from the other pane. glint-core adds them. The originals of a move go to the Recycle Bin once the archive is
//! known to hold them whole, as those of Compress to do where Settings say so, and Undo brings them back.
//!
//! A folder can have a name like an archive's, so a path alone doesn't tell the two apart. The tabs' lists do, as far as
//! they show either ([`Explorer::takes_files`]), and the disk is asked when files are to be added ([`archive_at`]).

use super::archive::{Lane, staging};
use super::archive_types::{AddRequest, ArchiveFailure, ArchiveNotice, Doing, SkippedVerb, Subject};
use super::model::{Explorer, Prefs};
use super::nav::same_item;
use super::ops::{ask_too_big, done_before, droppable, is_bin, notify_failed, takes_back};
use super::ops_types::{Confirmation, Deleting, Failing, FileOp, JobKind, Working};
use super::source::Source;
use super::tab::Tab;
use super::types::ExplorerEvent;
use super::undo_types::{UndoAction, UndoWhat};
use crate::platform::dragdrop::DropPlace;
use crate::state::settings;
use glint_model::archives::archive_in_path;
use glint_model::entries::InArchive;
use glint_model::file_lego::is_packable_archive;
use glint_model::location::Location;
use glint_model::paths::{into_text, is_shadow_path};
use gpui_kit::{App, AsyncApp, Context, Task, WeakEntity};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A folder in a zip or a 7z on a disk, for files to go into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct IntoArchive {
    /// The archive's file.
    pub archive: PathBuf,
    /// The folder in it as its window names it (`2024\summer`). Empty for the archive's top.
    pub folder: String,
}

impl IntoArchive {
    /// The folder's path as its window names it.
    fn shown(&self) -> PathBuf {
        if self.folder.is_empty() {
            self.archive.clone()
        } else {
            self.archive.join(&self.folder)
        }
    }
}

/// What a place is to files that are to go into it.
enum Taking {
    /// A folder of its own, on a disk or on a phone, or one of Glint's places. Also what only its name says to be in an
    /// archive that takes no files: Windows knows better.
    Folder,
    /// A folder in an archive that files can be added to.
    Archive(IntoArchive),
    /// An archive that nothing can be added to, or a folder in one.
    Nothing,
}

/// What the list of a tab tells of a place whose name says that it is in an archive.
enum Told {
    /// It is a folder on a disk, or in one, with a name like an archive's.
    OnDisk,
    /// It is an archive, or a folder in one: in one that is in an archive itself when `nested`.
    InArchive { nested: bool },
}

/// What the list of `tab` tells of `dest`, which it shows, or has as an item, or is somewhere in.
fn told_by(tab: &Tab, dest: &Path) -> Option<Told> {
    let (listing, shown) = (tab.listing.as_ref()?, tab.location.os_text());
    let shown = Path::new(&shown);
    let is_nested = |inside: &InArchive| {
        let archive = inside.path.to_path_buf();
        !same_item(&archive, &inside.outer) && dest.ancestors().any(|above| same_item(above, &archive))
    };
    if dest.parent().is_some_and(|parent| same_item(parent, shown)) {
        let units = dest.as_os_str().len();
        let mut entries = listing.entries.iter();
        let entry = entries.find(|entry| entry.path.as_os_str().len() == units && same_item(&entry.path, dest))?;
        return Some(match &listing.archive {
            Some(inside) => Told::InArchive {
                nested: !entry.dir || is_nested(inside),
            },
            None if entry.dir => Told::OnDisk,
            None => Told::InArchive { nested: false },
        });
    }
    if !shown.ancestors().any(|above| same_item(above, dest)) {
        return None;
    }
    let inside = listing.archive.as_ref();
    let inside = inside.filter(|inside| dest.ancestors().any(|above| same_item(above, &inside.outer)));
    Some(inside.map_or(Told::OnDisk, |inside| Told::InArchive {
        nested: is_nested(inside),
    }))
}

/// The copies of what was dragged out of an archive last.
pub(super) struct DraggedOut {
    /// The folder in the archive that all of it is in.
    pub from: PathBuf,
    pub copies: Vec<PathBuf>,
}

impl DraggedOut {
    /// Whether `files`, let go over the folder `dest`, are these copies, back where they came from.
    fn are_back(&self, files: &[PathBuf], dest: &Path) -> bool {
        same_item(&self.from, dest)
            && files.len() == self.copies.len()
            && files
                .iter()
                .all(|file| self.copies.iter().any(|copy| same_copy(copy, file)))
    }
}

/// Whether `a` and `b` are one copy that Glint made. Windows may spell the folders above it in another way ("SHADI~1") once
/// it is dragged. Each extraction has a folder of its own, so the last names tell.
fn same_copy(a: &Path, b: &Path) -> bool {
    a.components().rev().take(3).eq(b.components().rev().take(3))
}

impl Explorer {
    /// Whether the dragged `files` are the copies of what was dragged out of an archive last.
    #[must_use]
    pub fn are_out_of_archive(&self, files: &[PathBuf]) -> bool {
        let copies = self
            .archives
            .dragged
            .as_ref()
            .map_or(&[][..], |dragged| &dragged.copies);
        let is_copy = |file: &PathBuf| copies.iter().any(|copy| same_copy(copy, file));
        files.first().is_some_and(is_copy)
    }

    /// What `dest` is to files that are to go into it.
    fn taking(&self, dest: &Path) -> Taking {
        let Location::Archive { file, inside } = Location::from_path(dest) else {
            return Taking::Folder;
        };
        // One in a previous version of a folder can't be written to.
        let takes = is_packable_archive(&file) && !is_shadow_path(&into_text(&file));
        let nested = match self.tabs.values().find_map(|tab| told_by(tab, dest)) {
            Some(Told::InArchive { nested }) => nested,
            None if takes => archive_in_path(&inside),
            Some(Told::OnDisk) | None => return Taking::Folder,
        };
        if takes && !nested {
            Taking::Archive(IntoArchive {
                archive: file,
                folder: inside.trim_matches(['\\', '/']).to_owned(),
            })
        } else {
            Taking::Nothing
        }
    }

    /// The folder in an archive that `dest` is, if files can be added there.
    fn folder_in_archive(&self, dest: &Path) -> Option<IntoArchive> {
        match self.taking(dest) {
            Taking::Archive(into) => Some(into),
            Taking::Folder | Taking::Nothing => None,
        }
    }

    /// Whether files can go into `dest`, as far as a tab tells: they can be added to a zip or a 7z on a disk, and to no
    /// other archive.
    #[must_use]
    pub fn takes_files(&self, dest: &Path) -> bool {
        !matches!(self.taking(dest), Taking::Nothing)
    }

    /// Whether `dest` is an archive that files can be added to, or a folder in one. It takes no links, and nothing in it can
    /// be renamed or deleted.
    #[must_use]
    pub fn adds_to_archive(&self, dest: &Path) -> bool {
        self.folder_in_archive(dest).is_some()
    }

    /// Whether a drop of `files` on `dest` would do something. What was dragged out of a folder in an archive can't be told
    /// from other files by where it is: it is a copy, and that folder doesn't take it back.
    #[must_use]
    pub fn takes_drop(&self, files: &[PathBuf], dest: &Path) -> bool {
        is_bin(dest) || (files.iter().any(|file| droppable(file, dest)) && !self.were_dragged_from(files, dest))
    }

    /// Whether `files` are what was dragged last out of `dest`, a folder in an archive.
    pub(super) fn were_dragged_from(&self, files: &[PathBuf], dest: &Path) -> bool {
        let dragged = self.archives.dragged.as_ref();
        dragged.is_some_and(|dragged| dragged.are_back(files, dest))
    }

    /// What `dest` is to a drop.
    #[must_use]
    pub fn drop_place(&self, dest: &Path, cx: &App) -> DropPlace {
        if self.adds_to_archive(dest) {
            let moves = settings(cx).archives.deletes_originals;
            DropPlace::Archive { moves }
        } else {
            DropPlace::of(dest)
        }
    }

    /// Reads the folder `into` again where a tab on screen shows it, with `items`, which were added there, selected. Else
    /// the archive is selected where one shows the folder that it is in.
    fn show_added(
        &mut self,
        into: &IntoArchive,
        items: Vec<PathBuf>,
        began: Instant,
        cx: &mut Context<Self>,
    ) -> Option<Task<bool>> {
        let shown = into.shown();
        if let Some(tab) = self.showing(&shown) {
            return self.show_again(tab, &shown, items, began, cx);
        }
        let folder = into.archive.parent()?;
        let tab = self.showing(folder)?;
        self.show_again(tab, folder, vec![into.archive.clone()], began, cx)
    }

    /// Whether the keyboard is on the archive, or on one of the `items` that were added to it, in a tab on screen.
    fn is_added_seen(&self, items: &[PathBuf], archive: &Path) -> bool {
        self.visible_tabs()
            .into_iter()
            .any(|tab| self.is_on(tab, archive) || items.iter().any(|item| self.is_on(tab, item)))
    }
}

/// `paths` for the words of a notice, where a name is only shown.
pub(super) fn subject(paths: &[PathBuf]) -> Subject {
    match paths {
        [one] => Subject::One(shown_name(one)),
        _ => Subject::Many(paths.len()),
    }
}

fn shown_name(path: &Path) -> String {
    into_text(path.file_name().unwrap_or_default())
}

/// The folder in an archive that `dest` is, if files can be added there, once the disk has told that the archive is no
/// folder with such a name.
pub(super) async fn archive_at(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, dest: &Path) -> Option<IntoArchive> {
    let named = this.read_with(cx, |this, _| Some((this.folder_in_archive(dest)?, this.source.clone())));
    let (into, source) = named.ok()??;
    let folders = source.folders_among(vec![into.archive.clone()]).await;
    folders.is_empty().then_some(into)
}

/// Adds `paths` to the folder `into` of an archive, each name that is taken there numbered. A move then deletes the
/// originals that the archive holds whole, which Undo brings back: what was added stays in the archive, which is written
/// anew. What was added is selected where a tab shows it ([`Explorer::show_added`]), and told of elsewhere.
///
/// Gives the originals that went. None when nothing was added, and why is told.
pub(super) async fn add_into(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    paths: Vec<PathBuf>,
    into: IntoArchive,
    kind: JobKind,
) -> Option<Vec<PathBuf>> {
    let on_device = this.update(cx, |_, cx| Explorer::device_notice(&paths, cx));
    if paths.is_empty() || on_device.unwrap_or(true) {
        return None;
    }
    let (what, name, began) = (subject(&paths), shown_name(&into.archive), Instant::now());
    let request = AddRequest {
        paths: paths.clone(),
        archive: into.archive.clone(),
        folder: into.folder.clone(),
        check: kind == JobKind::Move,
    };
    let doing = Doing::AddingTo {
        what: what.clone(),
        archive: name.clone(),
    };
    let failure = ArchiveFailure::AddTo {
        what: what.clone(),
        archive: name,
    };
    let work = move |source: &dyn Source, lane: &str, sink| source.add_to_archive(request, lane, sink);
    let packed = staging(this, cx, doing, Lane::Own, SkippedVerb::Added, failure, work).await;
    let packed = packed.ok()?;
    // Core names what it added as text.
    let items: Vec<PathBuf> = packed.items.iter().map(PathBuf::from).collect();
    let reading = this.update(cx, |this, cx| this.show_added(&into, items.clone(), began, cx));
    if let Ok(Some(reading)) = reading {
        reading.await;
    }
    let went = match kind {
        JobKind::Move => recycle_packed(this, cx, &paths, packed.whole, &into.archive).await,
        JobKind::Copy => Vec::new(),
    };
    this.update(cx, |this, cx| {
        let archive = into.archive;
        if went.is_empty() && !this.is_added_seen(&items, &archive) {
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Added { what, archive }));
        }
    })
    .ok();
    Some(went)
}

/// Deletes those of `asked` that `archive` holds `whole`, as a step of its own for Undo, and tells what went and what stays.
/// Gives the ones that went.
pub(super) async fn recycle_packed(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    asked: &[PathBuf],
    whole: Vec<PathBuf>,
    archive: &Path,
) -> Vec<PathBuf> {
    let held: HashSet<&Path> = whole.iter().map(PathBuf::as_path).collect();
    let stay = asked.iter().filter(|path| !held.contains(path.as_path()));
    let stay: Vec<PathBuf> = stay.cloned().collect();
    let (went, back) = recycle(this, cx, whole).await;
    this.update(cx, |this, cx| {
        if !went.is_empty() {
            let undo = back.map(|back| this.remember_undo(UndoWhat::Delete(went.len()), back, cx));
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Moved {
                what: subject(&went),
                archive: archive.to_path_buf(),
                undo,
            }));
        }
        if !stay.is_empty() {
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Stayed {
                what: subject(&stay),
                archive: archive.to_path_buf(),
            }));
        }
    })
    .ok();
    went
}

/// Moves `originals` to the Recycle Bin without asking. Each goes alone, as what Windows takes along may not be in the
/// archive (the folder of a saved web page). Windows asks itself where there is no Recycle Bin. What fails is told, and what
/// is too big for the Recycle Bin is asked about.
///
/// Gives those that went, and what brings them back: nothing when they went for good.
async fn recycle(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    originals: Vec<PathBuf>,
) -> (Vec<PathBuf>, Option<UndoAction>) {
    let count = originals.len();
    if count == 0 {
        return (Vec::new(), None);
    }
    let begun = this.update(cx, |this, cx| {
        let id = this.begin_busy(Working::Deleting(count), cx);
        (this.source.clone(), Prefs::read(cx).mover, id)
    });
    let Ok((source, mover, id)) = begun else {
        return (Vec::new(), None);
    };
    let op = FileOp::Delete {
        paths: originals.clone(),
        how: Deleting::ToRecycleBinAlone,
        confirm: Confirmation::Skip,
    };
    let (done, error) = match source.file_op(op.clone(), mover).await {
        Ok(done) => (done, None),
        Err(error) => (done_before(&error), Some(error)),
    };
    this.update(cx, |this, cx| {
        this.end_busy(id, cx);
        this.follow(&op, &done, cx);
        this.reload_recycle_bins(cx);
        Explorer::tell_marks_left(&done, cx);
    })
    .ok();
    if let Some(error) = error
        && let Err(error) = ask_too_big(this, cx, error, None, None)
    {
        notify_failed(this, cx, Failing::DeleteItems { count }, error);
    }
    let back = takes_back(&op, &done);
    let went = if done.completed {
        originals
    } else {
        done.went().into_iter().map(|(from, _)| from.to_path_buf()).collect()
    };
    (went, back)
}
