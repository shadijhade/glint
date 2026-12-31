//! Undo (Ctrl+Z) and Redo (Ctrl+Y): the last file operations, newest last, each with what takes it back, and those
//! taken back, each with what does it again.
//!
//! An operation that Ctrl+Z can take back (a copy, move, rename, deletion, new item, paste, Restore, a finished
//! copy-queue job) calls [`Explorer::remember_undo`] with what takes it back and says so with an
//! [`OpNotice`] that carries the step's [`UndoId`]: its Undo button calls [`Explorer::undo`] with it.
//!
//! What takes back an undo does the step again, so [`Explorer::undo`] keeps that for [`Explorer::redo`], and a redo
//! keeps what takes it back in the same way. A redo comes later, without the question or the dialog the step came from.
//! So it acts only on items that are as the undo left them, and puts one only into a folder that is still there, where
//! nothing has its name.

use super::errors::{FileOpError, UndoError};
use super::into_folder::{recycle_if_empty, ways_back};
use super::model::{Explorer, Prefs, mover};
use super::nav::same_item;
use super::ops::{ask_taken, ask_too_big, confirmation, done_before, may_recycle, takes_back};
use super::ops_state::{Left, UNDO_MOST, UndoStep};
use super::ops_types::{Confirmation, Deleting, FileOp, MoveItem, OpNotice, Performed, Taken, Working};
use super::source::Source;
use super::tags::{self, TagsChanged};
use super::types::ExplorerEvent;
use super::undo_types::{BatchPair, EarlierStep, UndoAction, UndoFut, UndoId, UndoRun, UndoRunner, UndoWhat};
use crate::state;
use glint_core::batch_rename::RenamePair;
use glint_core::fsx::Fingerprint;
use glint_core::host;
use glint_core::marks::apply::TakenBack;
use glint_core::shell::{self, Mover};
use glint_core::thumbs::folder_icon;
use glint_model::entries::child_path;
use glint_model::format::now_ms;
use glint_model::location::Moves;
use glint_model::marks::{Label, Marks, NotMarked, Outcome};
use glint_model::paths::{base_name, into_text, path_key};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Global, Task, WeakEntity};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::Arc;
use std::time::Instant;

/// glint-core, running the steps that are not Windows' file engine.
struct CoreRunner;

impl UndoRunner for CoreRunner {
    fn rename_batch(&self, pairs: Vec<BatchPair>) -> UndoFut<Result<(), UndoError>> {
        let pairs = pairs
            .into_iter()
            .map(|pair| RenamePair {
                from: pair.from,
                to: pair.to,
            })
            .collect();
        let call = host::async_runtime::spawn(glint_core::batch_rename::put_names_back(pairs));
        Box::pin(async move {
            call.await??;
            Ok(())
        })
    }

    fn remove_links(&self, paths: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>> {
        let call = host::async_runtime::spawn(glint_core::links::undo_links(paths));
        Box::pin(async move { Ok(call.await??) })
    }

    fn remove_folders(&self, folders: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>> {
        let call = host::async_runtime::spawn(glint_core::plugins::remove_made(folders));
        Box::pin(async move { Ok(call.await??) })
    }

    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<Vec<Outcome>, UndoError>> {
        let call = host::async_runtime::spawn(glint_core::marks::marks_put(items));
        Box::pin(async move { Ok(call.await??) })
    }

    fn take_back_icon(&self, change: folder_icon::Change) -> UndoFut<Result<folder_icon::Change, UndoError>> {
        let call = host::async_runtime::spawn_blocking(move || folder_icon::take_back(change));
        Box::pin(async move { Ok(call.await??) })
    }

    fn take_back_import(&self, journal: PathBuf) -> UndoFut<Result<TakenBack, UndoError>> {
        let call = host::async_runtime::spawn(glint_core::marks::import_take_back(journal));
        Box::pin(async move { Ok(call.await??) })
    }
}

/// Whether every item took its marks.
///
/// # Errors
///
/// The first of `refused`, the items that didn't, each with why.
fn all_marked<'a>(mut refused: impl Iterator<Item = (&'a str, &'a NotMarked)>) -> Result<(), UndoError> {
    match refused.next() {
        Some((path, why)) => Err(UndoError::Item {
            name: base_name(path).to_string(),
            reason: why.to_string(),
        }),
        None => Ok(()),
    }
}

/// Whether Ctrl+Z took back the whole of an import, as `taken` tells.
///
/// # Errors
///
/// The first item whose marks couldn't be put back, else the items left as they were because their marks may have
/// been set since.
fn import_undone(taken: &TakenBack) -> Result<(), UndoError> {
    all_marked(taken.refused())?;
    match taken.left.first() {
        Some(first) => Err(UndoError::SetSince {
            name: base_name(first).to_string(),
            items: taken.left.len(),
        }),
        None => Ok(()),
    }
}

/// How often a step may fail, with nothing done, until it is given up.
const TRIES: u8 = 3;

/// The runner a test installed (the app has none: it uses [`CoreRunner`]).
struct RunnerOverride(Arc<dyn UndoRunner>);

impl Global for RunnerOverride {}

/// Which way a step goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Taken back (Ctrl+Z).
    Back,
    /// Done again (Ctrl+Y).
    Again,
}

/// What a step came to, or one of its runs.
#[derive(Default)]
struct Ran {
    /// What takes back as much as was done, if anything does.
    back: Option<UndoAction>,
    /// Whether any of it was done.
    did: bool,
    /// Whether all of it was done.
    whole: bool,
    /// How many items stayed as they were.
    left: usize,
    /// Whether the person is asked how it goes on. The answer says how it ends, so nothing is told.
    asked: bool,
    /// Why some of it wasn't done, to be told.
    error: Option<UndoError>,
    /// The file operations, and what each did: the lists follow them once the step has ended ([`Explorer::follow`]).
    ops: Vec<(FileOp, Performed)>,
    /// What was renamed and moved, in the order it was done: tabs, pins and the rest go along ([`Explorer::take_along`]).
    moved: Vec<Moves>,
}

impl From<UndoError> for Ran {
    /// Nothing was done.
    fn from(error: UndoError) -> Self {
        Ran {
            error: Some(error),
            ..Ran::default()
        }
    }
}

/// What the runs of a step need.
struct Running {
    way: Way,
    explorer: WeakEntity<Explorer>,
    source: std::rc::Rc<dyn Source>,
    runner: Arc<dyn UndoRunner>,
    mover: Mover,
    /// Whether it is asked about before items go to the Recycle Bin.
    confirm: Confirmation,
}

impl Running {
    /// Does `runs`, one after the other. `left` is what the undo left where a redo acts ([`UndoStep::left`]).
    async fn step(&self, runs: Vec<UndoRun>, needs: &Needs, left: &[Left], cx: &mut AsyncApp) -> Ran {
        let (all, mut backs, mut ran) = (runs.len(), Vec::new(), Ran::default());
        ran.whole = match self.way {
            Way::Back => taken(&*self.source, needs).await.is_none(),
            Way::Again => match as_left(&*self.source, needs, left).await {
                Ok(()) => true,
                Err(error) => return error.into(),
            },
        };
        for run in runs {
            // What was to make room may have stayed, and Windows makes two folders of one name one.
            if self.way == Way::Again
                && !ran.whole
                && let UndoRun::File(FileOp::MoveBack { items }) = &run
                && let Some(name) = taken(&*self.source, &Needs::of(slice::from_ref(&run))).await
            {
                ran.left = ran.left.max(items.len());
                ran.error = ran.error.or(Some(UndoError::PlaceTaken { name }));
                break;
            }
            let one = self.run(run, cx).await;
            ran.moved.extend(one.back.iter().flat_map(UndoAction::moved));
            backs.extend(one.back);
            ran.did |= one.did;
            ran.whole &= one.whole;
            // They are about the same items.
            ran.left = ran.left.max(one.left);
            ran.asked |= one.asked;
            ran.error = ran.error.or(one.error);
            ran.ops.extend(one.ops);
            // It stops where nothing was done. Else the rest has to follow: what an undo recycled made room for what
            // comes back.
            if !(one.did || one.asked) {
                break;
            }
        }
        // Half an undo done again would be a surprise, and what was moved where something was can't be told from it any
        // more. Of a redo, any part that was done can be taken back.
        if self.way == Way::Back && !(ran.whole && backs.len() == all) {
            backs.clear();
        }
        // In the order they ran: a sequence runs its last action first.
        ran.back = match backs.len() {
            0 | 1 => backs.pop(),
            _ => Some(UndoAction::Sequence(backs)),
        };
        ran
    }

    /// Whether the step that came to `ran` can be tried again: none of it was done, and the items it `needs` are all
    /// there. A file in use is let go of some time, and one that is gone stays gone.
    async fn can_try_again(&self, ran: &Ran, needs: &Needs) -> bool {
        if ran.did || ran.asked {
            return false;
        }
        match &ran.error {
            // The person cancelled it.
            None => return true,
            // It stays another one than the undo left.
            Some(UndoError::Changed { .. }) => return false,
            Some(_) => {}
        }
        let recycled = needs.recycled.iter().map(|item| &item.path);
        let items: Vec<PathBuf> = needs.items.iter().chain(recycled).cloned().collect();
        !items.is_empty() && self.source.missing(items).await.is_empty()
    }

    async fn run(&self, run: UndoRun, cx: &mut AsyncApp) -> Ran {
        let mut ops = Vec::new();
        let done = match run {
            UndoRun::File(op) => return self.file(op, cx).await,
            UndoRun::RecycleIfEmpty(folder) => {
                let recycled = recycle_if_empty(&*self.source, self.mover, &folder).await;
                let back = |recycled: Option<(FileOp, Performed)>| {
                    let from = recycled.as_ref().map(|(_, done)| ways_back(done)).unwrap_or_default();
                    ops.extend(recycled);
                    Some(UndoAction::BringBack { folder, from })
                };
                recycled.map(back).map_err(UndoError::from)
            }
            UndoRun::BringBack { folder, from } => {
                if !from.is_empty() {
                    let (items, taken) = (from, Taken::Ask);
                    let op = FileOp::Restore { items, taken };
                    // What goes into it next makes it again where this can't.
                    let restored = self.source.file_op(op.clone(), self.mover).await.ok();
                    ops.extend(restored.map(|done| (op, done)));
                }
                Ok(Some(UndoAction::RecycleIfEmpty(folder)))
            }
            UndoRun::RenameBatch(pairs) => {
                let swapped = |pair: &BatchPair| BatchPair {
                    from: pair.to.clone(),
                    to: pair.from.clone(),
                };
                let back = UndoAction::RenameBatch(pairs.iter().map(swapped).collect());
                self.runner.rename_batch(pairs).await.map(|()| Some(back))
            }
            // Nothing says any more what a link led to.
            UndoRun::RemoveLinks(paths) => self.runner.remove_links(paths).await.map(|()| None),
            // No action makes them again.
            UndoRun::RemoveFolders(folders) => self.runner.remove_folders(folders).await.map(|()| None),
            UndoRun::Marks(items) => {
                let paths: Vec<String> = items.iter().map(|(path, _)| path.clone()).collect();
                let put = self.runner.put_marks(items).await;
                // What shows marks reads them again, whatever went back: a write that failed may have
                // changed some of an item's marks (`NotMarked::Partly`).
                cx.update(|cx| marks_changed(cx, paths));
                return put.map_or_else(Ran::from, marks_back);
            }
            UndoRun::FolderIcon(change) => {
                let taken_back = self.runner.take_back_icon(change).await;
                self.explorer
                    .update(cx, |explorer, cx| explorer.show_icons_anew(cx))
                    .ok();
                taken_back.map(|again| Some(UndoAction::FolderIcon(again)))
            }
            UndoRun::Import(journal) => self.runner.take_back_import(journal).await.and_then(|taken| {
                // As for `Marks`: every item it wrote to, whether or not its marks went back.
                let paths = taken.touched().map(str::to_string).collect();
                cx.update(|cx| marks_changed(cx, paths));
                import_undone(&taken).map(|()| None)
            }),
            // Settings are the interface's: no file, no runner.
            UndoRun::Labels { before, made } => {
                match (
                    self.explorer.update(cx, |_, cx| put_labels_back(cx, &before, &made)),
                    self.way,
                ) {
                    (Ok(true), _) => Ok(Some(UndoAction::Labels {
                        before: made,
                        made: before,
                    })),
                    (Ok(false), Way::Back) => Ok(None),
                    (Ok(false), Way::Again) => Err(UndoError::Changed {
                        name: crate::t!("Labels").to_string(),
                    }),
                    (Err(_), _) => Err(UndoError::WindowClosed),
                }
            }
        };
        match done {
            Ok(back) => Ran {
                back,
                did: true,
                whole: true,
                ops,
                ..Ran::default()
            },
            Err(error) => error.into(),
        }
    }

    /// [`Running::run`] for one through Windows' file engine.
    async fn file(&self, mut op: FileOp, cx: &mut AsyncApp) -> Ran {
        if let FileOp::Delete { confirm, .. } = &mut op {
            *confirm = self.confirm;
        }
        if !may_recycle(&self.explorer, cx, &mut op).await {
            return Ran::default();
        }
        let (done, error) = match self.source.file_op(op.clone(), self.mover).await {
            Ok(done) => (done, None),
            Err(error) => (done_before(&error), Some(error)),
        };
        let way = self.way;
        let came_to = async move {
            let mut ran = came_to(way, &op, &done);
            ran.ops.push((op, done));
            ran
        };
        let mut ran = cx.background_spawn(came_to).await;
        let Some(error) = error else {
            return ran;
        };
        if way == Way::Again {
            ran.error = Some(not_redone(error));
            return ran;
        }
        // Taking back a copy recycles it, and it may be too big for that. What comes back from the Recycle Bin may
        // find its name taken.
        match ask_too_big(&self.explorer, cx, error, None, None) {
            // The question is only about what is too big: the others are told of.
            Ok(()) => ran.asked = !ran.did,
            Err(error) => match ask_taken(&self.explorer, cx, error) {
                Ok(()) => ran.asked = true,
                Err(error) => ran.error = Some(error.into()),
            },
        }
        ran
    }

    /// Where the items are now that the step which came to `ran` moved, renamed, recycled or marked. Beside them, those
    /// that it put in the folder on screen, to be selected there.
    async fn placed(&self, ran: &Ran, cx: &mut AsyncApp) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let Some(back) = ran.back.clone() else {
            return (Vec::new(), Vec::new());
        };
        let on_screen = |explorer: &Explorer, _: &App| explorer.active_tab().map(|tab| tab.location.to_path_buf());
        let on_screen = self.explorer.read_with(cx, on_screen).ok().flatten();
        let parts = async move {
            let runs = back.runs();
            let items = Needs::of(&runs).items;
            // An item whose marks or icon changed is where it was.
            let went = !runs
                .iter()
                .any(|run| matches!(run, UndoRun::Marks(_) | UndoRun::FolderIcon(_)));
            let is_here = |item: &&PathBuf| {
                let folder = on_screen.as_deref().zip(item.parent());
                went && folder.is_some_and(|(shown, folder)| same_item(shown, folder))
            };
            let here = items.iter().filter(is_here).cloned().collect();
            (items, here)
        };
        cx.background_spawn(parts).await
    }

    /// `paths`, each with what is there now.
    async fn look_at(&self, paths: Vec<PathBuf>) -> Vec<Left> {
        let now = self.source.fingerprints(paths.clone()).await;
        paths.into_iter().zip(now).collect()
    }

    /// Looks again at the folders that a redo `placed`, and at those in them, for the steps that wait to be done again.
    /// Windows makes a folder anew on another drive, and they would take it for another one.
    async fn look_again(&self, placed: Vec<PathBuf>, cx: &mut AsyncApp) {
        let waiting = self.explorer.read_with(cx, |explorer, _| {
            let left = explorer.ops.redo.iter().flat_map(|step| &step.left);
            let folders = left.filter(|(_, was)| matches!(was, Some(Fingerprint::Folder { .. })));
            folders.map(|(path, _)| path.clone()).collect::<Vec<PathBuf>>()
        });
        let moved = cx.background_spawn(async move {
            let placed: HashSet<String> = placed.iter().map(|path| key(path)).collect();
            let within = |path: &PathBuf| path.ancestors().any(|above| placed.contains(&key(above)));
            waiting.unwrap_or_default().into_iter().filter(within).collect()
        });
        let now: HashMap<PathBuf, Option<Fingerprint>> = self.look_at(moved.await).await.into_iter().collect();
        self.explorer
            .update(cx, |explorer, _| {
                for (path, left) in explorer.ops.redo.iter_mut().flat_map(|step| &mut step.left) {
                    if let Some(now) = now.get(path) {
                        *left = *now;
                    }
                }
            })
            .ok();
    }
}

/// What a file operation of a step came to, as `done` tells.
fn came_to(way: Way, op: &FileOp, done: &Performed) -> Ran {
    let went: HashSet<&Path> = done.went().into_iter().map(|(from, _)| from).collect();
    // Nothing is told of an item in a folder that went. Of a saved web page and its folder Windows tells twice, the
    // second time that they went nowhere.
    let moved = |item: &Path| item.ancestors().any(|path| went.contains(path));
    let stayed = op.asked().into_iter().filter(|item| !moved(item)).count();
    Ran {
        back: takes_back(op, done),
        did: done.completed || !went.is_empty(),
        whole: done.completed && stayed == 0,
        // A copy that could only be deleted for good, on a drive without a Recycle Bin, is taken back all the same.
        left: if way == Way::Back && done.completed { 0 } else { stayed },
        ..Ran::default()
    }
}

/// Why a redo left an item. It asks nothing: nobody who presses Ctrl+Y waits for a question.
fn not_redone(error: FileOpError) -> UndoError {
    let too_big = match &error {
        FileOpError::Shell(why) => why.too_big().and_then(<[PathBuf]>::first),
        _ => None,
    };
    match too_big {
        // The words for it don't say which.
        Some(item) => UndoError::Item {
            name: name_of(item),
            reason: error.to_string(),
        },
        None => error.into(),
    }
}

/// What `path` is known by: the same for each way to write it.
fn key(path: &Path) -> String {
    path_key(&into_text(path))
}

/// The paths that some steps have to do with.
#[derive(Default)]
struct Touched {
    paths: HashSet<String>,
    /// Those and the folders that they are in.
    with_folders: HashSet<String>,
}

impl Touched {
    fn add(&mut self, path: &Path) {
        self.paths.insert(key(path));
        for above in path.ancestors() {
            if !self.with_folders.insert(key(above)) {
                break;
            }
        }
    }

    /// Whether the steps have to do with `path`, with something in it or with a folder it is in.
    fn has(&self, path: &Path) -> bool {
        self.with_folders.contains(&key(path)) || path.ancestors().any(|above| self.paths.contains(&key(above)))
    }
}

/// What the runs of an action find, and where they put it.
#[derive(Default)]
struct Needs {
    /// The items that they move, rename, recycle or mark.
    items: Vec<PathBuf>,
    /// The items that they bring back from the Recycle Bin. No other item ever has the path of one there.
    recycled: Vec<MoveItem>,
    /// Where they put items, but for the places that `items` leave before.
    places: Vec<PathBuf>,
    /// The folders they put them in, but for those that they bring back first.
    folders: BTreeSet<PathBuf>,
}

impl Needs {
    fn of(runs: &[UndoRun]) -> Needs {
        let (mut needs, mut made, mut left) = (Needs::default(), HashSet::new(), HashSet::new());
        for run in runs {
            let (items, places) = (needs.items.len(), needs.places.len());
            match run {
                UndoRun::RecycleIfEmpty(folder) => needs.items.push(folder.clone()),
                UndoRun::BringBack { folder, from } => {
                    needs.put(from);
                    made.insert(key(folder));
                }
                UndoRun::File(FileOp::Delete { paths, .. }) => needs.items.extend_from_slice(paths),
                UndoRun::File(FileOp::MoveBack { items }) => {
                    needs.put(items);
                    needs.items.extend(items.iter().map(|item| item.path.clone()));
                }
                UndoRun::File(FileOp::Restore { items, .. }) => {
                    needs.put(items);
                    needs.recycled.extend_from_slice(items);
                }
                UndoRun::File(FileOp::Rename { path, name }) => {
                    needs.places.push(path.with_file_name(name));
                    needs.items.push(path.clone());
                }
                // A batch renames all of its items or none, and looks at where they go itself.
                UndoRun::RenameBatch(pairs) => needs.items.extend(pairs.iter().map(|pair| PathBuf::from(&pair.from))),
                UndoRun::Marks(items) => needs.items.extend(items.iter().map(|(path, _)| PathBuf::from(path))),
                UndoRun::FolderIcon(change) => needs.items.push(change.folder().to_path_buf()),
                _ => {}
            }
            // One whose name changes only its case has its place itself, and a sequence recycles what stands where the
            // next item goes. What only a later run takes away is in the way.
            left.extend(needs.items[items..].iter().map(|item| key(item)));
            for place in needs.places.split_off(places) {
                let at = key(&place);
                if !left.contains(&at) {
                    needs.places.push(place);
                }
                // A folder can come along with the others, before what goes into it.
                made.insert(at);
            }
        }
        needs
            .folders
            .retain(|folder| !folder.ancestors().any(|above| made.contains(&key(above))));
        needs
    }

    /// Adds where `items` go.
    fn put(&mut self, items: &[MoveItem]) {
        for item in items {
            self.places.push(child_path(&item.folder, &item.name));
            self.folders.insert(item.folder.clone());
        }
    }
}

/// Whether a redo finds what it `needs` as the undo `left` it.
///
/// # Errors
///
/// The first item that was changed since, or whose name another one has now. Else the first that isn't in the Recycle Bin
/// any more, then the first item, or folder that one goes to, that isn't there any more or can't be reached, and else what
/// stands where an item goes.
async fn as_left(source: &dyn Source, needs: &Needs, left: &[Left]) -> Result<(), UndoError> {
    let now = source
        .fingerprints(left.iter().map(|(path, _)| path.clone()).collect())
        .await;
    let mut there = Vec::new();
    for ((path, was), now) in left.iter().zip(now) {
        match now {
            // Windows never knew of a file in an archive, which has marks all the same.
            now if now == *was => {}
            None => there.push(path.clone()),
            Some(_) => return Err(UndoError::Changed { name: name_of(path) }),
        }
    }
    let recycled = needs.recycled.iter().map(|item| item.path.clone()).collect();
    let in_bin = source.fingerprints(recycled).await;
    if let Some((item, _)) = needs.recycled.iter().zip(in_bin).find(|(_, there)| there.is_none()) {
        return Err(UndoError::NotInBin {
            name: into_text(&item.name),
        });
    }
    there.extend(needs.folders.iter().cloned());
    // Not all that runs would say so: a restore makes the folder again, and Glint keeps the marks of an item that is gone.
    let refused = |path: &Path, reason: String| {
        let name = name_of(path);
        Err(UndoError::Item { name, reason })
    };
    if let Some(gone) = source.missing(there.clone()).await.first() {
        return refused(gone, shell::Error::NotFound.to_string());
    }
    if let Some(away) = there.first().cloned()
        && !source.all_exist(there).await
    {
        // For translators: why something couldn't be undone: "“report.docx”: It can't be reached just now." It is on a
        // drive that was taken out, or in a network folder that doesn't answer. Undo can be tried again.
        return refused(&away, crate::t!("It can't be reached just now.").to_string());
    }
    match taken(source, needs).await {
        Some(name) => Err(UndoError::PlaceTaken { name }),
        None => Ok(()),
    }
}

/// The name of what stands in one of the places of `needs`, if anything does.
async fn taken(source: &dyn Source, needs: &Needs) -> Option<String> {
    let there = source.fingerprints(needs.places.clone()).await;
    let mut places = needs.places.iter().zip(there);
    places
        .find(|(_, there)| there.is_some())
        .map(|(place, _)| name_of(place))
}

/// The name of the item at `path`, to say.
fn name_of(path: &Path) -> String {
    base_name(&into_text(path)).to_owned()
}

/// [`Running::run`] for marks: `outcomes` are what became of each item's.
fn marks_back(outcomes: Vec<Outcome>) -> Ran {
    let refused: Vec<(&str, &NotMarked)> = outcomes
        .iter()
        .filter_map(|o| Some((o.path.as_str(), o.after.as_ref().err()?)))
        .collect();
    let (left, error) = (refused.len(), all_marked(refused.into_iter()).err());
    let marked = outcomes.into_iter().filter(|o| o.after.is_ok());
    let before: Vec<(String, Marks)> = marked.map(|o| (o.path, o.before)).collect();
    Ran {
        did: left == 0 || !before.is_empty(),
        whole: left == 0,
        left,
        back: (!before.is_empty()).then_some(UndoAction::Marks(before)),
        error,
        ..Ran::default()
    }
}

impl Explorer {
    /// Sets where the steps that are not Windows' file engine (a batch rename, for example) are
    /// taken back. Tests pass a fake; the app never calls this.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_undo_runner(cx: &mut App, runner: Arc<dyn UndoRunner>) {
        cx.set_global(RunnerOverride(runner));
    }

    /// Keeps how to take back what the person just did, and what it was, for Ctrl+Z (the newest 50 steps). What Ctrl+Z
    /// took back before it can't be done again any more: it would come after this.
    pub fn remember_undo(&mut self, what: UndoWhat, action: UndoAction, cx: &mut Context<Self>) -> UndoId {
        for moves in action.moved() {
            self.take_along(&moves, cx);
        }
        self.push_undo(what, action, cx)
    }

    /// [`Explorer::remember_undo`] for what was moved in a way that `action` doesn't tell.
    pub(super) fn push_undo(&mut self, what: UndoWhat, action: UndoAction, cx: &mut Context<Self>) -> UndoId {
        self.ops.undo_seq += 1;
        let id = UndoId(self.ops.undo_seq);
        self.ops.redo.clear();
        let step = UndoStep {
            id,
            what,
            at: now_ms(),
            action,
            left: Vec::new(),
            failed: 0,
        };
        self.keep_undo(step, cx);
        id
    }

    /// Puts `step` where Ctrl+Z takes it back next.
    fn keep_undo(&mut self, step: UndoStep, cx: &mut Context<Self>) {
        self.ops.undo.push(step);
        if self.ops.undo.len() > UNDO_MOST {
            self.ops.undo.remove(0);
        }
        cx.emit(ExplorerEvent::UndoChanged);
    }

    /// What Ctrl+Z would take back now, if anything: its id and what it was.
    #[must_use]
    pub fn next_undo(&self) -> Option<(UndoId, &UndoWhat)> {
        self.ops.undo.last().map(|s| (s.id, &s.what))
    }

    /// The steps before the one that Ctrl+Z takes back next that can be taken back by themselves, as no later one has to do
    /// with the same items: the newest ten, the newest first.
    #[must_use]
    pub fn earlier_steps(&self) -> Vec<EarlierStep> {
        const MOST: usize = 10;
        // The window waits for it, and a step can have thousands.
        const MOST_ITEMS: usize = 1_000;
        let (mut later, mut found, mut items) = (Touched::default(), Vec::new(), 0);
        for (nth, step) in self.ops.undo.iter().rev().enumerate() {
            items += step.action.items();
            if items > MOST_ITEMS || found.len() == MOST {
                break;
            }
            let paths = step.action.paths();
            if nth > 0 && !paths.iter().any(|path| later.has(path)) {
                found.push(EarlierStep {
                    id: step.id,
                    what: step.what.clone(),
                    at: step.at,
                    first: paths.first().map(|path| name_of(path)),
                });
            }
            for path in &paths {
                later.add(path);
            }
        }
        found
    }

    /// The newest step after `since` that takes back a change of one item (its deletion, its marks), and where that item
    /// is then.
    #[must_use]
    pub fn last_change_of_one(&self, since: Option<UndoId>) -> Option<(UndoId, PathBuf)> {
        let steps = self.ops.undo.iter().rev();
        steps
            .take_while(|step| Some(step.id) > since)
            .find_map(|step| Some((step.id, step.action.brings_back()?)))
    }

    /// What Ctrl+Y would do again now, if anything.
    #[must_use]
    pub fn next_redo(&self) -> Option<&UndoWhat> {
        self.ops.redo.last().map(|s| &s.what)
    }

    /// Whether `step` is still there to take back (a dialog that offers "Undo last batch" asks, as Ctrl+Z
    /// may have used the step up).
    #[must_use]
    pub fn has_undo(&self, step: UndoId) -> bool {
        self.ops.undo.iter().any(|s| s.id == step)
    }

    /// The step that takes back the import whose journal is at `journal`, while it is there to take back.
    #[must_use]
    pub fn import_undo(&self, journal: &Path) -> Option<UndoId> {
        self.ops
            .undo
            .iter()
            .find(|s| s.action.takes_back_import(journal))
            .map(|s| s.id)
    }

    /// Drops `step` without taking it back, as what it would take back was taken back another way (Settings' take
    /// back of the last import), and with it what Ctrl+Y would do again: that is a change of the person's too. Whether
    /// it was there.
    pub fn forget_undo(&mut self, step: UndoId, cx: &mut Context<Self>) -> bool {
        let before = self.ops.undo.len();
        self.ops.undo.retain(|s| s.id != step);
        let dropped = self.ops.undo.len() < before;
        if dropped {
            self.ops.undo_seq += 1;
            self.ops.redo.clear();
            cx.emit(ExplorerEvent::UndoChanged);
        }
        dropped
    }

    /// Takes back the last copy, move, rename, deletion or new item (Ctrl+Z), or `step` if it is still there to
    /// undo (`undo`). Says `NothingToUndo` when there is none. The folder on screen and the Recycle Bin are read
    /// again afterwards, as most undos recycle.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn undo(&mut self, step: Option<UndoId>, cx: &mut Context<Self>) -> Task<()> {
        self.in_turn(Way::Back, step, cx)
    }

    /// Does again what Ctrl+Z took back last (Ctrl+Y): the step is there to undo then, under its own id. Says
    /// `NothingToRedo` when there is none, and why when it no longer fits. What was deleted goes to the Recycle Bin
    /// again, with Windows' question where Settings say so.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn redo(&mut self, cx: &mut Context<Self>) -> Task<()> {
        self.in_turn(Way::Again, None, cx)
    }

    /// The steps that go this `way`, the next one last.
    fn steps(&mut self, way: Way) -> &mut Vec<UndoStep> {
        match way {
            Way::Back => &mut self.ops.undo,
            Way::Again => &mut self.ops.redo,
        }
    }

    /// Takes `step`, or the next one `way`, once those pressed before it are over: each starts from what the one before
    /// left. It is work in progress from now on, so that an update waits for it too.
    fn in_turn(&mut self, way: Way, step: Option<UndoId>, cx: &mut Context<Self>) -> Task<()> {
        let (turn, over) = async_channel::bounded(1);
        // What the person does while this waits is not what they wanted taken back.
        let newest = UndoId(self.ops.undo_seq);
        let wanted = move |s: &UndoStep| step.map_or(s.id <= newest, |step| s.id == step);
        let working = match way {
            Way::Back => Working::Undoing(None),
            Way::Again => Working::Redoing,
        };
        let busy = self.begin_busy(working, cx);
        match self.ops.undo_turn.replace(over) {
            Some(before) if !before.is_closed() => cx.spawn(async move |this, cx| {
                // Nothing is sent: it closes.
                before.recv().await.ok();
                if let Ok(taking) = this.update(cx, |this, cx| this.take_step(way, wanted, busy, turn, cx)) {
                    taking.await;
                }
            }),
            _ => self.take_step(way, wanted, busy, turn, cx),
        }
    }

    /// Takes the last step that is `wanted`, when its turn has come. The turn is over once `turn` is dropped, and the
    /// work `busy` with it.
    fn take_step(
        &mut self,
        way: Way,
        wanted: impl Fn(&UndoStep) -> bool,
        busy: u64,
        turn: async_channel::Sender<()>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Some(at) = self.steps(way).iter().rposition(wanted) else {
            self.end_busy(busy, cx);
            cx.emit(ExplorerEvent::Operation(match way {
                Way::Back => OpNotice::NothingToUndo,
                Way::Again => OpNotice::NothingToRedo,
            }));
            return Task::ready(());
        };
        let step = self.steps(way).remove(at);
        cx.emit(ExplorerEvent::UndoChanged);
        // What offered it (a toast with Undo) has done its job.
        cx.emit(ExplorerEvent::Operation(OpNotice::DismissUndo));
        if let (Way::Back, Some(work)) = (way, self.ops.busy.get_mut(&busy)) {
            work.what = Some(Working::Undoing(Some(step.what.clone())));
        }
        // Renamed items may be in folders that are not on screen as the active tab: each is read again.
        let folders = step.action.renamed_folders();
        let (newest, began) = (self.ops.undo_seq, Instant::now());
        let running = Running {
            way,
            explorer: cx.weak_entity(),
            source: self.source.clone(),
            runner: match cx.try_global::<RunnerOverride>() {
                Some(over) => over.0.clone(),
                None => Arc::new(CoreRunner),
            },
            mover: Prefs::one(cx, mover),
            confirm: match (way, &step.what) {
                (Way::Again, UndoWhat::Delete(_)) => confirmation(Deleting::ToRecycleBin, cx),
                _ => Confirmation::Skip,
            },
        };
        cx.spawn(async move |this, cx| {
            let _turn = turn;
            // It may have thousands of items, and the window doesn't wait for them.
            let parts = async move {
                let runs = step.action.runs();
                (Needs::of(&runs), runs, step)
            };
            let (needs, runs, step) = cx.background_spawn(parts).await;
            let mut ran = running.step(runs, &needs, &step.left, cx).await;
            let again = running.can_try_again(&ran, &needs).await;
            let (placed, here) = running.placed(&ran, cx).await;
            let left = match way {
                Way::Back => running.look_at(placed).await,
                Way::Again => {
                    running.look_again(placed, cx).await;
                    Vec::new()
                }
            };
            this.update(cx, |this, cx| {
                this.end_busy(busy, cx);
                for moves in &ran.moved {
                    this.take_along(moves, cx);
                }
                if ran.did
                    && let Some(back) = this.ops.merged.remove(&step.id)
                {
                    this.take_along(&back, cx);
                }
                for (op, done) in std::mem::take(&mut ran.ops) {
                    this.follow(&op, &done, cx);
                    Self::tell_marks_left(&done, cx);
                }
                let changed = this.ops.undo_seq != newest;
                if again && !changed {
                    this.put_back(way, at, step, ran.error, cx);
                } else if ran.did || ran.asked || ran.error.is_some() {
                    match way {
                        Way::Back => {
                            if changed {
                                // It would come after what the person did meanwhile.
                                ran.back = None;
                            }
                            this.undone(step, ran, left, cx);
                        }
                        Way::Again => this.redone(step, ran, cx),
                    }
                }
                this.show_placed(here, began, cx);
                for folder in &folders {
                    this.reload_folder(folder, cx);
                }
                // Undoing a deletion or a restore changes what's in the Recycle Bin, as most undos do (they recycle).
                this.reload_recycle_bins(cx);
            })
            .ok();
        })
    }

    /// Reads the folder on screen again and selects `placed` in it, which an undo or a redo that `began` then put there.
    /// With none, or on the way to another folder, it is only read again.
    fn show_placed(&mut self, placed: Vec<PathBuf>, began: Instant, cx: &mut Context<Self>) {
        let folder = placed.first().and_then(|item| item.parent());
        let tab = self.active_tab().filter(|tab| !tab.loading);
        let tab = tab.filter(|tab| folder.is_some_and(|folder| self.shows(tab.id, folder)));
        match tab.map(|tab| (tab.id, tab.location.clone())) {
            Some((tab, shown)) => self.show_in(tab, shown, Some(placed), began, cx).detach(),
            None => self.reload(None, cx).detach(),
        }
    }

    /// Puts `step` back in its place, the one before `at`: nothing of it was done, and the next press is for it again. The
    /// person cancelled it, or it failed with `error`. One that keeps failing is given up, or none before it could be
    /// reached any more.
    fn put_back(&mut self, way: Way, at: usize, mut step: UndoStep, error: Option<UndoError>, cx: &mut Context<Self>) {
        step.failed += u8::from(error.is_some());
        let again = step.failed < TRIES;
        if let Some(message) = error.map(|error| error.to_string()) {
            cx.emit(ExplorerEvent::Operation(match way {
                Way::Back => OpNotice::UndoFailed {
                    what: step.what.clone(),
                    message,
                    again: again.then_some(step.id),
                },
                Way::Again => OpNotice::RedoFailed { message },
            }));
        }
        if again {
            self.steps(way).insert(at, step);
            cx.emit(ExplorerEvent::UndoChanged);
        }
    }

    /// Says how the undo of `step` ended, and keeps what does the step again. `left` is how it left the items.
    fn undone(&mut self, step: UndoStep, ran: Ran, left: Vec<Left>, cx: &mut Context<Self>) {
        let UndoStep { id, what, at, .. } = step;
        if let Some(action) = ran.back {
            let (what, failed) = (what.clone(), 0);
            self.ops.redo.push(UndoStep {
                id,
                what,
                at,
                action,
                left,
                failed,
            });
        }
        let told = match ran.error {
            // The notices carry words: an error becomes them here, where it is told.
            Some(error) => OpNotice::UndoFailed {
                what,
                message: error.to_string(),
                again: None,
            },
            None if ran.asked => return,
            None => OpNotice::Undid {
                what: what.without(ran.left),
            },
        };
        cx.emit(ExplorerEvent::Operation(told));
    }

    /// Says how the redo of `step` ended, and keeps what takes back as much of it as was done.
    fn redone(&mut self, step: UndoStep, ran: Ran, cx: &mut Context<Self>) {
        if let Some(action) = ran.back {
            let (undo, what) = (step.id, step.what.without(ran.left));
            let step = UndoStep {
                id: undo,
                what: what.clone(),
                at: now_ms(),
                action,
                left: Vec::new(),
                failed: 0,
            };
            self.keep_undo(step, cx);
            cx.emit(ExplorerEvent::Operation(OpNotice::Redid { what, undo }));
        }
        if let Some(error) = ran.error {
            cx.emit(ExplorerEvent::Operation(OpNotice::RedoFailed {
                message: error.to_string(),
            }));
        }
    }
}

/// Tells what shows marks to read those of `paths` again.
fn marks_changed(cx: &mut App, paths: Vec<String>) {
    if let Some(hub) = tags::try_hub(cx) {
        hub.update(cx, |_, cx| cx.emit(TagsChanged { paths }));
    }
}

/// Settings' labels become `before` when they are still `made` (what an import left them as): one the person
/// changed since is theirs, and stays. Whether they were put back. Undo of an import and Settings' take back both say
/// nothing more than their own words either way.
pub fn put_labels_back(cx: &mut App, before: &[Label], made: &[Label]) -> bool {
    let same = state::settings(cx).labels == made;
    if same {
        state::update(cx, |settings| settings.labels = before.to_vec());
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::*;
    use crate::explorer::ops_types::{Ask, BusyEvent, CopyingInto, ItemResult};
    use crate::explorer::types::{NavOptions, Notice};
    use crate::explorer::undo_types::FakeUndoRunner;
    use crate::{state, testing};
    use glint_core::batch_rename;
    use glint_model::entries::FileEntry;
    use glint_model::location::Location;
    use gpui_kit::TestAppContext;
    use std::time::Duration;

    fn item(name: &str) -> MoveItem {
        MoveItem {
            path: format!("C:\\bin\\{name}").into(),
            folder: "C:\\a".into(),
            name: name.into(),
        }
    }

    fn sequence() -> UndoAction {
        UndoAction::Sequence(vec![
            UndoAction::Restore(vec![item("old.txt")]),
            UndoAction::Recycle(vec!["C:\\a\\new.txt".into()]),
        ])
    }

    #[test]
    fn a_sequence_runs_its_last_recorded_action_first() {
        let ops = sequence().ops();
        assert_eq!(
            ops,
            [
                FileOp::Delete {
                    paths: vec!["C:\\a\\new.txt".into()],
                    how: Deleting::ToRecycleBin,
                    confirm: Confirmation::Skip
                },
                FileOp::Restore {
                    items: vec![item("old.txt")],
                    taken: Taken::Ask
                },
            ]
        );
        // Nested sequences flatten in the same order; a single action is one op.
        let nested = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["x".into()]), sequence()]);
        assert_eq!(nested.ops().len(), 3);
        assert_eq!(
            nested.ops()[2],
            FileOp::Delete {
                paths: vec!["x".into()],
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip
            }
        );
        assert_eq!(UndoAction::Recycle(vec![]).ops().len(), 1);
    }

    #[gpui_kit::test]
    fn one_undo_takes_back_a_whole_sequence_as_one_step(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "bin")]);
        disk.folder("C:\\a", vec![file("C:\\a", "new.txt", 1, 1)]);
        disk.folder("C:\\bin", vec![file("C:\\bin", "old.txt", 1, 1)]);
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ConvertToUtf8(1), sequence(), cx));
        cx.run_until_parked();
        let ((got, what), steps) = explorer.read_with(cx, |e, _| {
            (
                e.next_undo().map(|(i, what)| (i, what.clone())).unwrap(),
                e.ops.undo.len(),
            )
        });
        assert_eq!((got, what, steps), (id, UndoWhat::ConvertToUtf8(1), 1));

        let task = explorer.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        let ran = disk.ops();
        assert_eq!(ran.len(), 2);
        assert!(matches!(ran[0], FileOp::Delete { .. }));
        assert!(matches!(ran[1], FileOp::Restore { .. }));
        // The made file is gone and the replaced one is back.
        assert!(!disk.exists("C:\\a\\new.txt"));
        assert!(disk.exists("C:\\a\\old.txt"));
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none()));
    }

    #[gpui_kit::test]
    fn the_last_change_of_one_item_is_found_among_the_steps_since(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, _runner) = explorer_in_a(cx);
        explorer.update(cx, |e, cx| {
            assert_eq!(e.last_change_of_one(None), None);
            let deleted = e.remember_undo(UndoWhat::Delete(1), UndoAction::Restore(vec![item("old.txt")]), cx);
            // None of these is about one item that was there before.
            let made = |names: &[&str]| UndoAction::Recycle(names.iter().map(PathBuf::from).collect());
            let two_back = UndoAction::Restore(vec![item("1.txt"), item("2.txt")]);
            let one_replaced_of_two = UndoAction::Sequence(vec![
                UndoAction::Restore(vec![item("1.txt")]),
                made(&["C:\\a\\1.txt", "C:\\a\\2.txt"]),
            ]);
            e.remember_undo(UndoWhat::Delete(2), two_back, cx);
            e.remember_undo(UndoWhat::Copy(1), made(&["C:\\a\\copy.txt"]), cx);
            e.remember_undo(UndoWhat::Restore(2), one_replaced_of_two, cx);
            assert_eq!(e.last_change_of_one(None), Some((deleted, "C:\\a\\old.txt".into())));
            assert_eq!(e.last_change_of_one(Some(deleted)), None);
            let converted = e.remember_undo(UndoWhat::ConvertToUtf8(1), sequence(), cx);
            assert_eq!(
                e.last_change_of_one(Some(deleted)),
                Some((converted, "C:\\a\\old.txt".into()))
            );
            let marks = UndoAction::Marks(vec![("C:\\a\\1.txt".into(), Marks::default())]);
            let labeled = e.remember_undo(UndoWhat::Label(1), marks, cx);
            assert_eq!(e.last_change_of_one(None), Some((labeled, "C:\\a\\1.txt".into())));
        });
    }

    #[gpui_kit::test]
    fn a_failing_step_of_a_sequence_stops_the_rest_and_is_told(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![]);
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = told.clone();
        cx.update(|cx| {
            cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
                if let ExplorerEvent::Operation(n) = event {
                    sink.borrow_mut().push(n.clone());
                }
            })
            .detach();
        });
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ConvertToUtf8(1), sequence(), cx));
        disk.fail_next("In use");
        let task = explorer.update(cx, |e, cx| e.undo(None, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        // Only the first step was tried; the restore after it never ran.
        let ran = disk.ops();
        assert_eq!(ran.len(), 1);
        assert!(matches!(ran[0], FileOp::Delete { .. }));
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::ConvertToUtf8(1),
            message: "In use".into(),
            again: None,
        }));
    }

    fn pair(from: &str, to: &str) -> BatchPair {
        BatchPair {
            from: from.into(),
            to: to.into(),
        }
    }

    /// A batch that gave `1.txt` and `2.txt` new names, as its undo pairs say them (new name back to old).
    fn batch() -> UndoAction {
        UndoAction::RenameBatch(vec![
            pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
            pair("C:\\a\\2.txt", "C:\\a\\two.txt"),
        ])
    }

    fn links() -> UndoAction {
        UndoAction::RemoveLinks(vec!["C:\\a\\link".into()])
    }

    type Rig = (FakeDisk, gpui_kit::Entity<Explorer>, Arc<FakeUndoRunner>);

    fn explorer_in_a(cx: &mut TestAppContext) -> Rig {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder("C:\\", vec![folder("C:\\", "a")]);
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "1.txt", 1, 1), file("C:\\a", "2.txt", 1, 1)],
        );
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        let runner = cx.update(FakeUndoRunner::install);
        let task = explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\a"), NavOptions::default(), cx)
        });
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
        (disk, explorer, runner)
    }

    fn told_by(
        cx: &mut TestAppContext,
        explorer: &gpui_kit::Entity<Explorer>,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<OpNotice>>> {
        let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = told.clone();
        cx.update(|cx| {
            cx.subscribe(explorer, move |_, event: &ExplorerEvent, _| {
                if let ExplorerEvent::Operation(n) = event {
                    sink.borrow_mut().push(n.clone());
                }
            })
            .detach();
        });
        told
    }

    /// What `pick` takes of the explorer's events from now on.
    fn heard_by<T: 'static>(
        cx: &mut TestAppContext,
        explorer: &gpui_kit::Entity<Explorer>,
        pick: fn(&ExplorerEvent) -> Option<T>,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<T>>> {
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        cx.update(|cx| {
            cx.subscribe(explorer, move |_, event: &ExplorerEvent, _| {
                sink.borrow_mut().extend(pick(event));
            })
            .detach();
        });
        heard
    }

    fn undo_now(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, step: Option<UndoId>) {
        let task = explorer.update(cx, |e, cx| e.undo(step, cx));
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
    }

    #[test]
    fn a_batch_and_removed_links_are_not_file_operations() {
        assert_eq!(batch().ops(), []);
        assert_eq!(links().ops(), []);
        assert_eq!(links().op(), None);
        assert!(matches!(links().runs().as_slice(), [UndoRun::RemoveLinks(_)]));
        match batch().runs().as_slice() {
            [UndoRun::RenameBatch(pairs)] => assert_eq!(pairs.len(), 2),
            other => panic!("{other:?}"),
        }
        // In a sequence they run in the same last-recorded-first order as the file operations.
        let mixed = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["C:\\a\\x".into()]), batch()]);
        let runs = mixed.runs();
        assert!(matches!(runs[0], UndoRun::RenameBatch(_)));
        assert!(matches!(runs[1], UndoRun::File(FileOp::Delete { .. })));
        assert_eq!(mixed.ops().len(), 1);
    }

    #[test]
    fn a_batch_names_the_folders_it_touched_once_each() {
        let in_folders = UndoAction::RenameBatch(vec![
            pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
            pair("c:\\A\\2.txt", "c:\\A\\two.txt"),
            pair("C:\\b\\3.txt", "C:\\b\\three.txt"),
            pair("C:\\تقارير\\٣.txt", "C:\\تقارير\\ثلاثة.txt"),
        ]);
        assert_eq!(
            in_folders.renamed_folders(),
            ["C:\\a", "C:\\b", "C:\\تقارير"].map(String::from)
        );
        assert_eq!(links().renamed_folders(), Vec::<String>::new());
        let nested = UndoAction::Sequence(vec![batch(), UndoAction::Recycle(vec![])]);
        assert_eq!(nested.renamed_folders(), ["C:\\a".to_string()]);
    }

    #[gpui_kit::test]
    fn ctrl_z_takes_a_batch_rename_back_through_the_runner_and_reads_the_folder_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        assert_eq!(
            explorer.read_with(cx, |e, _| e.next_undo().map(|(i, what)| (i, what.clone()))),
            Some((id, UndoWhat::BatchRename(2)))
        );
        assert!(explorer.read_with(cx, |e, _| e.has_undo(id)));
        let listed = |disk: &FakeDisk| disk.listed().iter().filter(|f| f.as_str() == "C:\\a").count();
        let before = listed(&disk);

        undo_now(cx, &explorer, None);

        // The pairs that put the names back went to the batch renamer in one call, and no file operation ran.
        assert_eq!(
            runner.renamed(),
            [vec![
                pair("C:\\a\\1.txt", "C:\\a\\one.txt"),
                pair("C:\\a\\2.txt", "C:\\a\\two.txt"),
            ]]
        );
        assert_eq!(disk.ops(), []);
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::BatchRename(2)
        }));
        // The folder on screen was listed again, and the step is used up.
        assert!(listed(&disk) > before);
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none() && !e.has_undo(id)));
    }

    #[gpui_kit::test]
    fn a_batch_sits_on_the_undo_stack_among_the_other_steps(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        explorer.update(cx, |e, cx| {
            e.remember_undo(
                UndoWhat::Copy(1),
                UndoAction::Recycle(vec!["C:\\a\\copy.txt".into()]),
                cx,
            );
            e.remember_undo(UndoWhat::BatchRename(2), batch(), cx);
            e.remember_undo(UndoWhat::Link("link".into()), links(), cx);
        });
        let next = |cx: &TestAppContext| explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        // Newest first, one Ctrl+Z each.
        assert_eq!(next(cx), Some(UndoWhat::Link("link".into())));
        for expected in [Some(UndoWhat::BatchRename(2)), Some(UndoWhat::Copy(1)), None] {
            undo_now(cx, &explorer, None);
            assert_eq!(next(cx), expected);
        }
        assert_eq!(runner.links_removed().len(), 1);
        assert_eq!(runner.renamed().len(), 1);
        // The copy was recycled last, after both of the newer steps.
        assert!(matches!(disk.ops().as_slice(), [FileOp::Delete { .. }]));
    }

    #[gpui_kit::test]
    fn a_step_can_be_taken_back_out_of_order_by_its_id(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let (first, second) = explorer.update(cx, |e, cx| {
            (
                e.remember_undo(UndoWhat::BatchRename(2), batch(), cx),
                e.remember_undo(UndoWhat::Link("link".into()), links(), cx),
            )
        });
        undo_now(cx, &explorer, Some(first));
        assert_eq!(runner.renamed().len(), 1);
        assert_eq!(runner.links_removed(), Vec::<Vec<PathBuf>>::new());
        assert!(explorer.read_with(cx, |e, _| e.has_undo(second) && !e.has_undo(first)));
    }

    /// The rename of hundreds of files isn't lost because one of them was in use for a second.
    #[gpui_kit::test]
    fn a_batch_that_cannot_be_renamed_back_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| {
            e.remember_undo(UndoWhat::Label(2), marks_step(), cx);
            e.remember_undo(UndoWhat::BatchRename(2), batch(), cx)
        });
        *runner.fail.lock().unwrap() = Some(UndoError::Rename(batch_rename::Error::NameTaken("one.txt".into())));
        undo_now(cx, &explorer, None);
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::BatchRename(2),
            message: "“one.txt” already exists in this folder.".into(),
            again: Some(id),
        }));
        let next = |cx: &TestAppContext| explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        assert_eq!(next(cx), Some(UndoWhat::BatchRename(2)));
        undo_now(cx, &explorer, None);
        assert_eq!(runner.renamed().len(), 2);
        assert_eq!(next(cx), Some(UndoWhat::Label(2)));
    }

    /// What can never work doesn't stand in the way of the steps before it.
    #[gpui_kit::test]
    fn a_step_that_keeps_failing_or_whose_item_is_gone_is_given_up(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        let fail = |cx: &mut TestAppContext| {
            *runner.fail.lock().unwrap() = Some(UndoError::Rename(batch_rename::Error::NameTaken("one.txt".into())));
            undo_now(cx, &explorer, None);
            match told.borrow().last() {
                Some(OpNotice::UndoFailed { again, .. }) => (*again, explorer.read_with(cx, |e, _| e.has_undo(id))),
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(
            [fail(cx), fail(cx), fail(cx)],
            [(Some(id), true), (Some(id), true), (None, false)]
        );
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        disk.folder("C:\\a", vec![file("C:\\a", "1.txt", 1, 1)]);
        *runner.fail.lock().unwrap() = Some(UndoError::Rename(batch_rename::Error::NameTaken("one.txt".into())));
        undo_now(cx, &explorer, None);
        assert!(explorer.read_with(cx, |e, _| !e.has_undo(id)));
    }

    fn marks_step() -> UndoAction {
        let was = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        UndoAction::Marks(vec![
            ("C:\\a\\1.txt".into(), was),
            ("C:\\a\\2.txt".into(), Marks::default()),
        ])
    }

    #[gpui_kit::test]
    fn ctrl_z_on_a_marks_step_puts_the_marks_back_through_the_runner_and_says_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        let UndoAction::Marks(items) = marks_step() else {
            return;
        };
        assert_eq!(runner.marks_put(), [items]);
        assert!(disk.ops().is_empty(), "no file operation ran");
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::Label(2)
        }));
        assert!(explorer.read_with(cx, |e, _| !e.has_undo(id)));
    }

    #[gpui_kit::test]
    fn a_marks_step_the_runner_cannot_put_back_is_told_and_can_be_tried_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        *runner.fail.lock().unwrap() = Some(UndoError::Item {
            name: "1.txt".into(),
            reason: "read-only".into(),
        });
        undo_now(cx, &explorer, None);
        assert!(told.borrow().contains(&OpNotice::UndoFailed {
            what: UndoWhat::Label(2),
            message: "1.txt: read-only".into(),
            again: Some(id),
        }));
        undo_now(cx, &explorer, None);
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none() && !e.has_undo(id)));
    }

    /// Taking back a marks step has what shows marks read them again, when every item went back and when one
    /// couldn't, as a write that failed may have changed some of its marks. Nothing was told, so the marks shown stayed
    /// those the step took back.
    #[gpui_kit::test]
    fn ctrl_z_on_a_marks_step_has_what_shows_marks_read_them_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        cx.update(|cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.paths.clone());
            })
            .detach();
        });
        let both = || vec!["C:\\a\\1.txt".to_string(), "C:\\a\\2.txt".to_string()];
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(*heard.borrow(), [both()]);
        *runner.fail.lock().unwrap() = Some(UndoError::Item {
            name: "1.txt".into(),
            reason: "Some of the marks changed and some didn't: There is not enough space on the disk.".into(),
        });
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(*heard.borrow(), [both(), both()]);
    }

    #[test]
    fn a_marks_step_is_not_a_file_operation_and_takes_its_turn_in_a_sequence() {
        let step = marks_step();
        assert_eq!(step.ops(), []);
        assert_eq!(step.op(), None);
        assert_eq!(step.renamed_folders(), Vec::<String>::new());
        assert!(matches!(step.runs().as_slice(), [UndoRun::Marks(items)] if items.len() == 2));
        let mixed = UndoAction::Sequence(vec![UndoAction::Recycle(vec!["C:\\a\\x".into()]), marks_step()]);
        let runs = mixed.runs();
        assert!(matches!(runs[0], UndoRun::Marks(_)));
        assert!(matches!(runs[1], UndoRun::File(FileOp::Delete { .. })));
        assert_eq!(mixed.ops().len(), 1);
        assert_eq!(mixed.renamed_folders(), Vec::<String>::new());
    }

    fn labels_step() -> (UndoAction, Vec<Label>, Vec<Label>) {
        let before = glint_model::marks::default_labels();
        let mut made = before.clone();
        made[0].name = "مهم".into();
        (
            UndoAction::Labels {
                before: before.clone(),
                made: made.clone(),
            },
            before,
            made,
        )
    }

    #[test]
    fn a_labels_step_is_not_a_file_operation_runs_as_one_labels_run_and_takes_its_turn_in_a_sequence() {
        let (step, before, made) = labels_step();
        assert_eq!(step.ops(), []);
        assert_eq!(step.op(), None);
        assert!(step.renamed_folders().is_empty(), "names no renamed folder");
        assert_eq!(step.runs(), [UndoRun::Labels { before, made }]);
        let both = UndoAction::Sequence(vec![step, marks_step()]);
        let runs = both.runs();
        assert!(matches!(runs[0], UndoRun::Marks(_)), "the marks first");
        assert!(matches!(runs[1], UndoRun::Labels { .. }), "then the labels");
        assert!(both.ops().is_empty() && both.renamed_folders().is_empty());
    }

    #[gpui_kit::test]
    fn ctrl_z_on_a_labels_step_puts_settings_labels_back_only_while_they_are_what_the_import_made(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_in_a(cx);
        let (step, before, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made.clone()));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ImportLabels, step.clone(), cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), before);
        assert!(disk.ops().is_empty(), "no file operation ran");
        // Changed since: left as the person made them.
        let mut theirs = made;
        theirs[1].name = "Mine".into();
        cx.update(|cx| state::update(cx, |s| s.labels = theirs.clone()));
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ImportLabels, step, cx));
        undo_now(cx, &explorer, Some(id));
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), theirs);
    }

    fn journal() -> PathBuf {
        PathBuf::from("C:\\Glint\\imports\\5.jsonl")
    }

    /// What a take back did to the item at `path`: its marks before went back, or `why` not.
    fn outcome(path: &str, why: Option<NotMarked>) -> Outcome {
        Outcome {
            path: path.into(),
            before: Marks::default(),
            after: match why {
                Some(why) => Err(why),
                None => Ok((Marks::default(), glint_model::marks::Home::Stream)),
            },
        }
    }

    #[test]
    fn an_import_step_is_not_a_file_operation_and_runs_once_through_its_journal() {
        let (labels, _, _) = labels_step();
        let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
        assert_eq!(step.ops(), []);
        assert_eq!(step.renamed_folders(), Vec::<String>::new());
        let runs = step.runs();
        assert_eq!(runs[0], UndoRun::Import(journal()), "the marks first");
        assert!(matches!(runs[1], UndoRun::Labels { .. }), "then the labels");
        assert!(step.takes_back_import(&journal()));
        assert!(!step.takes_back_import(Path::new("C:\\Glint\\imports\\6.jsonl")));
        assert!(!marks_step().takes_back_import(&journal()));
    }

    /// Ctrl+Z on an import takes its marks back through its journal, has what shows marks read again the items it
    /// wrote to, and puts the labels back.
    #[gpui_kit::test]
    fn ctrl_z_on_an_import_takes_it_back_through_its_journal(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        cx.update(|cx| {
            let hub = tags::hub(cx);
            cx.subscribe(&hub, move |_, event: &TagsChanged, _| {
                sink.borrow_mut().push(event.paths.clone());
            })
            .detach();
        });
        *runner.taken_back.lock().unwrap() = TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", None), outcome("C:\\a\\2.txt", None)],
            ..TakenBack::default()
        };
        let (labels, before, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made));
        let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
        let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(2), step, cx));

        undo_now(cx, &explorer, Some(id));
        assert_eq!(runner.imports_taken_back(), [journal()]);
        assert!(
            runner.marks_put().is_empty(),
            "nothing is put back but through the journal"
        );
        assert!(disk.ops().is_empty(), "no file operation ran");
        assert_eq!(
            *heard.borrow(),
            [vec!["C:\\a\\1.txt".to_string(), "C:\\a\\2.txt".to_string()]]
        );
        assert_eq!(cx.update(|cx| state::settings(cx).labels.clone()), before);
        assert!(told.borrow().contains(&OpNotice::Undid {
            what: UndoWhat::Import(2)
        }));
    }

    /// Ctrl+Z on an import says which item it couldn't put back, else how many it left as they were because their
    /// marks may have changed since.
    #[gpui_kit::test]
    fn ctrl_z_on_an_import_says_what_it_left_as_it_was(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let failed = |message: &str| OpNotice::UndoFailed {
            what: UndoWhat::Import(3),
            message: message.into(),
            again: None,
        };
        let mut take_back = |taken: TakenBack| {
            *runner.taken_back.lock().unwrap() = taken;
            let step = UndoAction::Import(journal());
            let id = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(3), step, cx));
            undo_now(cx, &explorer, Some(id));
        };

        take_back(TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", None)],
            left: vec!["C:\\a\\2.txt".into(), "C:\\a\\3.txt".into()],
            ..TakenBack::default()
        });
        assert!(told.borrow().contains(&failed(
            "Left 2 items as they are, as their marks may have changed since the import"
        )));
        take_back(TakenBack {
            outcomes: vec![outcome("C:\\a\\1.txt", Some(NotMarked::Drive))],
            left: vec!["C:\\a\\2.txt".into()],
            ..TakenBack::default()
        });
        assert!(
            told.borrow().contains(&failed("1.txt: A drive itself can't be marked")),
            "{told:?}"
        );
        take_back(TakenBack {
            left: vec!["C:\\a\\2.txt".into()],
            ..TakenBack::default()
        });
        assert!(told.borrow().contains(&failed(
            "Left “2.txt” as it is, as its marks may have changed since the import"
        )));
    }

    /// Settings' take back finds the step that would take the same import back, and drops it without running it.
    #[gpui_kit::test]
    fn the_step_of_an_import_is_found_by_its_journal_and_dropped_unrun(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, runner) = explorer_in_a(cx);
        let changes = std::rc::Rc::new(std::cell::Cell::new(0));
        let sink = changes.clone();
        cx.update(|cx| {
            cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
                if matches!(event, ExplorerEvent::UndoChanged) {
                    sink.set(sink.get() + 1);
                }
            })
            .detach();
        });
        let (labels, _, _) = labels_step();
        let (import, other) = explorer.update(cx, |e, cx| {
            let step = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
            (
                e.remember_undo(UndoWhat::Import(2), step, cx),
                e.remember_undo(UndoWhat::BatchRename(2), batch(), cx),
            )
        });
        assert_eq!(explorer.read_with(cx, |e, _| e.import_undo(&journal())), Some(import));
        assert_eq!(
            explorer.read_with(cx, |e, _| e.import_undo(Path::new("C:\\Glint\\imports\\6.jsonl"))),
            None
        );
        let seen = changes.get();
        assert!(explorer.update(cx, |e, cx| e.forget_undo(import, cx)));
        assert_eq!(changes.get(), seen + 1);
        assert!(explorer.read_with(cx, |e, _| !e.has_undo(import) && e.has_undo(other)));
        assert_eq!(explorer.read_with(cx, |e, _| e.import_undo(&journal())), None);
        assert!(!explorer.update(cx, |e, cx| e.forget_undo(import, cx)), "it is gone");
        assert_eq!(changes.get(), seen + 1);
        assert!(runner.imports_taken_back().is_empty(), "dropping it ran nothing");
    }

    /// Puts two files and the folder `sub`, which has one too, in `C:\a`. `C:\b` is empty.
    fn lay_out(disk: &FakeDisk) {
        let in_a = vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "1.txt", 1, 1),
            file("C:\\a", "2.txt", 200, 1),
        ];
        disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")])
            .folder("C:\\a", in_a)
            .folder("C:\\a\\sub", vec![file("C:\\a\\sub", "deep.txt", 1, 1)])
            .folder("C:\\b", vec![]);
    }

    /// [`explorer_in_a`] with the disk of [`lay_out`].
    fn explorer_with_b(cx: &mut TestAppContext) -> Rig {
        let rig = explorer_in_a(cx);
        lay_out(&rig.0);
        rig
    }

    /// The names in each folder and in the Recycle Bin.
    fn there(disk: &FakeDisk) -> Vec<Vec<String>> {
        let folders = ["C:\\a", "C:\\a\\sub", "C:\\b", "C:\\b\\sub"].map(|folder| disk.names(folder));
        folders.into_iter().chain([disk.bin_names()]).collect()
    }

    fn redo_now(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>) {
        let task = explorer.update(cx, Explorer::redo);
        cx.foreground_executor().block_test(task);
        cx.run_until_parked();
    }

    /// Does `op` as the person's own change, and gives its step.
    fn change(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, op: FileOp) -> UndoId {
        let task = explorer.update(cx, |_, cx| Explorer::file_op(op, cx));
        assert!(cx.foreground_executor().block_test(task).unwrap());
        cx.run_until_parked();
        explorer.read_with(cx, |e, _| e.next_undo().unwrap().0)
    }

    fn next_redo(cx: &TestAppContext, explorer: &gpui_kit::Entity<Explorer>) -> Option<UndoWhat> {
        explorer.read_with(cx, |e, _| e.next_redo().cloned())
    }

    fn in_a(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| Path::new("C:\\a").join(name)).collect()
    }

    fn copy(names: &[&str]) -> FileOp {
        FileOp::Copy {
            sources: in_a(names),
            dest: "C:\\b".into(),
        }
    }

    fn move_to_b(names: &[&str]) -> FileOp {
        FileOp::Move {
            sources: in_a(names),
            dest: "C:\\b".into(),
        }
    }

    /// Gives `1.txt` the name `new.txt`.
    fn rename() -> FileOp {
        FileOp::Rename {
            path: "C:\\a\\1.txt".into(),
            name: "new.txt".into(),
        }
    }

    fn recycle(names: &[&str]) -> FileOp {
        FileOp::Delete {
            paths: in_a(names),
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        }
    }

    /// Recycles `name`, and gives what brings it back.
    fn recycled(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, name: &str) -> Vec<MoveItem> {
        change(cx, explorer, recycle(&[name]));
        let taken_back = explorer.read_with(cx, |e, _| e.ops.undo.last().unwrap().action.clone());
        let UndoAction::Restore(items) = taken_back else {
            panic!("{taken_back:?}")
        };
        items
    }

    /// Recycles `1.txt`, saves a new one that is 5 bytes big, and has the old one take its place again.
    fn restore_over_a_new_one(cx: &mut TestAppContext, disk: &FakeDisk, explorer: &gpui_kit::Entity<Explorer>) {
        let items = recycled(cx, explorer, "1.txt");
        disk.folder("C:\\a", vec![file("C:\\a", "1.txt", 5, 5)]);
        let taken = Taken::Replace;
        change(cx, explorer, FileOp::Restore { items, taken });
    }

    /// Converts the files `names` of `C:\a` to UTF-8: each has 5 bytes then, and its original, which has 1, is in the
    /// Recycle Bin.
    fn convert(cx: &mut TestAppContext, disk: &FakeDisk, explorer: &gpui_kit::Entity<Explorer>, names: &[&str]) {
        let of = |size: u64| names.iter().map(|name| file("C:\\a", name, size, 1)).collect();
        disk.folder("C:\\a", of(1));
        change(cx, explorer, recycle(names));
        disk.folder("C:\\a", of(5));
        explorer.update(cx, |e, cx| {
            let originals = e.ops.undo.pop().unwrap().action;
            let step = UndoAction::Sequence(vec![originals, UndoAction::Recycle(in_a(names))]);
            e.remember_undo(UndoWhat::ConvertToUtf8(names.len()), step, cx)
        });
    }

    /// How big the file `name` of `C:\a` is.
    fn size(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>, name: &str) -> Option<u64> {
        let source = explorer.read_with(cx, |e, _| e.source.clone());
        let found = cx.foreground_executor().block_test(source.fingerprints(in_a(&[name])));
        match found[..] {
            [Some(Fingerprint::File { size, .. })] => Some(size),
            _ => None,
        }
    }

    /// The redo that failed last, or `None` when something else was told last.
    fn why_not(told: &std::cell::RefCell<Vec<OpNotice>>) -> Option<String> {
        match told.borrow().last() {
            Some(OpNotice::RedoFailed { message }) => Some(message.clone()),
            _ => None,
        }
    }

    #[gpui_kit::test]
    fn every_change_goes_back_and_comes_again_as_often_as_asked(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let named = MoveItem {
            path: "C:\\a\\1.txt".into(),
            folder: "C:\\b".into(),
            name: "synced.txt".into(),
        };
        let ops = [
            (UndoWhat::Copy(2), copy(&["sub", "1.txt"])),
            (
                UndoWhat::Sync(1),
                FileOp::CopyInto {
                    items: vec![named],
                    by: CopyingInto::Sync,
                },
            ),
            (UndoWhat::Move(2), move_to_b(&["sub", "1.txt"])),
            (UndoWhat::Rename("new.txt".into()), rename()),
            (UndoWhat::Delete(2), recycle(&["sub", "1.txt"])),
        ];
        for (what, op) in ops {
            let undo = change(cx, &explorer, op);
            let done = there(&disk);
            undo_now(cx, &explorer, None);
            let undone = there(&disk);
            assert_ne!(undone, done, "{what:?}");
            for _ in 0..2 {
                assert_eq!(next_redo(cx, &explorer).as_ref(), Some(&what));
                redo_now(cx, &explorer);
                assert_eq!(there(&disk), done, "{what:?}");
                // Its notice offers to undo the step, which is the one that the first notice offered.
                let redid = OpNotice::Redid {
                    what: what.clone(),
                    undo,
                };
                assert_eq!(told.borrow().last(), Some(&redid));
                assert!(explorer.read_with(cx, |e, _| e.has_undo(undo) && e.next_redo().is_none()));
                undo_now(cx, &explorer, Some(undo));
                assert_eq!(there(&disk), undone, "{what:?}");
            }
        }
    }

    #[gpui_kit::test]
    fn an_earlier_step_is_offered_while_no_later_one_has_to_do_with_its_items(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let offered = |cx: &TestAppContext| {
            let steps = explorer.read_with(cx, |e, _| e.earlier_steps());
            let about = |step: EarlierStep| (step.what, step.first.expect("it is about a file"));
            steps.into_iter().map(about).collect::<Vec<_>>()
        };
        let copied = (UndoWhat::Copy(1), "2.txt".to_owned());
        let renamed = (UndoWhat::Rename("new.txt".into()), "new.txt".to_owned());
        let moved = (UndoWhat::Move(1), "sub".to_owned());
        change(
            cx,
            &explorer,
            FileOp::Copy {
                sources: in_a(&["2.txt"]),
                dest: "C:\\a\\sub".into(),
            },
        );
        assert_eq!(offered(cx), Vec::new(), "it is the one that Ctrl+Z takes back");
        let rename = change(cx, &explorer, rename());
        assert_eq!(offered(cx), [copied]);
        change(cx, &explorer, move_to_b(&["sub"]));
        assert_eq!(
            offered(cx),
            slice::from_ref(&renamed),
            "the copy went elsewhere with its folder"
        );
        change(cx, &explorer, recycle(&["2.txt"]));
        assert_eq!(offered(cx), [moved.clone(), renamed]);

        // It is taken back alone.
        undo_now(cx, &explorer, Some(rename));
        assert_eq!(disk.names("C:\\a"), ["1.txt"]);
        assert_eq!(offered(cx), [moved]);

        // It isn't known what is among so many. Bug: it was looked through all the same when they had gone as one folder.
        let files =
            (0..5_000).filter_map(|n| MoveItem::back(Path::new(&format!("C:\\c\\{n}")), format!("C:\\b\\{n}").into()));
        explorer.update(cx, |e, cx| {
            e.push_undo(UndoWhat::Move(1), UndoAction::MoveBack(files.collect()), cx)
        });
        assert_eq!(offered(cx), Vec::new());
    }

    #[gpui_kit::test]
    fn what_comes_back_to_the_folder_on_screen_is_selected(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let selected = |cx: &TestAppContext| explorer.read_with(cx, |e, _| e.selected_paths());
        change(cx, &explorer, recycle(&["1.txt", "2.txt"]));
        undo_now(cx, &explorer, None);
        assert_eq!(selected(cx), in_a(&["1.txt", "2.txt"]));

        change(cx, &explorer, rename());
        undo_now(cx, &explorer, None);
        assert_eq!(selected(cx), in_a(&["1.txt"]));
        redo_now(cx, &explorer);
        assert_eq!(selected(cx), in_a(&["new.txt"]));
        undo_now(cx, &explorer, None);

        // Nothing comes to this folder, or it was here all the time.
        let two = in_a(&["2.txt"]);
        explorer.update(cx, |e, cx| e.select_only(two.first().map(PathBuf::as_path), cx));
        change(cx, &explorer, copy(&["1.txt"]));
        undo_now(cx, &explorer, None);
        assert_eq!(selected(cx), two);
        explorer.update(cx, |e, cx| {
            let was = vec![("C:\\a\\1.txt".into(), Marks::default())];
            e.remember_undo(UndoWhat::Label(1), UndoAction::Marks(was), cx)
        });
        undo_now(cx, &explorer, None);
        assert_eq!(selected(cx), two);

        // A tab on its way to another folder gets there.
        change(cx, &explorer, recycle(&["1.txt"]));
        let gate = disk.hold("C:\\b");
        let going = explorer.update(cx, |e, cx| {
            e.navigate_task(Location::from_path("C:\\b"), NavOptions::default(), cx)
        });
        undo_now(cx, &explorer, None);
        drop(gate);
        assert!(cx.foreground_executor().block_test(going));
        assert!(disk.names("C:\\a").contains(&"1.txt".to_owned()), "it came back");
        let shown = explorer.read_with(cx, |e, _| e.active_tab().map(|tab| tab.location.clone()));
        assert_eq!(shown, Some(Location::from_path("C:\\b")));
    }

    #[gpui_kit::test]
    fn a_restore_that_replaced_a_file_is_done_again_with_both_in_their_places(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        restore_over_a_new_one(cx, &disk, &explorer);
        assert_eq!((size(cx, &explorer, "1.txt"), disk.bin_names().len()), (Some(1), 1));
        for _ in 0..2 {
            undo_now(cx, &explorer, None);
            assert_eq!((size(cx, &explorer, "1.txt"), disk.bin_names().len()), (Some(5), 1));
            redo_now(cx, &explorer);
            assert_eq!((size(cx, &explorer, "1.txt"), disk.bin_names().len()), (Some(1), 1));
        }
        // A restore that nothing was in the way of.
        undo_now(cx, &explorer, None);
        undo_now(cx, &explorer, None);
        let items = vec![MoveItem {
            path: "C:\\$Recycle.Bin\\$R9old.txt".into(),
            folder: "C:\\a".into(),
            name: "old.txt".into(),
        }];
        disk.folder("C:\\$Recycle.Bin", vec![file("C:\\$Recycle.Bin", "$R9old.txt", 9, 9)]);
        let taken = Taken::Ask;
        change(cx, &explorer, FileOp::Restore { items, taken });
        undo_now(cx, &explorer, None);
        assert!(!disk.exists("C:\\a\\old.txt"));
        redo_now(cx, &explorer);
        assert!(disk.exists("C:\\a\\old.txt"));
    }

    /// Bug: what was in the folder went to the Recycle Bin as well.
    #[gpui_kit::test]
    fn a_restore_into_a_folder_made_since_is_taken_back_without_what_was_in_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let items = recycled(cx, &explorer, "sub");
        disk.folder("C:\\a", vec![folder("C:\\a", "sub")])
            .folder("C:\\a\\sub", vec![file("C:\\a\\sub", "theirs.txt", 1, 1)]);
        let taken = Taken::Ask;
        change(cx, &explorer, FileOp::Restore { items, taken });
        let next = explorer.read_with(cx, |e, _| e.next_undo().unwrap().1.clone());
        assert_eq!(next, UndoWhat::Restore(1));
        for _ in 0..2 {
            assert_eq!(disk.names("C:\\a\\sub"), ["deep.txt", "theirs.txt"]);
            assert_eq!(disk.bin_names(), Vec::<String>::new());
            undo_now(cx, &explorer, None);
            assert_eq!(disk.names("C:\\a\\sub"), ["theirs.txt"]);
            assert_eq!(disk.bin_names(), ["deep.txt"]);
            redo_now(cx, &explorer);
        }
    }

    /// Three steps of `C:\a`, the last of which recycles what the first one copied.
    fn three_steps(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>) -> [UndoId; 3] {
        [copy(&["2.txt"]), rename(), recycle(&["2.txt"])].map(|op| change(cx, explorer, op))
    }

    /// The steps told of as taken back and done again, in order.
    fn steps(told: &std::cell::RefCell<Vec<OpNotice>>) -> Vec<String> {
        let step = |notice: &OpNotice| match notice {
            OpNotice::Undid { what } => Some(format!("undid {what:?}")),
            OpNotice::Redid { what, .. } => Some(format!("redid {what:?}")),
            _ => None,
        };
        told.borrow().iter().filter_map(step).collect()
    }

    /// What is told of the slow work from now on.
    fn busy_by(
        cx: &mut TestAppContext,
        explorer: &gpui_kit::Entity<Explorer>,
    ) -> std::rc::Rc<std::cell::RefCell<Vec<BusyEvent>>> {
        heard_by(cx, explorer, |event| match event {
            ExplorerEvent::Busy(busy) => Some(busy.clone()),
            _ => None,
        })
    }

    /// The keys may be pressed faster than the steps go.
    #[gpui_kit::test]
    fn steps_pressed_while_one_runs_go_one_after_the_other(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let ids = three_steps(cx, &explorer);
        let (done, ran) = (there(&disk), disk.ops().len());
        let told = told_by(cx, &explorer);
        let busy = busy_by(cx, &explorer);
        let gate = disk.hold_ops();
        explorer.update(cx, |e, cx| {
            (0..3).for_each(|_| e.undo(None, cx).detach());
            (0..3).for_each(|_| e.redo(cx).detach());
        });
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        // An update waits for them all, and each says that it is on its way.
        assert_eq!(
            (explorer.read_with(cx, |e, _| e.busy_count()), steps(&told)),
            (6, vec![])
        );
        let shown = |what: Working| {
            let shows = |event: &&BusyEvent| matches!(event, BusyEvent::Shown { what: shown, .. } if *shown == what);
            busy.borrow().iter().filter(shows).count()
        };
        assert_eq!(shown(Working::Undoing(Some(UndoWhat::Delete(1)))), 1);
        assert_eq!((shown(Working::Undoing(None)), shown(Working::Redoing)), (2, 3));
        busy.take();
        gate.close();
        cx.run_until_parked();
        let idle = |event: &BusyEvent| matches!(event, BusyEvent::Ended { idle: true, .. });
        let idle: Vec<bool> = busy.borrow().iter().map(idle).collect();
        assert_eq!(idle, [false, false, false, false, false, true]);
        let order = [
            "undid Delete(1)",
            "undid Rename(\"new.txt\")",
            "undid Copy(1)",
            "redid Copy(1)",
            "redid Rename(\"new.txt\")",
            "redid Delete(1)",
        ];
        assert_eq!(steps(&told), order);
        assert_eq!((there(&disk), disk.ops().len()), (done, ran + 6));
        let kept = explorer.read_with(cx, |e, _| e.ops.undo.iter().map(|step| step.id).collect::<Vec<_>>());
        assert_eq!(kept, ids);
    }

    #[gpui_kit::test]
    fn a_step_undone_out_of_order_is_done_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let [_, renamed, recycled] = three_steps(cx, &explorer);
        let done = there(&disk);
        undo_now(cx, &explorer, Some(renamed));
        assert!(disk.exists("C:\\a\\1.txt"));
        assert_eq!(next_redo(cx, &explorer), Some(UndoWhat::Rename("new.txt".into())));
        redo_now(cx, &explorer);
        assert_eq!(there(&disk), done);
        // It is what was done last now.
        let next = explorer.read_with(cx, |e, _| (e.next_undo().map(|(id, _)| id), e.has_undo(recycled)));
        assert_eq!(next, (Some(renamed), true));
    }

    #[gpui_kit::test]
    fn a_change_of_the_persons_leaves_nothing_to_redo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let left = |cx: &TestAppContext| explorer.read_with(cx, |e, _| e.ops.redo.len());
        three_steps(cx, &explorer);
        undo_now(cx, &explorer, None);
        undo_now(cx, &explorer, None);
        assert_eq!(left(cx), 2);
        change(cx, &explorer, copy(&["1.txt"]));
        assert_eq!(left(cx), 0);
        // So does taking back an import in Settings.
        let import = |cx: &mut TestAppContext| {
            let step = UndoAction::Import(journal());
            explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(1), step, cx))
        };
        let imported = import(cx);
        change(cx, &explorer, rename());
        undo_now(cx, &explorer, None);
        assert_eq!(left(cx), 1);
        explorer.update(cx, |e, cx| e.forget_undo(imported, cx));
        assert_eq!(left(cx), 0);
        // And either of them while an undo runs, as its step would come after it.
        for take_back in [true, false] {
            let imported = import(cx);
            change(cx, &explorer, rename());
            let gate = disk.hold_ops();
            explorer.update(cx, |e, cx| e.undo(None, cx).detach());
            if take_back {
                explorer.update(cx, |e, cx| e.forget_undo(imported, cx));
            } else {
                import(cx);
            }
            gate.close();
            cx.run_until_parked();
            assert!(matches!(told.borrow().last(), Some(OpNotice::Undid { .. })), "{told:?}");
            assert_eq!(left(cx), 0);
        }
        redo_now(cx, &explorer);
        assert_eq!(told.borrow().last(), Some(&OpNotice::NothingToRedo));
    }

    /// A paste, say, that is over before the undo that was pressed first.
    #[gpui_kit::test]
    fn an_undo_that_waits_leaves_a_change_made_meanwhile(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_with_b(cx);
        let ids = three_steps(cx, &explorer);
        let gate = disk.hold_ops();
        explorer.update(cx, |e, cx| {
            e.undo(None, cx).detach();
            e.undo(None, cx).detach();
        });
        let meanwhile = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        gate.close();
        cx.run_until_parked();
        let kept = explorer.read_with(cx, |e, _| e.ops.undo.iter().map(|step| step.id).collect::<Vec<_>>());
        assert_eq!(kept, [ids[0], meanwhile]);
        assert_eq!(runner.marks_put().len(), 0, "the change made meanwhile stays");
    }

    /// Half an undo done again would be a surprise.
    #[gpui_kit::test]
    fn only_an_undo_that_did_the_whole_step_leaves_a_redo(cx: &mut TestAppContext) {
        type Happens = fn(&FakeDisk);
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_with_b(cx);
        let meanwhile: [(FileOp, Happens); 4] = [
            (rename(), |disk| disk.fail_next("In use")),
            (rename(), FakeDisk::cancel_next),
            // What becomes of a copy too big for the Recycle Bin is asked.
            (copy(&["2.txt"]), |disk| disk.set_bin_limit(150)),
            // One of the two stays where it is.
            (move_to_b(&["1.txt", "2.txt"]), |disk| {
                disk.folder("C:\\a", vec![file("C:\\a", "2.txt", 5, 5)]);
            }),
        ];
        for (op, happens) in meanwhile {
            lay_out(&disk);
            change(cx, &explorer, op.clone());
            happens(&disk);
            undo_now(cx, &explorer, None);
            assert_eq!(next_redo(cx, &explorer), None, "{op:?}");
        }
        // The same, with the place taken after the undo looked.
        lay_out(&disk);
        change(cx, &explorer, move_to_b(&["1.txt", "2.txt"]));
        let gate = disk.hold_ops();
        explorer.update(cx, |e, cx| e.undo(None, cx).detach());
        cx.run_until_parked();
        disk.folder("C:\\a", vec![file("C:\\a", "2.txt", 5, 5)]);
        gate.close();
        cx.run_until_parked();
        assert!(disk.exists("C:\\a\\1.txt") && disk.exists("C:\\b\\2.txt"));
        assert_eq!(next_redo(cx, &explorer), None);
        // Nothing says what a link led to, and an import is taken back through its journal.
        for step in [links(), UndoAction::Import(journal())] {
            explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Link("link".into()), step, cx));
            undo_now(cx, &explorer, None);
            assert_eq!(next_redo(cx, &explorer), None);
        }
        // Nor is there one for the labels alone that an import changed too, or for the marks of only one item.
        let (labels, _, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made));
        *runner.refused.lock().unwrap() = Some("C:\\a\\2.txt".into());
        let import = UndoAction::Sequence(vec![labels, UndoAction::Import(journal())]);
        for step in [import, marks_step()] {
            explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Import(2), step, cx));
            undo_now(cx, &explorer, None);
            assert_eq!(next_redo(cx, &explorer), None);
        }
        assert_eq!(
            (runner.links_removed().len(), runner.imports_taken_back().len()),
            (1, 2)
        );
        // The steps undone before can still be done again.
        lay_out(&disk);
        let copied = change(cx, &explorer, copy(&["1.txt"]));
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Link("link".into()), links(), cx));
        undo_now(cx, &explorer, Some(copied));
        undo_now(cx, &explorer, None);
        assert_eq!(next_redo(cx, &explorer), Some(UndoWhat::Copy(1)));
    }

    /// The person knows that they cancelled it in one of Windows' dialogs. It isn't undone, so the next Ctrl+Z is for it
    /// again and not for the step before it.
    #[gpui_kit::test]
    fn an_undo_that_was_cancelled_is_not_said_to_be_done_and_can_be_pressed_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        convert(cx, &disk, &explorer, &["1.txt"]);
        let converted = explorer.read_with(cx, |e, _| e.next_undo().unwrap().0);
        let link = explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Link("link".into()), links(), cx));
        let ran = disk.ops().len();
        let told = told_by(cx, &explorer);
        disk.cancel_next();
        undo_now(cx, &explorer, Some(converted));
        assert_eq!(*told.borrow(), [OpNotice::DismissUndo]);
        assert_eq!(disk.ops().len(), ran + 1, "what comes after it isn't tried");
        let kept = |cx: &TestAppContext| {
            explorer.read_with(cx, |e, _| e.ops.undo.iter().map(|step| step.id).collect::<Vec<_>>())
        };
        assert_eq!(kept(cx), [converted, link]);
        undo_now(cx, &explorer, Some(converted));
        assert_eq!(size(cx, &explorer, "1.txt"), Some(1));
        assert_eq!(kept(cx), [link]);
    }

    /// Another program has a file open: Windows says so, and the person skips it. The others go, and what an undo has
    /// recycled doesn't leave the folder without them.
    #[gpui_kit::test]
    fn an_undo_does_what_it_can_when_a_file_is_in_use(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let names = ["1.csv", "2.csv", "3.csv"];
        convert(cx, &disk, &explorer, &names);
        let told = told_by(cx, &explorer);
        let asked = heard_by(cx, &explorer, |event| match event {
            ExplorerEvent::Ask(Ask::Taken(items)) => {
                Some(items.iter().map(|item| item.name.clone()).collect::<Vec<_>>())
            }
            _ => None,
        });
        disk.set_in_use("C:\\a\\3.csv");
        undo_now(cx, &explorer, None);
        assert_eq!(names.map(|name| size(cx, &explorer, name)), [Some(1), Some(1), Some(5)]);
        assert_eq!(*asked.borrow(), [["3.csv"]], "the name of the third is taken");
        assert_eq!(*told.borrow(), [OpNotice::DismissUndo], "the answer ends it");
        assert_eq!(next_redo(cx, &explorer), None);
    }

    /// One of two copies is open in another program, or too big for the Recycle Bin, and Glint asks about that. The other
    /// one goes, and that is what is said.
    #[gpui_kit::test]
    fn an_undo_tells_of_the_copies_that_it_took_back(cx: &mut TestAppContext) {
        type Happens = fn(&FakeDisk);
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let asked = heard_by(cx, &explorer, |event| match event {
            ExplorerEvent::Ask(Ask::TooBig(purge)) => Some(purge.names.clone()),
            _ => None,
        });
        let meanwhile: [(Happens, usize); 2] = [
            (|disk| disk.set_in_use("C:\\b\\2.txt"), 0),
            (|disk| disk.set_bin_limit(150), 1),
        ];
        for (happens, questions) in meanwhile {
            lay_out(&disk);
            disk.set_in_use("");
            change(cx, &explorer, copy(&["1.txt", "2.txt"]));
            happens(&disk);
            undo_now(cx, &explorer, None);
            assert_eq!(disk.names("C:\\b"), ["2.txt"]);
            let what = UndoWhat::Copy(1);
            assert_eq!(told.borrow().last(), Some(&OpNotice::Undid { what }));
            assert_eq!(next_redo(cx, &explorer), None);
            assert_eq!(asked.borrow().len(), questions);
        }
        // About one alone there is only the question, and the answer ends the step.
        lay_out(&disk);
        change(cx, &explorer, copy(&["2.txt"]));
        undo_now(cx, &explorer, None);
        assert_eq!(*asked.borrow(), [["2.txt"], ["2.txt"]]);
        assert_eq!(told.borrow().last(), Some(&OpNotice::DismissUndo));
        assert!(explorer.read_with(cx, |e, _| e.next_undo().is_none()));
    }

    /// Windows makes two folders of one name one: what of it to move again?
    #[gpui_kit::test]
    fn an_undo_into_a_folder_made_since_leaves_no_redo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        change(cx, &explorer, move_to_b(&["sub"]));
        disk.folder("C:\\a", vec![folder("C:\\a", "sub")])
            .folder("C:\\a\\sub", vec![file("C:\\a\\sub", "theirs.txt", 1, 1)]);
        undo_now(cx, &explorer, None);
        assert_eq!(disk.names("C:\\a\\sub"), ["deep.txt", "theirs.txt"]);
        assert_eq!(next_redo(cx, &explorer), None);
    }

    /// Makes one step of all that was done, as a plugin's plan is one.
    fn as_a_plan(cx: &mut TestAppContext, explorer: &gpui_kit::Entity<Explorer>) {
        explorer.update(cx, |e, cx| {
            let steps: Vec<UndoAction> = e.ops.undo.drain(..).map(|step| step.action).collect();
            let (name, count) = ("Sorts".into(), steps.len());
            e.remember_undo(UndoWhat::Plugin { name, count }, UndoAction::Sequence(steps), cx);
        });
    }

    /// Bug: it had one when the plan had renamed the folder before, as the undo itself leaves the place again.
    #[gpui_kit::test]
    fn an_undo_of_a_plan_into_a_folder_made_since_leaves_no_redo(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let (path, name) = ("C:\\a\\sub".into(), "new".into());
        change(cx, &explorer, FileOp::Rename { path, name });
        change(cx, &explorer, move_to_b(&["new"]));
        as_a_plan(cx, &explorer);
        disk.folder("C:\\a", vec![folder("C:\\a", "new")])
            .folder("C:\\a\\new", vec![file("C:\\a\\new", "theirs.txt", 1, 1)]);
        undo_now(cx, &explorer, None);
        assert_eq!(disk.names("C:\\a\\sub"), ["deep.txt", "theirs.txt"]);
        assert_eq!(next_redo(cx, &explorer), None);
    }

    /// Bug: the folder that was to make room is in use and stayed, and the other went into it.
    #[gpui_kit::test]
    fn a_redo_of_a_plan_moves_no_folder_into_one_that_stayed(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        disk.folder("C:\\b", vec![folder("C:\\b", "sub"), file("C:\\b", "1.txt", 5, 5)])
            .folder("C:\\b\\sub", vec![file("C:\\b\\sub", "theirs.txt", 1, 1)]);
        let going = FileOp::Delete {
            paths: vec!["C:\\b\\sub".into(), "C:\\b\\1.txt".into()],
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        };
        change(cx, &explorer, going);
        change(cx, &explorer, move_to_b(&["sub"]));
        as_a_plan(cx, &explorer);
        undo_now(cx, &explorer, None);
        let before = there(&disk);
        disk.set_in_use("C:\\b\\sub");
        redo_now(cx, &explorer);
        assert_eq!(why_not(&told), Some("“sub” is there already.".into()));
        assert_eq!(disk.names("C:\\b\\sub"), ["theirs.txt"]);
        assert_eq!(disk.bin_names(), ["1.txt"]);
        undo_now(cx, &explorer, None);
        assert_eq!(there(&disk), before);
    }

    /// Another program saved the file, or put another item in its place: that is neither recycled nor moved nor renamed.
    #[gpui_kit::test]
    fn a_redo_leaves_what_was_changed_or_replaced_since(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let refused = |cx: &mut TestAppContext, entries: Vec<FileEntry>, name: &str| {
            undo_now(cx, &explorer, None);
            disk.folder("C:\\a", entries);
            let ran = || (disk.ops().len(), runner.renamed().len(), runner.marks_put().len());
            let before = (there(&disk), ran());
            redo_now(cx, &explorer);
            let why = format!("“{name}” was changed or replaced since the undo");
            assert_eq!(why_not(&told), Some(why));
            assert_eq!((there(&disk), ran()), before);
            assert_eq!(next_redo(cx, &explorer), None, "it is used up");
        };
        for (size, op) in [recycle(&["2.txt", "1.txt"]), move_to_b(&["1.txt"]), rename()]
            .into_iter()
            .enumerate()
        {
            change(cx, &explorer, op);
            let saved = file("C:\\a", "1.txt", 100 + size as u64, 1);
            refused(
                cx,
                vec![folder("C:\\a", "sub"), saved, file("C:\\a", "2.txt", 200, 1)],
                "1.txt",
            );
        }
        // Of the same size, but another date.
        change(cx, &explorer, recycle(&["1.txt"]));
        refused(
            cx,
            vec![folder("C:\\a", "sub"), file("C:\\a", "1.txt", 102, 9)],
            "1.txt",
        );
        // Another folder.
        change(cx, &explorer, recycle(&["sub"]));
        let mut other = folder("C:\\a", "sub");
        other.modified = 7;
        refused(cx, vec![other], "sub");
        // The runner of the batch does nothing on this disk: the names are as the undo leaves them.
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "one.txt", 1, 1), file("C:\\a", "two.txt", 1, 1)],
        );
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), batch(), cx));
        refused(
            cx,
            vec![file("C:\\a", "one.txt", 1, 1), file("C:\\a", "two.txt", 2, 1)],
            "two.txt",
        );
        // The marks of an item are not for another one.
        lay_out(&disk);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        refused(
            cx,
            vec![file("C:\\a", "1.txt", 9, 9), file("C:\\a", "2.txt", 200, 1)],
            "1.txt",
        );
    }

    /// Another program moved the file, renamed it or deleted it.
    #[gpui_kit::test]
    fn a_redo_says_which_item_is_gone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let refused = |cx: &mut TestAppContext| {
            undo_now(cx, &explorer, None);
            disk.folder("C:\\a", vec![file("C:\\a", "2.txt", 200, 1)]);
            let before = (there(&disk), runner.marks_put().len());
            redo_now(cx, &explorer);
            assert_eq!(why_not(&told).as_deref(), Some("1.txt: It isn't there anymore."));
            assert_eq!((there(&disk), runner.marks_put().len()), before);
        };
        for op in [recycle(&["1.txt", "2.txt"]), move_to_b(&["1.txt", "2.txt"]), rename()] {
            lay_out(&disk);
            change(cx, &explorer, op);
            refused(cx);
        }
        lay_out(&disk);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        refused(cx);
    }

    /// Windows makes a folder anew on another drive. The step after the move still knows it by then.
    #[gpui_kit::test]
    fn steps_on_a_folder_that_went_to_another_drive_are_done_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        disk.folder("D:\\", vec![])
            .folder("C:\\a\\sub", vec![folder("C:\\a\\sub", "deep")])
            .folder("C:\\a\\sub\\deep", vec![]);
        let away = FileOp::Move {
            sources: in_a(&["sub"]),
            dest: "D:\\".into(),
        };
        let named = |path: &str, name: &str| FileOp::Rename {
            path: path.into(),
            name: name.into(),
        };
        change(cx, &explorer, away);
        change(cx, &explorer, named("D:\\sub\\deep", "summer"));
        change(cx, &explorer, named("D:\\sub", "photos"));
        for _ in 0..2 {
            (0..3).for_each(|_| undo_now(cx, &explorer, None));
            assert!(disk.exists("C:\\a\\sub\\deep"));
            (0..3).for_each(|_| redo_now(cx, &explorer));
            assert!(disk.exists("D:\\photos\\summer"), "{told:?}");
        }
    }

    /// Bug: the first of two folders of one name went back with what had come into it from the second.
    #[gpui_kit::test]
    fn two_folders_of_one_name_go_back_and_come_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        disk.folder("C:\\", ["a", "b", "c"].map(|name| folder("C:\\", name)).into())
            .folder("C:\\c", vec![folder("C:\\c", "sub")])
            .folder("C:\\c\\sub", vec![file("C:\\c\\sub", "more.txt", 1, 1)]);
        let both = FileOp::Move {
            sources: vec!["C:\\a\\sub".into(), "C:\\c\\sub".into()],
            dest: "C:\\b".into(),
        };
        let moving = explorer.update(cx, |_, cx| Explorer::file_op(both, cx));
        cx.foreground_executor().block_test(moving).unwrap();
        cx.run_until_parked();
        for _ in 0..2 {
            assert_eq!(disk.names("C:\\b\\sub"), ["deep.txt", "more.txt"], "{told:?}");
            undo_now(cx, &explorer, None);
            let back = ["C:\\a\\sub", "C:\\c\\sub"].map(|folder| disk.names(folder));
            assert_eq!(back, [["deep.txt"], ["more.txt"]], "{told:?}");
            redo_now(cx, &explorer);
        }
    }

    /// Only the folders that a redo placed are made anew. What another program changed stays so for the steps after it.
    #[gpui_kit::test]
    fn a_redo_makes_up_for_nothing_that_another_program_changed(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let named = FileOp::Rename {
            path: "C:\\b\\sub\\deep.txt".into(),
            name: "new.txt".into(),
        };
        let mut other = folder("C:\\a", "sub");
        other.modified = 7;
        let saved = vec![file("C:\\a\\sub", "deep.txt", 9, 9)];
        let replaced = vec![other, file("C:\\a", "1.txt", 1, 1)];
        for (first, then, folder, entries, name) in [
            (move_to_b(&["sub"]), named, "C:\\a\\sub", saved, "deep.txt"),
            (move_to_b(&["1.txt"]), recycle(&["sub"]), "C:\\a", replaced, "sub"),
        ] {
            lay_out(&disk);
            change(cx, &explorer, first);
            change(cx, &explorer, then);
            (0..2).for_each(|_| undo_now(cx, &explorer, None));
            disk.folder(folder, entries);
            redo_now(cx, &explorer);
            assert!(matches!(told.borrow().last(), Some(OpNotice::Redid { .. })), "{told:?}");
            redo_now(cx, &explorer);
            let why = format!("“{name}” was changed or replaced since the undo");
            assert_eq!(why_not(&told), Some(why));
        }
    }

    /// The date a folder was changed is no sign of another one: any program may have put a file in it.
    #[gpui_kit::test]
    fn a_folder_is_recycled_again_with_what_came_into_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        change(cx, &explorer, recycle(&["sub"]));
        undo_now(cx, &explorer, None);
        let inside = |name: &str| file("C:\\a\\sub", name, 1, 1);
        disk.folder("C:\\a\\sub", vec![inside("deep.txt"), inside("new.txt")]);
        redo_now(cx, &explorer);
        assert!(!disk.exists("C:\\a\\sub"));
        undo_now(cx, &explorer, None);
        assert_eq!(disk.names("C:\\a\\sub"), ["deep.txt", "new.txt"]);
    }

    #[gpui_kit::test]
    fn a_redo_says_that_the_recycle_bin_was_emptied(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let gone = Some("“1.txt” isn't in the Recycle Bin any more".to_string());
        change(cx, &explorer, copy(&["1.txt"]));
        undo_now(cx, &explorer, None);
        disk.folder("C:\\$Recycle.Bin", vec![]);
        redo_now(cx, &explorer);
        assert_eq!(why_not(&told), gone);
        assert_eq!(disk.names("C:\\b"), Vec::<String>::new());
        // The file that would make room for it stays.
        restore_over_a_new_one(cx, &disk, &explorer);
        undo_now(cx, &explorer, None);
        disk.folder("C:\\$Recycle.Bin", vec![]);
        let ran = disk.ops().len();
        redo_now(cx, &explorer);
        assert_eq!(why_not(&told), gone);
        assert_eq!((size(cx, &explorer, "1.txt"), disk.ops().len()), (Some(5), ran));
    }

    /// Another program gave the folder another name, or deleted it. It isn't made again.
    #[gpui_kit::test]
    fn a_redo_says_that_the_folder_an_item_goes_to_is_gone(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        for op in [copy(&["1.txt"]), move_to_b(&["1.txt"])] {
            lay_out(&disk);
            change(cx, &explorer, op);
            undo_now(cx, &explorer, None);
            disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b (2025)")]);
            let ran = disk.ops().len();
            redo_now(cx, &explorer);
            assert_eq!(why_not(&told).as_deref(), Some("b: It isn't there anymore."));
            assert_eq!(
                (disk.names("C:\\"), disk.ops().len()),
                (vec!["a".into(), "b (2025)".into()], ran)
            );
        }
    }

    /// It asks nothing, as nobody who presses Ctrl+Y waits for a question.
    #[gpui_kit::test]
    fn a_redo_puts_nothing_where_something_is(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let taken = |name: &str| Some(format!("“{name}” is there already."));
        for op in [copy(&["1.txt"]), move_to_b(&["1.txt"])] {
            change(cx, &explorer, op);
            undo_now(cx, &explorer, None);
            disk.folder("C:\\b", vec![file("C:\\b", "1.txt", 5, 5)]);
            let (before, ran) = (there(&disk), disk.ops().len());
            redo_now(cx, &explorer);
            assert_eq!(why_not(&told), taken("1.txt"));
            assert_eq!((there(&disk), disk.ops().len()), (before, ran));
            disk.folder("C:\\b", vec![]);
        }
        change(cx, &explorer, rename());
        undo_now(cx, &explorer, None);
        disk.folder(
            "C:\\a",
            vec![file("C:\\a", "1.txt", 1, 1), file("C:\\a", "New.txt", 5, 5)],
        );
        redo_now(cx, &explorer);
        assert_eq!(why_not(&told), taken("new.txt"));
        assert_eq!(disk.names("C:\\a"), ["1.txt", "New.txt"]);
    }

    #[test]
    fn what_makes_room_for_an_item_is_not_in_its_way() {
        let places = |action: &UndoAction| Needs::of(&action.runs()).places;
        let over = |there: &str| {
            UndoAction::Sequence(vec![
                UndoAction::Restore(vec![item("1.txt")]),
                UndoAction::Recycle(vec![there.into()]),
            ])
        };
        assert_eq!(places(&over("C:\\a\\1.TXT")), Vec::<PathBuf>::new());
        assert_eq!(places(&over("C:\\a\\2.txt")), in_a(&["1.txt"]));
        let named = |name: &str| UndoAction::Rename {
            path: "C:\\a\\صورة.JPG".into(),
            name: name.into(),
        };
        assert_eq!(places(&named("صورة.jpg")), Vec::<PathBuf>::new());
        assert_eq!(places(&named("صورة.png")), in_a(&["صورة.png"]));
    }

    #[gpui_kit::test]
    fn a_redo_of_a_delete_asks_as_settings_say_and_only_recycles(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let asked = heard_by(cx, &explorer, |event| match event {
            ExplorerEvent::Ask(Ask::Recycle(going)) => Some(going.clone()),
            ExplorerEvent::Ask(other) => panic!("{other:?}"),
            _ => None,
        });
        let told = told_by(cx, &explorer);
        // Redoes up to the question, which is given.
        let redo = |cx: &mut TestAppContext| {
            explorer.update(cx, |e, cx| e.redo(cx).detach());
            cx.run_until_parked();
            let mut questions = asked.take();
            assert_eq!(questions.len(), 1);
            questions.remove(0)
        };
        change(cx, &explorer, recycle(&["1.txt", "2.txt"]));
        undo_now(cx, &explorer, None);
        redo_now(cx, &explorer);
        assert_eq!(asked.borrow().len(), 0);
        cx.update(|cx| state::update(cx, |s| s.file_ops.confirm_delete = true));
        undo_now(cx, &explorer, None);
        // The answer is no: the next Ctrl+Y asks again.
        let before = told.borrow().len();
        let question = redo(cx);
        assert_eq!((question.name.as_str(), question.count), ("1.txt", 2));
        assert!(disk.exists("C:\\a\\1.txt"), "it waits for the answer");
        drop(question);
        cx.run_until_parked();
        assert_eq!(told.borrow()[before..], [OpNotice::DismissUndo]);
        assert!(disk.exists("C:\\a\\1.txt"));
        assert_eq!(next_redo(cx, &explorer), Some(UndoWhat::Delete(2)));
        redo(cx).yes.say();
        cx.run_until_parked();
        assert!(!disk.exists("C:\\a\\1.txt"));
        let last = FileOp::Delete {
            paths: in_a(&["1.txt", "2.txt"]),
            how: Deleting::ToRecycleBin,
            confirm: Confirmation::Skip,
        };
        assert_eq!(disk.ops().pop(), Some(last), "Windows doesn't ask once more");
        undo_now(cx, &explorer, None);
        // Unless the person made a change before they answered.
        let question = redo(cx);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        drop(question);
        cx.run_until_parked();
        assert_eq!(next_redo(cx, &explorer), None);
        // An undo doesn't ask, and nor does a redo of a restore, though both recycle.
        restore_over_a_new_one(cx, &disk, &explorer);
        undo_now(cx, &explorer, None);
        redo_now(cx, &explorer);
        assert_eq!(asked.borrow().len(), 0);
    }

    /// As when it is done by hand: what went is told and counted, with its Undo, and what didn't go is named. Only by hand
    /// does Glint offer to delete for good what is too big for the Recycle Bin.
    #[gpui_kit::test]
    fn a_redo_tells_what_it_did_again_and_what_not(cx: &mut TestAppContext) {
        type Happens = fn(&FakeDisk);
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        let failed = |why: &str| OpNotice::RedoFailed { message: why.into() };
        // Does the step again, of which only a part goes, and takes that back.
        let in_part = |cx: &mut TestAppContext, left: &[&str], what: UndoWhat, why: Option<&str>| {
            told.take();
            redo_now(cx, &explorer);
            assert_eq!(disk.names("C:\\a"), left);
            let undo = explorer.read_with(cx, |e, _| e.next_undo().unwrap().0);
            let redid = OpNotice::Redid {
                what: what.clone(),
                undo,
            };
            let notices: Vec<OpNotice> = [OpNotice::DismissUndo, redid]
                .into_iter()
                .chain(why.map(failed))
                .collect();
            assert_eq!(told.take(), notices);
            undo_now(cx, &explorer, Some(undo));
            assert_eq!(told.borrow().last(), Some(&OpNotice::Undid { what }));
        };
        let two: [(FileOp, Happens, UndoWhat, Option<&str>); 2] = [
            (
                move_to_b(&["1.txt", "2.txt"]),
                |disk| disk.set_in_use("C:\\a\\2.txt"),
                UndoWhat::Move(1),
                None,
            ),
            (
                recycle(&["1.txt", "2.txt"]),
                |disk| disk.set_bin_limit(150),
                UndoWhat::Delete(1),
                Some("2.txt: Too big for the Recycle Bin"),
            ),
        ];
        for (op, happens, what, why) in two {
            lay_out(&disk);
            disk.set_in_use("");
            change(cx, &explorer, op);
            undo_now(cx, &explorer, None);
            happens(&disk);
            in_part(cx, &["sub", "2.txt"], what, why);
            assert_eq!(disk.names("C:\\a"), ["sub", "1.txt", "2.txt"]);
        }
        // Of a step of two parts the second goes on with the items that the first one did.
        let names = ["1.csv", "2.csv", "3.csv"];
        convert(cx, &disk, &explorer, &names);
        undo_now(cx, &explorer, None);
        disk.set_in_use("C:\\a\\3.csv");
        let why = Some("“3.csv” is there already.");
        in_part(cx, &names, UndoWhat::ConvertToUtf8(2), why);
        assert_eq!(names.map(|name| size(cx, &explorer, name)), [Some(1); 3]);
        // The marks of one of two items.
        lay_out(&disk);
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::Label(2), marks_step(), cx));
        undo_now(cx, &explorer, None);
        *runner.refused.lock().unwrap() = Some("C:\\a\\2.txt".into());
        redo_now(cx, &explorer);
        assert_eq!(why_not(&told).as_deref(), Some("2.txt: A drive itself can't be marked"));
        let next = explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        assert_eq!(next, Some(UndoWhat::Label(1)));
    }

    /// Windows tells twice of a saved web page and its folder when both are asked for, and not at all of what is in a
    /// folder that goes too.
    #[test]
    fn an_item_went_when_windows_says_so_once_or_its_folder_went() {
        let ended = |items: &[(&str, bool)]| Performed {
            completed: true,
            cancelled: false,
            items: items
                .iter()
                .map(|(name, went)| ItemResult {
                    from: Path::new("C:\\a").join(name),
                    to: went.then(|| Path::new("C:\\b").join(name)),
                })
                .collect(),
            uncarried: Vec::new(),
        };
        let both = ["page.htm", "page_files"];
        let twice = ended(&[
            ("page.htm", true),
            ("page_files", true),
            ("page_files", false),
            ("page.htm", false),
        ]);
        for way in [Way::Back, Way::Again] {
            for op in [recycle(&both), move_to_b(&both)] {
                let ran = came_to(way, &op, &twice);
                assert!(ran.whole && ran.back.is_some(), "{op:?}");
            }
            assert!(came_to(way, &recycle(&["sub", "sub\\deep.txt"]), &ended(&[("sub", true)])).whole);
        }
        // The page went, and its folder is in use.
        let page = Performed {
            completed: false,
            ..ended(&[("page.htm", true)])
        };
        assert!(!came_to(Way::Back, &recycle(&["page.htm"]), &page).whole);
        // Gone for good, on a drive without a Recycle Bin: the copy is taken back, but it can't be made again.
        let gone = came_to(Way::Back, &recycle(&["1.txt"]), &ended(&[("1.txt", false)]));
        assert_eq!((gone.did, gone.left, gone.whole, gone.back), (true, 0, false, None));
    }

    /// As when they are moved by hand.
    #[gpui_kit::test]
    fn marks_that_stay_behind_are_told_of(cx: &mut TestAppContext) {
        use glint_core::marks::carry::{NotCarried, Uncarried};
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let said = heard_by(cx, &explorer, |event| match event {
            ExplorerEvent::Notice(Notice::Message(said)) => Some(said.clone()),
            _ => None,
        });
        change(cx, &explorer, move_to_b(&["1.txt"]));
        for step in [|cx: &mut TestAppContext, e: &_| undo_now(cx, e, None), redo_now] {
            disk.leave_marks(vec![Uncarried {
                source: "C:\\a\\1.txt".into(),
                destination: "C:\\b\\1.txt".into(),
                why: NotCarried::Unread {
                    kind: std::io::ErrorKind::PermissionDenied,
                    message: "Access is denied.".into(),
                },
            }]);
            step(cx, &explorer);
            assert!(said.take()[0].starts_with("The marks of “1.txt” didn't come along"));
        }
    }

    #[gpui_kit::test]
    fn a_batch_rename_and_marks_go_back_and_forth_through_the_runner(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, runner) = explorer_in_a(cx);
        // The runner changes nothing on this disk: it has the items under both names.
        let names = ["1.txt", "2.txt", "one.txt", "two.txt"];
        disk.folder("C:\\a", names.map(|name| file("C:\\a", name, 1, 1)).to_vec());
        let there_and_back = |cx: &mut TestAppContext, what: UndoWhat, step: UndoAction| {
            explorer.update(cx, |e, cx| e.remember_undo(what, step, cx));
            undo_now(cx, &explorer, None);
            redo_now(cx, &explorer);
            undo_now(cx, &explorer, None);
        };
        there_and_back(cx, UndoWhat::BatchRename(2), batch());
        let UndoAction::RenameBatch(undone) = batch() else {
            return;
        };
        let again = vec![
            pair("C:\\a\\one.txt", "C:\\a\\1.txt"),
            pair("C:\\a\\two.txt", "C:\\a\\2.txt"),
        ];
        assert_eq!(runner.renamed(), [undone.clone(), again, undone]);
        // The marks that the items have now, which the undo takes away.
        let blue = Marks {
            label: Some("Blue".into()),
            ..Marks::default()
        };
        let made = vec![
            ("C:\\a\\1.txt".to_string(), blue.clone()),
            ("C:\\a\\2.txt".to_string(), blue),
        ];
        runner.marks.lock().unwrap().push(made.clone());
        there_and_back(cx, UndoWhat::Label(2), marks_step());
        let UndoAction::Marks(before) = marks_step() else {
            return;
        };
        assert_eq!(runner.marks_put()[1..], [before.clone(), made, before]);
        // Those of a file in an archive, which isn't on the disk.
        let inside = vec![("C:\\a\\photos.zip\\1.jpg".to_string(), Marks::default())];
        there_and_back(cx, UndoWhat::Label(1), UndoAction::Marks(inside.clone()));
        assert_eq!(runner.marks_put()[4..], [inside.clone(), inside.clone(), inside]);
        assert!(disk.ops().is_empty(), "no file operation ran");
    }

    #[test]
    fn marks_that_were_put_can_be_taken_back_and_the_first_refusal_is_told() {
        let refused = Some(NotMarked::Drive);
        let ran = marks_back(vec![outcome("C:\\a\\1.txt", None), outcome("C:\\a\\2.txt", refused)]);
        let one = vec![("C:\\a\\1.txt".to_string(), Marks::default())];
        assert_eq!(
            (ran.back, ran.did, ran.whole, ran.left),
            (Some(UndoAction::Marks(one)), true, false, 1)
        );
        assert_eq!(ran.error.unwrap().to_string(), "2.txt: A drive itself can't be marked");
        assert!(marks_back(vec![outcome("C:\\a", None)]).whole);
        assert!(!marks_back(vec![outcome("C:\\a", Some(NotMarked::Drive))]).did);
    }

    #[gpui_kit::test]
    fn labels_are_changed_again_only_while_they_are_what_the_undo_left(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (_disk, explorer, _runner) = explorer_in_a(cx);
        let told = told_by(cx, &explorer);
        let labels = |cx: &mut TestAppContext| cx.update(|cx| state::settings(cx).labels.clone());
        let (step, before, made) = labels_step();
        cx.update(|cx| state::update(cx, |s| s.labels = made.clone()));
        explorer.update(cx, |e, cx| e.remember_undo(UndoWhat::ImportLabels, step, cx));
        for _ in 0..2 {
            undo_now(cx, &explorer, None);
            assert_eq!(labels(cx), before);
            redo_now(cx, &explorer);
            assert_eq!(labels(cx), made);
        }
        undo_now(cx, &explorer, None);
        let mut theirs = before;
        theirs[1].name = "Mine".into();
        cx.update(|cx| state::update(cx, |s| s.labels = theirs.clone()));
        redo_now(cx, &explorer);
        assert_eq!(
            (labels(cx), why_not(&told).as_deref()),
            (theirs, Some("“Labels” was changed or replaced since the undo"))
        );
    }

    /// Issue #91. The folder is a real one, as Windows writes the icon into it.
    #[gpui_kit::test]
    fn a_folders_icon_is_taken_back_and_given_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_in_a(cx);
        let scratch = std::env::temp_dir().join(format!("glint-undo-folder-icon-{}", std::process::id()));
        let trip = scratch.join("Trip");
        std::fs::create_dir_all(&trip).unwrap();
        disk.folder(
            scratch.to_str().unwrap(),
            vec![folder(scratch.to_str().unwrap(), "Trip")],
        );
        let icon = || folder_icon::of(&trip).and_then(|folder| folder.icon);
        let blue = folder_icon::Place {
            file: "blue.ico".into(),
            index: 0,
        };
        let change = folder_icon::give(&trip, Some(&blue)).unwrap().expect("it had none");
        explorer.update(cx, |e, cx| e.remember_icon(change, cx));
        let what = explorer.read_with(cx, |e, _| e.next_undo().map(|(_, what)| what.clone()));
        assert_eq!(what, Some(UndoWhat::FolderIcon("Trip".into())));
        for _ in 0..2 {
            undo_now(cx, &explorer, None);
            assert_eq!(icon(), None);
            assert!(!trip.join("desktop.ini").exists());
            redo_now(cx, &explorer);
            assert_eq!(icon(), Some(blue.clone()));
        }
        // Another program gave it one since: that one stays.
        let theirs = folder_icon::Place { index: 7, ..blue };
        folder_icon::give(&trip, Some(&theirs)).unwrap();
        undo_now(cx, &explorer, None);
        assert_eq!(icon(), Some(theirs));
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[gpui_kit::test]
    fn redo_has_the_fifty_steps_that_undo_keeps_and_then_says_there_is_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        let told = told_by(cx, &explorer);
        redo_now(cx, &explorer);
        assert_eq!(*told.borrow(), [OpNotice::NothingToRedo]);
        assert_eq!(explorer.read_with(cx, |e, _| e.busy_count()), 0);
        let mut path = PathBuf::from("C:\\a\\1.txt");
        for n in 0..53 {
            let name = format!("name {n}");
            let named = path.with_file_name(&name);
            change(
                cx,
                &explorer,
                FileOp::Rename {
                    path,
                    name: name.into(),
                },
            );
            path = named;
        }
        (0..51).for_each(|_| undo_now(cx, &explorer, None));
        assert!(disk.exists("C:\\a\\name 2") && told.borrow().contains(&OpNotice::NothingToUndo));
        (0..50).for_each(|_| redo_now(cx, &explorer));
        assert!(disk.exists("C:\\a\\name 52"));
        assert_eq!(steps(&told).len(), 100);
        redo_now(cx, &explorer);
        assert_eq!(told.borrow().last(), Some(&OpNotice::NothingToRedo));
    }

    #[gpui_kit::test]
    fn a_redo_that_takes_long_says_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let (disk, explorer, _runner) = explorer_with_b(cx);
        change(cx, &explorer, copy(&["1.txt"]));
        undo_now(cx, &explorer, None);
        let busy = busy_by(cx, &explorer);
        let gate = disk.hold_ops();
        explorer.update(cx, |e, cx| e.redo(cx).detach());
        cx.executor().advance_clock(Duration::from_millis(600));
        cx.run_until_parked();
        let what = Working::Redoing;
        assert!(matches!(&busy.borrow()[..], [BusyEvent::Shown { what: shown, .. }] if *shown == what));
        gate.close();
        cx.run_until_parked();
        assert_eq!(disk.names("C:\\b"), ["1.txt"]);
    }
}
