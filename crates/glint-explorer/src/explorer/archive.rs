//! Archives, disk images and previous versions: Compress to, Extract here, copying out of an archive (the other pane, the
//! clipboard, a drag), opening a file from an archive, mounting a disc image and opening a previous version. What goes into
//! an archive that is there already is in `into_archive.rs`. Each operation is a task that asks the [`Source`]. The heavy part is glint-core's, in a lane per
//! job (the tab's for what goes out of an archive, one of its own otherwise), and the UI thread only awaits. Only
//! Compress refuses items in an archive or a closed folder before it starts, with the matching
//! [`Notice`](super::types::Notice), and the others leave that refusal to glint-core. Slow
//! work tells the person through [`ExplorerEvent::Archive`]: a notice after 400 ms (500 ms for small jobs) with the
//! percent and a Stop button ([`Explorer::stop_archive_work`]), the files core had to leave out, and a failure with its
//! reason. The caller asks for Compress's password, starts the drag of extracted copies
//! ([`start_drag_out`](crate::platform::dragdrop::start_drag_out)) and words the notices, and the doc of each method
//! says what to do with its result.

use super::archive_types::{
    ArchiveFailure, ArchiveNotice, CompressFormat, CompressRequest, Doing, OpenHow, Packed, ProgressSink, Promise,
    Skipped, SkippedVerb, StageProgress, StagePurpose, Staged, Subject,
};
use super::errors::ArchiveError;
use super::into_archive::{DraggedOut, recycle_packed};
use super::model::{Explorer, Seen};
use super::nav::same_item;
use super::open::{could_not_open, open_with};
use super::ops_types::{ArchiveJob, DropAction};
use super::source::{Fut, Source};
use super::types::{ExplorerEvent, Handoff, NavOptions, TabId};
use super::undo_types::{UndoAction, UndoWhat};
use crate::state::settings;
use glint_model::entries::{FileEntry, is_archived, is_closed, is_on_device};
use glint_model::location::Location;
use glint_model::paths::{Keeper, base_name, into_text, is_device_path, parent_path, same_path};
use glint_win::security::secret::Secret;
use gpui_kit::{App, AsyncApp, Context, Task, WeakEntity};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// One archive job in progress.
struct Run {
    /// Its lane in core: the tab's for what goes out of an archive, its own otherwise (core cancels a lane whole).
    lane: String,
    doing: Doing,
    /// Its notice is on screen.
    shown: bool,
    /// The last percent told.
    percent: Option<u8>,
    /// Waits out the delay before the notice shows; dropped (cancelled) when the work ends.
    _timer: Task<()>,
    /// Carries core's progress to the model; dropped when the work ends.
    _progress: Task<()>,
}

/// Which lane a job runs in: core cancels a lane whole, so a Stop must reach only its own job.
#[derive(Clone, Copy)]
pub(super) enum Lane {
    /// The tab's lane, for what goes out of an archive: the newest job in it takes over.
    Tab,
    /// A lane of its own, numbered beside the tab's.
    Own,
}

/// What the archive actions keep in the [`Explorer`]: the jobs running, the drag that is ready and the last one.
#[derive(Default)]
pub(super) struct ArchiveState {
    runs: HashMap<u64, Run>,
    /// Copies extracted for a drag that didn't start (the button came up while they were being made), by the
    /// items' key: the next drag of the same items starts at once.
    ready_drag: Option<(String, Vec<String>)>,
    /// What was dragged last out of a folder in an archive, which doesn't take it back.
    pub dragged: Option<DraggedOut>,
}

impl ArchiveState {
    /// How many archive jobs run now.
    pub(super) fn running(&self) -> usize {
        self.runs.len()
    }

    /// Every running job's id and lane, by id, for a test that checks each job has its own.
    #[cfg(test)]
    pub(super) fn lanes(&self) -> Vec<(u64, String)> {
        let mut lanes: Vec<(u64, String)> = self.runs.iter().map(|(&id, run)| (id, run.lane.clone())).collect();
        lanes.sort();
        lanes
    }
}

/// The items of a drag as one key: their paths in lower case, a line each.
fn drag_key(paths: &[String]) -> String {
    paths.join("\n").to_lowercase()
}

impl Explorer {
    /// A job starts: its notice shows if it is still running after [`Doing::shows_after`]. Pair with
    /// [`Explorer::end_archive_work`]. Returns its id (shared with the busy toasts' numbering), its lane and where
    /// core reports progress to.
    fn begin_archive_work(&mut self, doing: Doing, lane: Lane, cx: &mut Context<Self>) -> (u64, String, ProgressSink) {
        self.ops.busy_seq += 1;
        let id = self.ops.busy_seq;
        let lane = match lane {
            Lane::Tab => self.active_tab_id().to_string(),
            Lane::Own => self.archive_lane(),
        };
        let (sink, stream) = async_channel::unbounded::<StageProgress>();
        let delay = doing.shows_after();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.show_archive_work(id, cx)).ok();
        });
        let progress = cx.spawn(async move |this, cx| {
            while let Ok(progress) = stream.recv().await {
                if this
                    .update(cx, |this, cx| this.archive_progress(id, progress, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.archives.runs.insert(
            id,
            Run {
                lane: lane.clone(),
                doing,
                shown: false,
                percent: None,
                _timer: timer,
                _progress: progress,
            },
        );
        (id, lane, sink)
    }

    /// The lane a job of its own takes: numbered, since the tab's lane is where what goes out of an archive runs and
    /// a newer job there takes over. Core cancels a lane whole, so no other job may hold this one.
    fn archive_lane(&self) -> String {
        let tab = self.active_tab_id();
        let mut n = 1;
        loop {
            let lane = format!("{tab}.{n}");
            if !self.archives.runs.values().any(|run| run.lane == lane) {
                return lane;
            }
            n += 1;
        }
    }

    fn show_archive_work(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(run) = self.archives.runs.get_mut(&id) {
            run.shown = true;
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Shown {
                id,
                doing: run.doing.clone(),
                percent: run.percent,
            }));
        }
    }

    /// Core reported how far a job has come. Only a changed percent is told.
    fn archive_progress(&mut self, id: u64, progress: StageProgress, cx: &mut Context<Self>) {
        let Some(run) = self.archives.runs.get_mut(&id) else {
            return;
        };
        let percent = progress.percent();
        if run.percent == Some(percent) {
            return;
        }
        run.percent = Some(percent);
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Progress {
            id,
            doing: run.doing.clone(),
            percent,
            done: progress.done,
            total: progress.total,
            shown: run.shown,
        }));
    }

    /// The job ended: its notice goes, and the taskbar progress once nothing else runs.
    pub(super) fn end_archive_work(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(run) = self.archives.runs.remove(&id) else {
            return;
        };
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Ended {
            id,
            was_shown: run.shown,
            idle: self.is_idle(),
        }));
    }

    /// The Stop button of an archive notice: the job `id` (from [`ArchiveNotice::Shown`]) stops
    /// and leaves nothing behind. A job that has ended is left alone.
    pub fn stop_archive_work(&mut self, id: u64) {
        if let Some(run) = self.archives.runs.get(&id).filter(|run| run.doing.stoppable()) {
            self.source.cancel_stage(&run.lane);
        }
    }
}

/// What a job of core's made, which tells the files it had to leave out.
pub(super) trait Made {
    fn skipped(&self) -> &[Skipped];
}

impl Made for Staged {
    fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }
}

impl Made for Packed {
    fn skipped(&self) -> &[Skipped] {
        &self.skipped
    }
}

/// Runs `work` as a job with a notice, progress and Stop, then says which files had to be left out and, on
/// failure, why. Resolves the result: `Err(ArchiveError::Cancelled)` when stopped (said by nothing), the
/// reason when it failed (said as `failure`).
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when the job was stopped or the explorer is gone; otherwise what `work` failed with.
pub(super) async fn staging<T: Made>(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    doing: Doing,
    lane: Lane,
    verb: SkippedVerb,
    failure: ArchiveFailure,
    work: impl FnOnce(&dyn Source, &str, ProgressSink) -> Fut<Result<T, ArchiveError>>,
) -> Result<T, ArchiveError> {
    let begun = this.update(cx, |this, cx| {
        let (id, lane, sink) = this.begin_archive_work(doing, lane, cx);
        (this.source.clone(), id, lane, sink)
    });
    let Ok((source, id, lane, sink)) = begun else {
        return Err(ArchiveError::Cancelled);
    };
    let result = work(&*source, &lane, sink).await;
    this.update(cx, |this, cx| {
        this.end_archive_work(id, cx);
        match &result {
            Ok(made) if !made.skipped().is_empty() => {
                cx.emit(ExplorerEvent::Archive(skipped_notice(made.skipped(), verb)));
            }
            Ok(_) | Err(ArchiveError::Cancelled) => {}
            Err(error) => cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
                what: failure,
                message: error.to_string(),
            })),
        }
    })
    .ok();
    result
}

/// A small job with a notice but no progress or Stop, such as opening a file from an archive, mounting, or copying
/// out a version. Resolves what the work did, or `None` when the explorer is gone; a failure is the caller's to say.
pub(super) async fn busy_work<T, E>(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    doing: Doing,
    work: impl FnOnce(&dyn Source) -> Fut<Result<T, E>>,
) -> Option<Result<T, E>> {
    let begun = this.update(cx, |this, cx| {
        let (id, _, _) = this.begin_archive_work(doing, Lane::Tab, cx);
        (this.source.clone(), id)
    });
    let (source, id) = begun.ok()?;
    let result = work(&*source).await;
    this.update(cx, |this, cx| this.end_archive_work(id, cx)).ok();
    Some(result)
}

/// The warning for files core left out: the first three by name, how many more, and the first one's reason.
fn skipped_notice(skipped: &[Skipped], verb: SkippedVerb) -> ArchiveNotice {
    ArchiveNotice::Skipped {
        count: skipped.len(),
        names: skipped.iter().take(3).map(|s| base_name(&s.path).to_string()).collect(),
        more: skipped.len().saturating_sub(3),
        reason: skipped.first().map(|s| s.reason.clone()).unwrap_or_default(),
        verb,
    }
}

/// Extracts `paths` (in an archive) for Windows' file engine to copy or a program to open, with progress once it takes a
/// moment and a Stop button. Those on a phone are copied, which Windows shows and stops. What can't be had is told.
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when the extraction was stopped; otherwise why it failed.
pub(super) async fn extracting(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    paths: Vec<String>,
    purpose: StagePurpose,
) -> Result<Staged, ArchiveError> {
    let subject = Subject::of(&paths);
    let (doing, failure) = if paths.iter().any(|path| is_device_path(path)) {
        (Doing::CopyingOut(subject.clone()), ArchiveFailure::CopyOut(subject))
    } else {
        let doing = Doing::ExtractingFromArchive(subject.clone());
        (doing, ArchiveFailure::Extract(subject))
    };
    // What goes out of an archive shares the tab's lane, where a newer one takes over; a copy into the other pane
    // is a job of its own, so its Stop ends only it.
    let lane = match purpose {
        StagePurpose::Out | StagePurpose::Program => Lane::Tab,
        StagePurpose::Copy => Lane::Own,
    };
    staging(
        this,
        cx,
        doing,
        lane,
        SkippedVerb::Extracted,
        failure,
        move |source, lane, sink| source.stage(paths, purpose, lane, sink),
    )
    .await
}

/// Has the files made that another program offers without a path, for Windows' file engine to copy, with progress once it
/// takes a moment and a Stop button. What can't be had is told.
///
/// # Errors
///
/// [`ArchiveError::Cancelled`] when it was stopped; otherwise why there are none.
pub(super) async fn fetching(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    promise: Promise,
) -> Result<Staged, ArchiveError> {
    let (verb, failure) = match promise {
        Promise::Copied => (SkippedVerb::Pasted, ArchiveFailure::Paste),
        Promise::Dropped => (SkippedVerb::Copied, ArchiveFailure::Drop),
    };
    let doing = Doing::Fetching(promise);
    staging(this, cx, doing, Lane::Own, verb, failure, move |source, lane, sink| {
        source.stage_promised(promise, lane, sink)
    })
    .await
}

/// Removes the staged copies in `folder`: they are done with, whether or not they went. A folder that stays is only disk
/// space.
pub(super) async fn unstage(source: &dyn Source, folder: &str) {
    if let Err(error) = source.unstage(Path::new(folder)).await {
        glint_core::crash::note(format_args!("couldn't remove the staging folder {folder}: {error}"));
    }
}

impl Explorer {
    /// The entries of the paths in the tab, in the order of `paths` (`None` for one the tab doesn't list): its
    /// listing's and a search's results. The paths are text, so an entry whose path isn't valid Unicode is never
    /// found.
    fn entries_for(&self, tab: TabId, paths: &[String]) -> Vec<Option<FileEntry>> {
        let mut found: Vec<Option<FileEntry>> = vec![None; paths.len()];
        let Some(t) = self.tabs.get(&tab) else {
            return found;
        };
        let wanted: HashMap<String, Vec<usize>> = paths.iter().enumerate().fold(HashMap::new(), |mut m, (i, p)| {
            m.entry(p.to_lowercase()).or_default().push(i);
            m
        });
        let listed = t.listing.iter().flat_map(|l| l.entries.iter());
        let searched = t.find.iter().flat_map(|f| f.entries.iter());
        for entry in listed.chain(searched) {
            if let Some(at) = entry.path.to_str().and_then(|path| wanted.get(&path.to_lowercase())) {
                for &i in at {
                    if let Some(slot) = found.get_mut(i) {
                        slot.get_or_insert_with(|| entry.clone());
                    }
                }
            }
        }
        found
    }

    /// The other pane's tab and the folder it shows, when a new archive of `paths` can be made there: only in a folder on a
    /// disk, and in none that is packed itself.
    #[must_use]
    pub fn other_pane_for_archive(&self, paths: &[impl AsRef<Path>]) -> Option<(TabId, String)> {
        let (tab, folder) = self.other_pane_folder()?;
        let is_packed = |path: &Path| folder.ancestors().any(|above| same_item(above, path));
        let takes = matches!(Location::from_path(&folder), Location::Disk(_))
            && !paths.iter().any(|path| is_packed(path.as_ref()));
        // Core takes the folder as text.
        Some((tab, folder.to_str().filter(|_| takes)?.to_owned()))
    }

    /// The tab that shows the folder where a new archive of `paths` is made, and that folder: the one of `beside`, which
    /// they are in, or the other pane's where Settings say so and it can be made there.
    fn new_archive_folder(&self, beside: (TabId, String), paths: &[String], cx: &App) -> (TabId, String) {
        let chosen = settings(cx).archives.in_other_pane;
        let other = chosen.then(|| self.other_pane_for_archive(paths)).flatten();
        other.unwrap_or(beside)
    }

    /// Compress to: `paths` (on disk) into an archive next to them (a zip unless `format` says a 7z or a tar.zst),
    /// named after the first one as Explorer does, then selected and renamed in place like a new folder. A zip or a
    /// 7z can have a `password`, which the caller asks for. Where Settings say so, it is made in the other pane's folder and
    /// selected there, and the originals that it holds whole go to the Recycle Bin. Ctrl+Z brings them back, then takes the
    /// archive away.
    ///
    /// Items in an archive say the archive is read-only; items in a folder Windows keeps closed say
    /// so. Where the archive is made outside the folder on screen, or the person has turned to another item there
    /// meanwhile, [`ArchiveNotice::Compressed`] says so.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn compress(
        &mut self,
        paths: Vec<String>,
        format: CompressFormat,
        password: Option<Secret>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let tab = self.active_tab_id();
        let Some(first_path) = paths.first().cloned() else {
            return Task::ready(());
        };
        let entries = self.entries_for(tab, &paths);
        // An archive file on disk can be compressed; what is inside one can't (core says so too). A path the tab
        // doesn't list is judged by the tab.
        let unlisted = entries.iter().any(Option::is_none);
        if entries.iter().flatten().any(is_archived) || (unlisted && self.archive_of(Some(tab)).is_some()) {
            Self::read_only_notice(cx);
            return Task::ready(());
        }
        if entries.iter().flatten().any(is_closed) {
            self.closed_notice(Some(tab), cx);
            return Task::ready(());
        }
        let folder = parent_path(&first_path);
        if Self::kept_notice(Keeper::of_list(&folder), cx) || Self::device_notice(&[&folder], cx) {
            return Task::ready(());
        }
        let (first_name, first_dir) = match entries.first().and_then(Option::as_ref) {
            Some(first) => (first.name.clone(), first.dir),
            None => (base_name(&first_path).to_string(), false),
        };
        // A name that starts with its only dot (".gitignore") loses all of it and becomes ".zip".
        let stem = if first_dir || !first_name.contains('.') {
            first_name.clone()
        } else {
            first_name
                .rsplit_once('.')
                .map_or_else(|| first_name.clone(), |(stem, _)| stem.to_string())
        };
        let name = format!("{stem}.{}", format.ext());
        let what = if paths.len() == 1 {
            Subject::One(first_name)
        } else {
            Subject::Many(paths.len())
        };
        let (made_in, folder) = self.new_archive_folder((tab, folder), &paths, cx);
        let packing = Packing {
            what,
            seen: self.seen_in(made_in, Path::new(&folder)),
            // One made in the other pane isn't named in place, as the keyboard stays in this one.
            is_named: made_in == tab && settings(cx).naming.new_archives,
            made_in,
            request: CompressRequest {
                paths,
                folder,
                name,
                format,
                password,
                check: settings(cx).archives.deletes_originals,
            },
        };
        cx.spawn(async move |this, cx| pack(&this, cx, packing).await)
    }

    /// Extract here: the archive file at `path` (on disk, not in another archive) into a new folder next to it, named
    /// after it (Explorer's Extract All); a single compressed file (.gz…) comes out as the file itself. Ctrl+Z takes
    /// it back. Shown selected where the archive is; elsewhere, and where the person has turned to another item meanwhile,
    /// [`ArchiveNotice::Extracted`] offers to open it.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn extract_here(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let (tab, began) = (self.active_tab_id(), Instant::now());
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        let subject = Subject::One(name.clone());
        cx.spawn(async move |this, cx| {
            let archive = path.clone();
            let staged = staging(
                &this,
                cx,
                Doing::Extracting(subject.clone()),
                Lane::Own,
                SkippedVerb::Extracted,
                ArchiveFailure::Extract(subject),
                move |source, lane, sink| source.extract_here(&archive, lane, sink),
            )
            .await;
            let Ok(staged) = staged else {
                return;
            };
            // One file out of a .gz is shown where it is; a folder is opened.
            let file = staged.paths.len() == 1 && staged.paths.first().is_some_and(|p| same_path(p, &staged.folder));
            // glint-core names what it made as text.
            let folder = PathBuf::from(&staged.folder);
            let reading = this.update(cx, |this, cx| {
                this.remember_undo(UndoWhat::Extract(name), UndoAction::Recycle(vec![folder.clone()]), cx);
                this.show_again(tab, path.parent()?, vec![folder.clone()], began, cx)
            });
            if let Ok(Some(reading)) = reading {
                reading.await;
            }
            this.update(cx, |this, cx| {
                if !this.is_on(tab, &folder) {
                    let archive = path;
                    cx.emit(ExplorerEvent::Archive(ArchiveNotice::Extracted {
                        archive,
                        folder,
                        file,
                    }));
                }
            })
            .ok();
        })
    }

    /// The Open / Show button of [`ArchiveNotice::Extracted`]: opens the extracted `folder`, or shows a single
    /// extracted file in its folder, selected. Resolves whether it opened.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn show_extracted(&mut self, folder: &Path, file: bool, cx: &mut Context<Self>) -> Task<bool> {
        let location = Location::from_path(folder);
        if file {
            self.navigate_task(location.parent(), NavOptions::default().selecting(folder), cx)
        } else {
            self.navigate_task(location, NavOptions::default(), cx)
        }
    }
}

/// What Compress to makes, and where it shows.
struct Packing {
    request: CompressRequest,
    what: Subject,
    /// The tab that shows the folder where the archive is made, and what it showed then. None when it shows another one.
    made_in: TabId,
    seen: Option<Seen>,
    /// Whether the archive is named in place, like a new folder.
    is_named: bool,
}

/// Makes the archive of [`Explorer::compress`], and deletes the originals that it was checked to hold whole.
async fn pack(this: &WeakEntity<Explorer>, cx: &mut AsyncApp, packing: Packing) {
    let Packing {
        request,
        what,
        made_in,
        seen,
        is_named,
    } = packing;
    let (folder, asked, deletes) = (request.folder.clone(), request.paths.clone(), request.check);
    let asked: Vec<PathBuf> = asked.into_iter().map(PathBuf::from).collect();
    let (doing, failure) = (Doing::Compressing(what.clone()), ArchiveFailure::Compress(what.clone()));
    let work = move |source: &dyn Source, lane: &str, sink| source.compress(request, lane, sink);
    let packed = staging(this, cx, doing, Lane::Own, SkippedVerb::Added, failure, work).await;
    let Ok(Packed { archive, whole, .. }) = packed else {
        return;
    };
    // Core names the archive it made as text.
    let zip = PathBuf::from(archive);
    this.update(cx, |this, cx| {
        let name = into_text(zip.file_name().unwrap_or_default());
        this.remember_undo(UndoWhat::Compress(name), UndoAction::Recycle(vec![zip.clone()]), cx);
    })
    .ok();
    let went = if deletes {
        recycle_packed(this, cx, &asked, whole, &zip).await
    } else {
        Vec::new()
    };
    let showing = this.update(cx, |this, cx| {
        // The folder is named as text like the items.
        this.show_made(made_in, seen, Location::parse(&folder), Some(vec![zip.clone()]), cx)
    });
    let Ok(showing) = showing else {
        return;
    };
    showing.await;
    // Once it is shown: not if the person has moved on meanwhile.
    this.update(cx, |this, cx| {
        let is_there = if is_named {
            this.rename_made(made_in, &zip, cx)
        } else {
            this.is_on(made_in, &zip)
        };
        if !is_there && went.is_empty() {
            cx.emit(ExplorerEvent::Archive(ArchiveNotice::Compressed { what, zip }));
        }
    })
    .ok();
}

impl Explorer {
    /// Does the work [`ExplorerEvent::FromArchive`] asks for: extracts the items, then finishes the job.
    ///
    /// - [`ArchiveJob::CopyTo`]: stages, copies the copies into the other pane's folder through Windows' file engine
    ///   (progress, *Replace or Skip*) and shows them there ([`Explorer::copy_staged`]), then removes the staged
    ///   copies.
    /// - [`ArchiveJob::ToClipboard`]: stages, puts the copies on the clipboard ([`Explorer::copied_staged`]); Glint
    ///   removes them itself once they are off the clipboard.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn run_archive_job(job: ArchiveJob, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| match job {
            ArchiveJob::CopyTo {
                paths,
                target_tab,
                target,
            } => {
                if paths.is_empty() {
                    return;
                }
                let Ok(staged) = extracting(&this, cx, paths, StagePurpose::Copy).await else {
                    return;
                };
                let Ok(source) = this.update(cx, |this, _| this.source.clone()) else {
                    return;
                };
                // The staged copies are named as text.
                let copies = staged.paths.iter().map(PathBuf::from).collect();
                let copying = this.update(cx, |this, cx| match target_tab {
                    Some(tab) => this.copy_staged(copies, tab, target, cx),
                    None => Self::drop_files(copies, &target, DropAction::Copy, cx),
                });
                if let Ok(copying) = copying {
                    copying.await;
                }
                unstage(&*source, &staged.folder).await;
            }
            ArchiveJob::ToClipboard { paths } => {
                if paths.is_empty() {
                    return;
                }
                let Ok(staged) = extracting(&this, cx, paths, StagePurpose::Out).await else {
                    return;
                };
                // The staged copies are named as text.
                let copies = staged.paths.into_iter().map(PathBuf::from).collect();
                if let Ok(setting) = this.update(cx, |this, cx| this.copied_staged(copies, cx)) {
                    setting.await;
                }
            }
        })
    }

    /// Dragging items out of an archive: they are extracted first (Windows' drag carries files), and the copies' paths
    /// come back. The caller then drags them as copies, with
    /// [`start_drag_out`](crate::platform::dragdrop::start_drag_out) and
    /// [`Offer::CopyOnly`](crate::platform::dragdrop::Offer::CopyOnly). If that drag ends
    /// [`DragEnd::Released`](crate::platform::dragdrop::DragEnd::Released) (the button came up while they were being
    /// made), call [`Explorer::drag_released`], and if it fails [`Explorer::drag_failed`]. A big selection can take
    /// longer to extract than the button is held: then the next drag of the same items finds them ready and resolves at
    /// once (unless they are gone meanwhile, when they are extracted again). `Err` is the reason (already told, except
    /// a cancel).
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn drag_from_archive(
        &mut self,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Task<Result<Vec<String>, ArchiveError>> {
        let key = drag_key(&paths);
        let ready = self
            .archives
            .ready_drag
            .take()
            .and_then(|(ready, copies)| (ready == key).then_some(copies));
        let source = self.source.clone();
        let from = paths.first().map(|path| parent_path(path));
        let from = from.filter(|from| paths.iter().all(|path| parent_path(path) == *from));
        cx.spawn(async move |this, cx| {
            let mut copies = ready;
            if let Some(ready) = &copies
                && !source.all_exist(ready.iter().map(PathBuf::from).collect()).await
            {
                copies = None;
            }
            let copies = match copies {
                Some(copies) => copies,
                None => extracting(&this, cx, paths, StagePurpose::Out).await?.paths,
            };
            this.update(cx, |this, _| {
                this.archives.dragged = from.map(|from| DraggedOut {
                    from: from.into(),
                    copies: copies.iter().map(PathBuf::from).collect(),
                });
            })
            .ok();
            Ok(copies)
        })
    }

    /// The drag of the copies [`Explorer::drag_from_archive`] made did not start (the button was already up): they
    /// are kept for the next drag of the same `paths`, and the person is told ([`ArchiveNotice::ReadyToDrag`]).
    pub fn drag_released(&mut self, paths: &[String], copies: Vec<String>, cx: &mut Context<Self>) {
        self.archives.ready_drag = Some((drag_key(paths), copies));
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::ReadyToDrag));
    }

    /// Forgets the copies kept by [`Explorer::drag_released`], once something was unblocked: they have the
    /// "downloaded" mark that their archive had when they were extracted. The next drag extracts them again.
    pub fn forget_ready_drag(&mut self) {
        self.archives.ready_drag = None;
    }

    /// Deletes the copies kept by [`Explorer::drag_released`], when they are of something in `archives`.
    pub(super) fn drop_ready_drag_of(&mut self, archives: &[String], cx: &mut Context<Self>) {
        let is_of_them = |(paths, _): &mut (String, Vec<String>)| {
            let mut paths = paths.lines().map(Location::parse);
            paths.any(|path| archives.iter().any(|archive| path.is_in(archive)))
        };
        let Some((_, copies)) = self.archives.ready_drag.take_if(is_of_them) else {
            return;
        };
        let source = self.source.clone();
        cx.spawn(async move |_, _| {
            for copy in copies {
                unstage(&*source, &copy).await;
            }
        })
        .detach();
    }

    /// The drag of the extracted copies failed: says `Couldn't drag these items` with the message.
    pub fn drag_failed(message: String, cx: &mut Context<Self>) {
        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
            what: ArchiveFailure::Drag,
            message,
        }));
    }
}

impl Explorer {
    /// Opens a file in an archive or on a phone with its app: a read-only temporary copy of it, so changes can't be lost
    /// silently. Failing says `Notice::CouldNotOpenFile`.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_archived(entry: &FileEntry, cx: &mut Context<Self>) -> Task<()> {
        Self::open_archived_with(entry, OpenHow::Default, cx)
    }

    /// "Open with" an app of your choice (or the editor in Settings) for a file in an archive or on a phone: the temporary
    /// copy is opened the way `how` says.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_archived_with(entry: &FileEntry, how: OpenHow, cx: &mut Context<Self>) -> Task<()> {
        // Both kinds of path are text.
        let path = into_text(entry.path.clone());
        let name = entry.name.clone();
        let doing = if is_on_device(entry) {
            Doing::CopyingOut(Subject::One(name))
        } else {
            Doing::ExtractingFile(name)
        };
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let copy = busy_work(&this, cx, doing, move |source| source.extract_file(&from)).await;
            match copy {
                Some(Ok(copy)) => {
                    if let Err(error) = open_with(&this, cx, &copy, &how).await {
                        could_not_open(&this, cx, Path::new(&path), error);
                    }
                }
                // Nothing is said when reading the archive was stopped or the explorer is gone.
                Some(Err(ArchiveError::Cancelled)) | None => {}
                Some(Err(error)) => could_not_open(&this, cx, Path::new(&path), error),
            }
        })
    }

    /// A file in a shadow copy (a previous version), opened as a read-only copy: apps can't open it where it is.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_version_file(path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let doing = Doing::CopyingOut(Subject::One(name));
            let copy = busy_work(&this, cx, doing, move |source| source.version_copy(&from)).await;
            match copy {
                Some(Ok(copy)) => {
                    if let Err(error) = open_with(&this, cx, &copy, &OpenHow::Default).await {
                        could_not_open(&this, cx, &path, error);
                    }
                }
                Some(Err(error)) => could_not_open(&this, cx, &path, error),
                None => {}
            }
        })
    }

    /// Mounts a disc image (.iso, .img, .vhd, .vhdx) as a drive, and opens the new drive in `tab` (the active one by
    /// default) if one is found. Says what it mounted as, or why it couldn't.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn mount_image(&mut self, path: &Path, tab: Option<TabId>, cx: &mut Context<Self>) -> Task<()> {
        let tab = tab.unwrap_or_else(|| self.active_tab_id());
        let path = path.to_path_buf();
        // The name is only shown.
        let name = into_text(path.file_name().unwrap_or_default());
        cx.spawn(async move |this, cx| {
            let from = path.clone();
            let mounted = busy_work(&this, cx, Doing::Mounting(name.clone()), move |source| {
                source.mount_image(&from)
            })
            .await;
            match mounted {
                Some(Ok(drive)) => {
                    // The new drive shows up in This PC and the sidebar.
                    if let Ok(reading) = this.update(cx, Explorer::refresh_drives) {
                        reading.await;
                    }
                    let navigation = this.update(cx, |this, cx| {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Mounted {
                            name,
                            drive: drive.clone(),
                        }));
                        // glint-core names the drive it mounted as text.
                        drive.map(|drive| this.navigate_task(Location::parse(&drive), NavOptions::in_tab(tab), cx))
                    });
                    if let Ok(Some(navigation)) = navigation {
                        navigation.await;
                    }
                }
                Some(Err(error)) => {
                    this.update(cx, |_, cx| {
                        cx.emit(ExplorerEvent::Archive(ArchiveNotice::Failed {
                            what: ArchiveFailure::Mount(name),
                            message: error.to_string(),
                        }));
                    })
                    .ok();
                }
                None => {}
            }
        })
    }

    /// A disc or disk image opens as it does from File Explorer: mounted (and its drive shown here, with no File
    /// Explorer window) when Windows' Mount is its default app, else in the app chosen for it.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn open_disk_image(&mut self, path: &Path, cx: &mut Context<Self>) -> Task<()> {
        let path = path.to_path_buf();
        let asking = self.source.mounts_by_default(&path);
        cx.spawn(async move |this, cx| {
            let mounting = asking.await;
            let task = this.update(cx, |this, cx| {
                if mounting {
                    this.mount_image(&path, None, cx)
                } else {
                    let opening = this.open_file(&path, None, cx);
                    cx.spawn(async move |_, _| {
                        opening.await;
                    })
                }
            });
            if let Ok(task) = task {
                task.await;
            }
        })
    }

    /// Does the work [`ExplorerEvent::Handoff`] hands over: opens a previous version, a disk image or a file in an
    /// archive.
    #[must_use = "dropping the task stops waiting for it; `.detach()` it to let it run"]
    pub fn handoff(&mut self, handoff: Handoff, cx: &mut Context<Self>) -> Task<()> {
        match handoff {
            Handoff::VersionFile(path) => Self::open_version_file(&path, cx),
            Handoff::DiskImage(path) => self.open_disk_image(&path, cx),
            Handoff::ArchivedFile(entry) => Self::open_archived(&entry, cx),
        }
    }
}
