//! [`CoreSource`] is the [`Source`] the app uses, which runs each call through glint-core on core's runtime.

use super::actions_types::{Measured, PinState, QuarterTurn};
use super::archive_types::{
    AddRequest, CompressRequest, OpenHow, Packed, ProgressSink, Promise, StageProgress, StagePurpose, Staged,
};
use super::errors::{
    AccessError, ArchiveError, ClipboardError, CreateError, EjectError, FileOpError, FindError, InsideError,
    MountError, NewMenuError, OpenError, OpenWithError, QueueError, ResolveError, RevealError, ShellError, SizesError,
    VersionError,
};
use super::find_types::{FindOptions, Found, SearchIndex};
use super::folder_icons::Reach;
use super::inside::InsideRequest;
use super::ops_types::{
    ClipboardFiles, ClipboardMode, CopyingInto, FileOp, ItemResult, JobKind, MoveItem, NewItem, NewKind, Performed,
};
use super::source::{DriveList, Effect, Fut, Resolved, Source};
use super::types::{KnownFolder, KnownId, ListError, Listed};
use crate::core_bridge;
use crate::platform::launch;
use crate::unheard::{Unheard, unheard};
use glint_core::access::Access;
use glint_core::archive::{ExtractPurpose, Forgotten};
use glint_core::aware::{self, Lane};
use glint_core::fsx::{Fingerprint, fingerprint};
use glint_core::host::async_runtime::{self, JoinError};
use glint_core::host::ipc::Channel;
use glint_core::host::{AppHandle, Manager as _, Window};
use glint_core::index::Elsewhere;
use glint_core::plugins::{Carried, Step};
use glint_core::recycle::Held;
use glint_core::shell::Mover;
use glint_core::thumbs::FolderIcon;
use glint_core::{links, plugins};
use glint_model::better_names::Told;
use glint_model::covers::{self, Covers};
use glint_model::location::{Location, Moves, Place};
use glint_model::paths::{THIS_PC, into_text};
use glint_win::text::exact_path;
use std::ffi::OsString;
use std::future::ready;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// [`Source`] backed by glint-core.
pub struct CoreSource {
    app: AppHandle,
    /// Searches being ended on a blocking thread: a search started after waits for them, so a late Stop can't
    /// end the new search in the same lane.
    cancels: Arc<Mutex<Vec<async_channel::Receiver<()>>>>,
}

impl CoreSource {
    /// A source for the app handle `core_bridge::init` made (`cx.global::<Core>().app.clone()`).
    #[must_use]
    pub fn new(app: AppHandle) -> Self {
        CoreSource {
            app,
            cancels: Arc::default(),
        }
    }

    /// The window shell dialogs and watchers belong to: the main window, else any.
    fn window(&self) -> Option<Window> {
        core_bridge::main_window_of(&self.app)
    }
}

/// A folder with this many items or more has its rows made on several threads.
const ROWS_ON_THREADS: usize = 4096;

/// core's answer for a folder, as the explorer keeps it: the entries core read become rows directly (each name is
/// moved, not copied; its path, lowercase name and extension are made beside it), a big folder's on several
/// threads. Runs on the thread that read the folder.
fn shape(listing: glint_core::fsx::Listing) -> Listed {
    use glint_core::fsx::Listing;
    use rayon::prelude::*;
    match listing {
        Listing::Folder {
            path,
            entries,
            elapsed,
            from_index,
            archive,
        } => {
            let row = |entry| core_bridge::file_entry(entry, &path, None);
            let rows: Vec<glint_model::entries::FileEntry> = if entries.len() >= ROWS_ON_THREADS {
                entries.into_par_iter().map(row).collect()
            } else {
                entries.into_iter().map(row).collect()
            };
            Listed {
                entries: Arc::from(rows),
                // glint-core names the folder it listed as text.
                path: Location::parse(&path),
                elapsed,
                // glint-core names the archive and the file it is in as text.
                archive: archive.map(|a| glint_model::entries::InArchive {
                    path: Location::parse(&a.path),
                    outer: PathBuf::from(a.outer),
                    format: a.format,
                    entries: a.entries,
                    cached: a.cached,
                    read_ms: a.read_ms,
                }),
                from_index,
            }
        }
        Listing::Items {
            location,
            entries,
            origins,
            elapsed,
        } => {
            let mut origins = origins.into_iter();
            let rows: Vec<glint_model::entries::FileEntry> = entries
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, "", origins.next()))
                .collect();
            Listed {
                entries: Arc::from(rows),
                // glint-core names the place it listed as text.
                path: Location::parse(&location),
                elapsed,
                archive: None,
                from_index: false,
            }
        }
    }
}

impl Source for CoreSource {
    fn list(&self, location: &Location) -> Fut<Result<Listed, ListError>> {
        // glint-core lists a folder, a folder in an archive or a place by its path as text.
        let path = location.text().into_owned();
        let job = async move {
            // Read and made into rows on one blocking thread: one trip there and back.
            glint_core::fsx::list_folder(path, shape).await
        };
        let running = async_runtime::spawn(job);
        Box::pin(async move {
            // Two layers: the core task may panic (outer Err), the folder may not list (inner Err).
            running
                .await
                .unwrap_or_else(|e| Err(ListError::other("", e.to_string())))
        })
    }

    fn stamp(&self, location: &Location) -> Fut<Option<f64>> {
        // glint-core reads a folder's date by its path as text.
        let path = location.text().into_owned();
        // A share that is slow to answer holds the thread it is asked on: not one of the runtime's few workers.
        let running = async_runtime::spawn_blocking(move || glint_core::fsx::folder_stamp(&path).ok());
        Box::pin(async move { running.await.ok().flatten() })
    }

    fn drives(&self) -> Fut<Result<DriveList, JoinError>> {
        let (sender, late) = async_channel::unbounded();
        // Nobody listens any more once there is a newer list.
        let answered = move |late| unheard(sender.try_send(late), Unheard::Left);
        let running = async_runtime::spawn(glint_core::fsx::list_drives(answered));
        Box::pin(async move {
            let drives = running.await??;
            Ok(DriveList { drives, late })
        })
    }

    fn known_folders(&self) -> Fut<Vec<KnownFolder>> {
        let running = async_runtime::spawn_blocking(known_folders);
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn resolve(&self, text: &str) -> Fut<Result<Resolved, ResolveError>> {
        let text = text.to_string();
        let running = async_runtime::spawn(async move {
            let typed = text.clone();
            let place = async_runtime::spawn_blocking(move || launch::typed_path(&typed)).await;
            let path = place.ok().flatten().unwrap_or(text);
            if path == THIS_PC {
                return Ok(None);
            }
            glint_core::fsx::resolve_path(path).await.map(Some)
        });
        Box::pin(async move {
            let Some(found) = running.await?? else {
                return Ok(Resolved::Folder(Location::Place(Place::ThisPc)));
            };
            // glint-core names what it found as text.
            Ok(if found.dir {
                Resolved::Folder(Location::parse(&found.path))
            } else {
                Resolved::File(PathBuf::from(found.path))
            })
        })
    }

    fn open_item(&self, path: &Path) -> Fut<Result<Option<PathBuf>, OpenError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(OpenError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::open_item(window, path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn grant_access(&self, folder: &Path) -> Fut<Result<Access, AccessError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(AccessError::NoWindow) });
        };
        // glint-core asks for a folder named as text.
        let running = async_runtime::spawn(glint_core::access::grant_access(window, into_text(folder)));
        Box::pin(async move { Ok(running.await??) })
    }

    fn watch(&self, folders: Vec<PathBuf>, again: bool) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        // glint-core watches folders named as text.
        let folders = folders.into_iter().map(into_text).collect();
        let watching = glint_core::watch::watch_dirs(window, folders, again);
        // The watchers are core's. A folder that can't be watched only isn't refreshed live (F5 still does), so the
        // failure is noted rather than said.
        async_runtime::spawn(async move {
            if let Err(error) = watching.await {
                glint_core::crash::note(format_args!("a folder on screen isn't refreshed live: {error}"));
            }
        });
        true
    }

    fn file_op(&self, op: FileOp, mover: Mover) -> Fut<Result<Performed, FileOpError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(FileOpError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::file_op(window, core_op(op), mover));
        Box::pin(async move {
            let done = running.await??;
            Ok(Performed {
                completed: done.completed,
                cancelled: done.cancelled,
                items: done
                    .items
                    .into_iter()
                    .map(|item| ItemResult {
                        from: item.from,
                        to: item.to,
                    })
                    .collect(),
                uncarried: done.uncarried,
            })
        })
    }

    fn carry_out(
        &self,
        steps: Vec<(usize, Step)>,
        mover: Mover,
        stop: Arc<AtomicBool>,
        at: Channel<usize>,
    ) -> Fut<Carried> {
        let ended = |why: FileOpError| Carried {
            trouble: Some(why.to_string()),
            ..Carried::default()
        };
        let Some(window) = self.window() else {
            return Box::pin(async move { ended(FileOpError::NoWindow) });
        };
        let running = async_runtime::spawn(async move { plugins::carry_out(window, steps, mover, &stop, &at).await });
        Box::pin(async move { running.await.unwrap_or_else(|error| ended(error.into())) })
    }

    fn queue_add(
        &self,
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        verify: bool,
    ) -> Fut<Result<u64, QueueError>> {
        // The queue takes the paths themselves: a name can hold an unpaired surrogate, which text can't.
        let running = async_runtime::spawn(glint_core::queue::queue_add(
            self.app.clone(),
            kind,
            sources,
            dest,
            verify,
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_set_files(&self, paths: Vec<PathBuf>, mode: ClipboardMode) -> Fut<Result<(), ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_set_files(window, paths, mode));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_get_files(&self) -> Fut<Result<Option<ClipboardFiles>, ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_get_files(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_clear(&self) -> Fut<Result<(), ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::clipboard_clear(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn clipboard_paste_file(&self, folder: &Path) -> Fut<Result<Option<PathBuf>, ClipboardError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(ClipboardError::NoWindow) });
        };
        // glint-core makes the pasted file in a folder given as text, and names it as text.
        let running = async_runtime::spawn(glint_core::shell::clipboard_paste_file(window, into_text(folder)));
        Box::pin(async move { Ok(running.await??.map(PathBuf::from)) })
    }

    fn paste_as_links(&self, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<Result<links::Report, JoinError>> {
        let running = async_runtime::spawn(links::paste_as_links(sources, dest));
        Box::pin(async move { running.await? })
    }

    fn recycle_empty(&self) -> Fut<Result<bool, FileOpError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(FileOpError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::recycle::recycle_empty(window));
        Box::pin(async move { Ok(running.await??) })
    }

    fn recycle_held(&self) -> Fut<Option<Held>> {
        let running = async_runtime::spawn(glint_core::recycle::held());
        Box::pin(async move { running.await.ok()?.ok()? })
    }

    fn create_entry(&self, parent: &Path, name: &str, item: NewItem) -> Fut<Result<PathBuf, CreateError>> {
        // glint-core makes the item in a folder given as text.
        let running = async_runtime::spawn(glint_core::fsx::create_entry(into_text(parent), name.to_string(), item));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn new_kinds(&self) -> Fut<Result<Vec<NewKind>, NewMenuError>> {
        let running = async_runtime::spawn(glint_core::newmenu::new_kinds());
        Box::pin(async move { Ok(running.await??) })
    }

    fn new_file(&self, folder: &Path, ext: &str) -> Fut<Result<Option<PathBuf>, NewMenuError>> {
        // The New menu's files are made in a folder given as text.
        let running = async_runtime::spawn(glint_core::newmenu::new_file(into_text(folder), ext.to_string()));
        Box::pin(async move { Ok(running.await??.map(PathBuf::from)) })
    }

    fn eject(&self, path: &str) -> Fut<Result<(), EjectError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(EjectError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::eject_drive(window, path.into()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn stage(
        &self,
        paths: Vec<String>,
        purpose: StagePurpose,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_stage(
            paths,
            purpose,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn compress(
        &self,
        request: CompressRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_compress(
            request,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn add_to_archive(
        &self,
        request: AddRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_add(
            request,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn extract_here(&self, path: &Path, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>> {
        // Core's archive calls take paths as text.
        let path = into_text(path);
        let running = async_runtime::spawn(glint_core::archive::archive_extract_here(
            path,
            lane.to_string(),
            progress_channel(progress),
        ));
        Box::pin(async move { Ok(running.await??) })
    }

    fn cancel_stage(&self, lane: &str) {
        glint_core::archive::cancel_archive_stage(lane);
    }

    fn forget_passwords(&self, shown: &[String], unused: Duration) -> Forgotten {
        glint_core::archive::forget_passwords(shown, unused)
    }

    fn idle(&self) -> Duration {
        glint_win::input::idle()
    }

    fn clipboard_promises(&self) -> bool {
        glint_core::archive::clipboard_promises()
    }

    fn stage_promised(
        &self,
        promise: Promise,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let (lane, channel) = (lane.to_string(), progress_channel(progress));
        let running = match promise {
            Promise::Copied => async_runtime::spawn(glint_core::archive::clipboard_stage(lane, channel)),
            Promise::Dropped => async_runtime::spawn(glint_core::archive::dropped_stage(lane, channel)),
        };
        Box::pin(async move { Ok(running.await??) })
    }

    fn is_staged(&self, path: &Path) -> bool {
        glint_core::archive::is_staged(path)
    }

    fn unstage(&self, folder: &Path) -> Fut<Result<(), ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_unstage(folder.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn extract_file(&self, path: &str) -> Fut<Result<PathBuf, ArchiveError>> {
        let running = async_runtime::spawn(glint_core::archive::archive_extract(
            path.to_string(),
            ExtractPurpose::Open,
        ));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn mount_image(&self, path: &Path) -> Fut<Result<Option<String>, MountError>> {
        let Some(window) = self.window() else {
            return Box::pin(async { Err(MountError::NoWindow) });
        };
        let running = async_runtime::spawn(glint_core::shell::mount_disk_image(window, path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn mounts_by_default(&self, path: &Path) -> Fut<bool> {
        let running = core_bridge::call(glint_core::shell::mounts_by_default(path.to_path_buf()));
        Box::pin(async move { running.await.unwrap_or(false) })
    }

    fn version_copy(&self, path: &Path) -> Fut<Result<PathBuf, VersionError>> {
        let running = async_runtime::spawn(glint_core::versions::version_copy(path.to_path_buf()));
        Box::pin(async move { Ok(PathBuf::from(running.await??)) })
    }

    fn all_exist(&self, paths: Vec<PathBuf>) -> Fut<bool> {
        let running = async_runtime::spawn_blocking(move || paths.iter().all(|path| exact_path(path).exists()));
        Box::pin(async move { running.await.unwrap_or(false) })
    }

    fn missing(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>> {
        let running = async_runtime::spawn_blocking(move || glint_core::fsx::gone(paths));
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn elsewhere(&self, path: PathBuf) -> Fut<Option<Elsewhere>> {
        let running = async_runtime::spawn(glint_core::index::elsewhere(path));
        Box::pin(async move { running.await.ok().flatten() })
    }

    fn folders_among(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>> {
        let running = async_runtime::spawn(async move {
            let texts = paths.iter().map(into_text).collect();
            let awake = glint_core::fsx::are_awake(texts).await.unwrap_or_default();
            let awake = paths.into_iter().zip(awake);
            let awake: Vec<_> = awake.filter_map(|(path, awake)| awake.then_some(path)).collect();
            let is_folder = |path: &PathBuf| std::fs::metadata(exact_path(path)).is_ok_and(|found| found.is_dir());
            let looking = async_runtime::spawn_blocking(move || awake.into_iter().filter(is_folder).collect());
            looking.await.unwrap_or_default()
        });
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn fingerprints(&self, paths: Vec<PathBuf>) -> Fut<Vec<Option<Fingerprint>>> {
        let running = async_runtime::spawn_blocking(move || paths.iter().map(|path| fingerprint(path)).collect());
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn open_with(&self, path: &Path, how: &OpenHow) -> Fut<Result<(), OpenWithError>> {
        match how {
            OpenHow::Default => {
                let opening = self.open_item(path);
                Box::pin(async move { opening.await.map(drop).map_err(OpenWithError::Open) })
            }
            OpenHow::Picker => {
                let Some(window) = self.window() else {
                    return Box::pin(async { Err(OpenWithError::NoWindow) });
                };
                let running = async_runtime::spawn(glint_core::shell::open_with(window, path.to_path_buf()));
                Box::pin(async move { Ok(running.await??) })
            }
            // The program starts on a blocking thread; it isn't waited for.
            OpenHow::Editor(editor) | OpenHow::EditorAt { editor, .. } => {
                let editor = editor.clone();
                let args: Vec<OsString> = match how {
                    // The program is known by its name, read as text; the file keeps its own units.
                    OpenHow::EditorAt { line, .. } => {
                        glint_model::editor::editor_args(&into_text(&editor), path, *line)
                    }
                    _ => vec![path.as_os_str().to_owned()],
                };
                let file = path.to_path_buf();
                let running = async_runtime::spawn_blocking(move || {
                    std::process::Command::new(&editor).args(&args).spawn()?;
                    // The program has the file, which Recent lists from now on.
                    glint_core::recent::used(&[file]);
                    Ok(())
                });
                Box::pin(async move { running.await?.map_err(OpenWithError::Editor) })
            }
        }
    }

    fn find(
        &self,
        lane: &str,
        roots: Vec<String>,
        query: String,
        options: FindOptions,
    ) -> Fut<Result<async_channel::Receiver<Found>, FindError>> {
        let (sender, receiver) = async_channel::unbounded::<Found>();
        // Runs on core's search thread, so rows are made there, never on the UI thread.
        let channel = Channel::new(move |event| {
            sender
                .try_send(found_from(event))
                .map_err(|_| glint_core::host::Error::Gone)
        });
        let waits = std::mem::take(&mut *self.cancels.lock().unwrap_or_else(PoisonError::into_inner));
        let (app, lane) = (self.app.clone(), lane.to_string());
        let running = async_runtime::spawn(async move {
            for wait in waits {
                // Closed, with nothing sent, when that search's end is done.
                while wait.recv().await.is_ok() {}
            }
            let state = app.try_state::<glint_core::AppState>().ok_or(FindError::NotReady)?;
            let options = glint_core::find::FindOptions {
                hidden: options.hidden,
                respect_ignore: options.respect_ignore,
                exclude: options.exclude,
                max_results: options.max_results,
                index: glint_core::find::IndexOptions {
                    fuzzy: options.matching.fuzzy,
                    rank: options.matching.rank,
                    marks: options.matching.marks,
                },
            };
            glint_core::find::find_files(&state, roots, query, options, channel, lane).map_err(FindError::from)
        });
        Box::pin(async move {
            running.await??;
            Ok(receiver)
        })
    }

    fn cancel_find(&self, lane: &str) {
        let (done, wait) = async_channel::bounded::<()>(1);
        {
            let mut cancels = self.cancels.lock().unwrap_or_else(PoisonError::into_inner);
            cancels.retain(|w| !w.is_closed());
            cancels.push(wait);
        }
        let (app, lane) = (self.app.clone(), lane.to_string());
        // Ending a search kills fd's process: not on the UI thread.
        async_runtime::spawn_blocking(move || {
            if let Some(state) = app.try_state::<glint_core::AppState>() {
                glint_core::find::cancel_find(&state, &lane);
            }
            drop(done);
        });
    }

    fn inside_start(&self, request: InsideRequest) -> Fut<Result<(), InsideError>> {
        let Some(window) = self.window() else {
            return Box::pin(ready(Err(InsideError::NoWindow)));
        };
        let Some(state) = self.app.try_state::<glint_core::AppState>() else {
            return Box::pin(ready(Err(InsideError::NotReady)));
        };
        let search = glint_core::TextSearch {
            query: request.query,
            path: request.path,
            matching: request.matching,
            text: request.text,
            documents: request.documents,
            exclusions: request.exclusions,
            hidden: request.hidden,
            everything: request.everything,
        };
        let starting = glint_core::run_text_search(window, search, request.id, request.max_results, &state);
        Box::pin(async move { Ok(starting.await?) })
    }

    fn inside_cancel(&self) {
        if let Some(state) = self.app.try_state::<glint_core::AppState>() {
            glint_core::cancel_search(&state);
        }
    }

    fn entries_of(&self, paths: Vec<PathBuf>) -> Fut<Vec<glint_model::entries::FileEntry>> {
        let running = async_runtime::spawn_blocking(move || {
            paths
                .iter()
                .map(|path| {
                    let entry = glint_core::fsx::entry_for_path(path, false);
                    glint_model::entries::with_details(
                        glint_model::entries::RawEntry {
                            name: entry.name,
                            path: entry.path,
                            dir: entry.dir,
                            size: entry.size,
                            modified: entry.modified,
                            attrs: entry.attrs,
                            ..Default::default()
                        },
                        "",
                    )
                })
                .collect::<Vec<_>>()
        });
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn folder_icon(&self, folder: &Path, reach: Reach) -> Fut<io::Result<Option<FolderIcon>>> {
        let is_far = folder.to_str().is_some_and(glint_core::fsx::on_other_computer);
        let folder = folder.to_path_buf();
        if is_far {
            return Box::pin(async move {
                if reach < Reach::Anywhere {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                let path = folder.clone();
                let found = glint_core::fsx::look_far(&folder, move || Some(FolderIcon::of(&path))).await;
                found.unwrap_or_else(|| Err(io::ErrorKind::TimedOut.into()))
            });
        }
        let finding = looked_for(Lane::Now, move || {
            if reach < Reach::Anywhere && !folder.to_str().is_none_or(glint_core::fsx::is_awake) {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            FolderIcon::of(&folder)
        });
        Box::pin(async move { finding.await.unwrap_or_else(|| Err(io::ErrorKind::Other.into())) })
    }

    fn covers(&self, folder: &Path) -> Fut<Covers> {
        let path = folder.to_path_buf();
        let look = move || {
            // A folder that can't be read shows nothing of what is in it.
            let first = glint_core::fsx::read_some(&path, covers::LOOKED_AT).unwrap_or_default();
            let rows = first
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, &path, None));
            covers::covers(rows)
        };
        if folder.to_str().is_some_and(glint_core::fsx::on_other_computer) {
            let folder = folder.to_path_buf();
            return Box::pin(async move { glint_core::fsx::look_far(&folder, look).await });
        }
        let finding = looked_for(Lane::Quiet, look);
        Box::pin(async move { finding.await.unwrap_or_default() })
    }

    fn told(&self, path: &Path) -> Fut<Told> {
        // It goes with the future, which tells the reading that nobody waits for it any more.
        let waiting = Arc::new(());
        let waited_for = Arc::downgrade(&waiting);
        let goes_on = move || waited_for.strong_count() > 0;
        let running = async_runtime::spawn(glint_core::told::told(path.to_path_buf(), goes_on));
        Box::pin(async move {
            let told = running.await.unwrap_or_default();
            drop(waiting);
            told
        })
    }

    fn search_index(&self) -> Fut<Option<SearchIndex>> {
        let running = core_bridge::call(glint_core::index::index_status());
        Box::pin(async move {
            let info = running.await.ok()?;
            let on = info.state == glint_core::index::IndexState::On;
            Some(SearchIndex {
                on,
                can_turn_on: glint_core::index::can_change()
                    && matches!(
                        info.state,
                        glint_core::index::IndexState::Off | glint_core::index::IndexState::Stopped
                    ),
                outdated: SearchIndex::outdated_by(on, info.version.as_deref(), info.app_version),
                ready: info
                    .volumes
                    .iter()
                    .filter(|v| v.state == glint_core::index::VolumeState::Ready)
                    .map(|v| v.volume.to_uppercase())
                    .collect(),
            })
        })
    }

    fn reveal(&self, paths: Vec<PathBuf>) -> Fut<Result<(), RevealError>> {
        let running = async_runtime::spawn_blocking(move || super::shell_win::reveal(&paths));
        Box::pin(async move { running.await? })
    }

    fn forget_recent(&self, paths: Vec<String>) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::recent::recent_forget(paths));
        Box::pin(async move { Ok(running.await??) })
    }

    fn keep_recent(&self, on: bool) {
        glint_core::recent::keep(on);
    }

    fn want_on_disk(&self, on: bool) {
        glint_core::fsx::want_on_disk(on);
    }

    fn count_recent(&self) -> Fut<usize> {
        let running = async_runtime::spawn_blocking(glint_core::recent::count);
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn recent_follows(&self, moves: Moves) -> Fut<()> {
        let running = async_runtime::spawn_blocking(move || glint_core::recent::follow(&moves));
        Box::pin(async move { running.await.unwrap_or_default() })
    }

    fn clear_recent(&self) -> Fut<io::Result<Vec<u8>>> {
        let running = async_runtime::spawn_blocking(glint_core::recent::clear);
        Box::pin(async move { running.await.map_err(io::Error::other)? })
    }

    fn restore_recent(&self, held: Vec<u8>) -> Fut<io::Result<()>> {
        let running = async_runtime::spawn_blocking(move || glint_core::recent::put_back(&held));
        Box::pin(async move { running.await.map_err(io::Error::other)? })
    }

    fn set_wallpaper(&self, path: &Path) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::set_desktop_wallpaper(path.to_path_buf()));
        Box::pin(async move { Ok(running.await??) })
    }

    fn rotate_image(&self, path: &Path, turn: QuarterTurn) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::rotate_image(path.to_path_buf(), turn));
        Box::pin(async move { Ok(running.await??) })
    }

    fn set_cloud_pin(&self, paths: Vec<PathBuf>, state: PinState) -> Fut<Result<(), ShellError>> {
        let running = async_runtime::spawn(glint_core::shell::set_cloud_pin(paths, state));
        Box::pin(async move { Ok(running.await??) })
    }

    fn folder_sizes(&self, path: &str, lane: &str, index_only: bool) -> Fut<Result<Measured, SizesError>> {
        let (app, path, lane) = (self.app.clone(), path.to_string(), lane.to_string());
        let running = async_runtime::spawn(async move {
            let state = app.try_state::<glint_core::AppState>().ok_or(SizesError::NotReady)?;
            glint_core::sizes::folder_sizes(state, path, Some(index_only), lane)
                .await
                .map_err(SizesError::from)
        });
        Box::pin(async move {
            let found = running.await??;
            Ok(Measured {
                total: found.total,
                sizes: found.sizes,
                on_disk: found.on_disk,
                elapsed: found.elapsed,
                engine: found.engine.to_string(),
            })
        })
    }

    fn cancel_folder_sizes(&self, lane: &str) {
        let (app, lane) = (self.app.clone(), lane.to_string());
        // Ending the sizing worker's process is not for the UI thread.
        async_runtime::spawn_blocking(move || {
            if let Some(state) = app.try_state::<glint_core::AppState>() {
                glint_core::sizes::cancel_folder_sizes(&state, &lane);
            }
        });
    }

    fn effect(&self, effect: Effect) {
        match effect {
            Effect::ReportFolder(path) => glint_core::dialogs::report_folder(path),
            // Writes a small file: not on the UI thread.
            Effect::StartupHint(paths) => {
                async_runtime::spawn_blocking(move || glint_core::startup::startup_hint(paths));
            }
            Effect::BenchFirstFolder => glint_core::startup::bench_first_folder(&self.app),
        }
    }
}

/// Has `look` run in `lane`, now, unless nobody waits any more for what it finds when its turn comes: its future was dropped,
/// as when a folder was scrolled past. `None` when it couldn't be run.
fn looked_for<T: Send + 'static>(
    lane: Lane,
    look: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> + 'static {
    let (found, finding) = async_channel::bounded(1);
    aware::pool::spawn(lane, move || {
        if !found.is_closed() {
            let _ = found.try_send(look());
        }
    });
    async move { finding.recv().await.ok() }
}

/// A channel core's staging work reports to: only a changed percent is passed on (core reports often).
fn progress_channel(sink: ProgressSink) -> Channel<StageProgress> {
    let last = std::sync::atomic::AtomicI64::new(-1);
    Channel::new(move |progress: StageProgress| {
        let percent = i64::from(progress.percent());
        if last.swap(percent, std::sync::atomic::Ordering::Relaxed) != percent {
            // Core keeps going and finishes on its own when the work was left.
            unheard(sink.try_send(progress), Unheard::Left);
        }
        Ok(())
    })
}

/// What core's search said, as a [`Found`].
fn found_from(event: glint_core::find::FindEvent) -> Found {
    use glint_core::find::FindEvent;
    match event {
        FindEvent::Started { engine } => Found::Started { engine },
        FindEvent::Found(entries) => Found::Entries(
            entries
                .into_iter()
                .map(|entry| core_bridge::file_entry(entry, "", None))
                .collect(),
        ),
        FindEvent::Marked(marked) => Found::Marked(marked),
        FindEvent::Error(error) => Found::Error(error),
        FindEvent::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        } => Found::Finished {
            count,
            elapsed,
            limited,
            fuzzy,
        },
    }
}

/// A file operation as glint-core takes it.
fn core_op(op: FileOp) -> glint_core::shell::FileOp {
    use glint_core::shell::{Back, FileOp as Core};
    let back = |items: Vec<MoveItem>| -> Vec<Back> {
        items
            .into_iter()
            .map(|item| Back {
                path: item.path,
                folder: item.folder,
                name: item.name,
            })
            .collect()
    };
    match op {
        FileOp::Copy { sources, dest } => Core::Copy { sources, dest },
        FileOp::Move { sources, dest } => Core::Move { sources, dest },
        FileOp::Delete { paths, how, confirm } => Core::Delete { paths, how, confirm },
        FileOp::Rename { path, name } => Core::Rename { path, name },
        FileOp::MoveBack { items } => Core::MoveBack { items: back(items) },
        FileOp::Restore { items, taken } => Core::Restore {
            items: back(items),
            taken,
        },
        FileOp::Purge { paths } => Core::Purge { paths },
        FileOp::CopyInto { items, by } => match by {
            CopyingInto::Sync => Core::Sync { items: back(items) },
            CopyingInto::Paste => Core::CopyInto { items: back(items) },
        },
    }
}

/// Home, Desktop, Documents, Downloads, Pictures, Music and Videos as Windows has them for this account, those that
/// exist, without a trailing separator.
fn known_folders() -> Vec<KnownFolder> {
    use glint_win::shell::KnownFolder as Windows;
    let wanted = [
        (KnownId::Home, Windows::Profile),
        (KnownId::Desktop, Windows::Desktop),
        (KnownId::Documents, Windows::Documents),
        (KnownId::Downloads, Windows::Downloads),
        (KnownId::Pictures, Windows::Pictures),
        (KnownId::Music, Windows::Music),
        (KnownId::Videos, Windows::Videos),
    ];
    wanted
        .into_iter()
        .filter_map(|(id, folder)| known_folder(id, &folder.path().ok()?))
        .collect()
}

/// The known folder `id` at `path`, without its closing separators, or `None` when nothing is left. Every unit of a
/// path that isn't valid Unicode is kept.
fn known_folder(id: KnownId, path: &Path) -> Option<KnownFolder> {
    use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
    let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
    while units
        .last()
        .is_some_and(|&unit| unit == u16::from(b'\\') || unit == u16::from(b'/'))
    {
        units.pop();
    }
    (!units.is_empty()).then(|| KnownFolder {
        id,
        name: id.name(),
        path: PathBuf::from(OsString::from_wide(&units)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::fsx::{Entry, InArchive, Listing};
    use glint_model::entries::OnDisk;
    use glint_model::location::Place;

    fn entry(name: &str, dir: bool, size: u64, attrs: u32) -> Entry {
        Entry {
            name: name.into(),
            dir,
            size,
            modified: 1_700_000_000_000,
            attrs,
            ..Entry::default()
        }
    }

    fn folder(path: &str, entries: Vec<Entry>) -> Listing {
        in_place(path, entries, None)
    }

    fn in_place(path: &str, entries: Vec<Entry>, archive: Option<InArchive>) -> Listing {
        Listing::Folder {
            path: path.to_string(),
            entries,
            elapsed: 2.5,
            from_index: false,
            archive,
        }
    }

    #[test]
    fn a_known_folder_loses_its_closing_separators_and_keeps_every_unit() {
        use std::os::windows::ffi::OsStringExt as _;
        let mut units: Vec<u16> = r"C:\Users\a".encode_utf16().collect();
        // An unpaired surrogate, which text can't hold.
        units.push(0xD800);
        let folder = PathBuf::from(OsString::from_wide(&units));
        units.extend(r"\/".encode_utf16());
        let known = known_folder(KnownId::Home, Path::new(&OsString::from_wide(&units)));
        assert_eq!(known.map(|k| k.path), Some(folder));
        assert_eq!(
            known_folder(KnownId::Desktop, Path::new(r"C:\Users\a\Desktop\")).map(|k| k.path),
            Some(PathBuf::from(r"C:\Users\a\Desktop"))
        );
        assert_eq!(known_folder(KnownId::Music, Path::new(r"\\")), None);
    }

    /// Core's entries become rows as they are: paths joined to the folder, lowercase names, extensions and the
    /// directory bit made beside them, whatever the names hold.
    #[test]
    fn a_folders_entries_become_rows() {
        let taken_up = Entry {
            on_disk: OnDisk::of(8_192),
            ..entry("Report.PDF", false, 5_000, 0x20)
        };
        let entries = vec![
            entry("Sub Folder", true, 0, 0),
            taken_up,
            entry(".gitignore", false, 12, 0x2),
            entry("تقرير \u{1F600}.TXT", false, 7, 0),
            entry("no extension", false, 1, 0),
        ];
        let shaped = shape(folder("C:\\Work", entries));
        assert_eq!(shaped.path, Location::parse("C:\\Work"));
        assert_eq!((shaped.elapsed, shaped.from_index), (2.5, false));
        assert!(shaped.archive.is_none());
        let names: Vec<_> = shaped
            .entries
            .iter()
            .map(|e| (e.path.to_str(), e.lower.as_str(), e.ext()))
            .collect();
        assert_eq!(
            names,
            [
                (Some("C:\\Work\\Sub Folder"), "sub folder", ""),
                (Some("C:\\Work\\Report.PDF"), "report.pdf", "pdf"),
                (Some("C:\\Work\\.gitignore"), ".gitignore", ""),
                (Some("C:\\Work\\تقرير \u{1F600}.TXT"), "تقرير \u{1F600}.txt", "txt"),
                (Some("C:\\Work\\no extension"), "no extension", ""),
            ]
        );
        // What the interface reads of them.
        assert!(shaped.entries[0].dir && shaped.entries[0].attrs & glint_model::entries::attr::DIRECTORY != 0);
        assert_eq!(
            (
                shaped.entries[1].size,
                shaped.entries[1].attrs,
                shaped.entries[1].modified
            ),
            (5_000, 0x20, 1_700_000_000_000)
        );
        assert_eq!(shaped.entries[2].attrs, 0x2);
        // What is taken up on the disk, where the listing says it.
        assert_eq!(shaped.entries[1].on_disk.bytes(), Some(8_192));
        assert_eq!(shaped.entries[3].on_disk, OnDisk::UNKNOWN);
    }

    #[test]
    fn a_big_folders_rows_are_made_on_several_threads_and_stay_in_order() {
        let count = ROWS_ON_THREADS + 500;
        let entries: Vec<Entry> = (0..count)
            .map(|i| entry(&format!("file{i:05}.txt"), false, i as u64, 0))
            .collect();
        let shaped = shape(Listing::Folder {
            path: "C:\\Big".to_string(),
            entries,
            elapsed: 0.0,
            from_index: true,
            archive: None,
        });
        assert_eq!(shaped.entries.len(), count);
        assert!(shaped.from_index);
        assert!(
            shaped
                .entries
                .iter()
                .enumerate()
                .all(|(i, row)| row.size == i as u64 && row.name == format!("file{i:05}.txt"))
        );
    }

    #[test]
    fn a_folder_in_an_archive_says_so() {
        let archive = InArchive {
            path: "C:\\a.zip".into(),
            outer: "C:\\a.zip".into(),
            format: "zip",
            entries: 7,
            cached: true,
            read_ms: 0.0,
        };
        let shaped = shape(in_place(
            "C:\\a.zip\\docs",
            vec![entry("inside.txt", false, 3, 0)],
            Some(archive),
        ));
        assert_eq!(shaped.entries[0].path.as_os_str(), "C:\\a.zip\\docs\\inside.txt");
        let archive = shaped.archive.expect("in an archive");
        assert_eq!(
            (
                archive.path,
                archive.outer,
                archive.format,
                archive.entries,
                archive.cached
            ),
            (Location::parse("C:\\a.zip"), PathBuf::from("C:\\a.zip"), "zip", 7, true)
        );
    }

    /// The Recycle Bin's items keep their own paths, and each says where it was deleted from.
    #[test]
    fn items_keep_their_own_paths_and_where_they_came_from() {
        let item = |name: &str, path: &str| Entry {
            path: Some(path.into()),
            ..entry(name, false, 1, 0)
        };
        let shaped = shape(Listing::Items {
            location: glint_core::recycle::PLACE.to_string(),
            entries: vec![
                item("budget.xlsx", "C:\\$Recycle.Bin\\S-1\\$RQ2.xlsx"),
                item("ملاحظات.txt", "D:\\$Recycle.Bin\\S-1\\$R7A.txt"),
            ],
            origins: vec!["C:\\Users\\me\\Désktop".into(), "D:\\Notes".into()],
            elapsed: 0.5,
        });
        assert_eq!(shaped.path, Location::Place(Place::RecycleBin));
        let rows: Vec<_> = shaped
            .entries
            .iter()
            .map(|e| {
                (
                    e.name.as_str(),
                    e.path.to_str(),
                    e.origin.as_deref().and_then(|origin| origin.to_str()),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (
                    "budget.xlsx",
                    Some("C:\\$Recycle.Bin\\S-1\\$RQ2.xlsx"),
                    Some("C:\\Users\\me\\Désktop")
                ),
                ("ملاحظات.txt", Some("D:\\$Recycle.Bin\\S-1\\$R7A.txt"), Some("D:\\Notes")),
            ]
        );
        assert_eq!(shaped.entries[1].ext(), "txt");
    }

    #[test]
    fn a_search_sends_rows_with_their_own_paths() {
        use glint_core::find::FindEvent;
        let found = found_from(FindEvent::Found(vec![Entry {
            path: Some("C:\\z\\Note.MD".into()),
            ..entry("Note.MD", false, 9, 0)
        }]));
        let Found::Entries(rows) = found else { panic!("rows") };
        assert_eq!((rows[0].path.to_str(), rows[0].ext()), (Some("C:\\z\\Note.MD"), "md"));
        assert!(matches!(
            found_from(FindEvent::Started {
                engine: glint_core::find::Engine::Index
            }),
            Found::Started {
                engine: glint_core::find::Engine::Index
            }
        ));
    }
}
