//! The [`Source`] the explorer reads the fake disk through.

use super::STAGE_ROOT;
use super::actions::{sizes_failure, tree_size};
use super::archives::{add, archive_failure, archive_refusal, contents_of, pack, send_progress, wait_stage};
use super::operations::{
    DiskError, apply, as_operation, copy_tree, entry_of, is_away, make_numbered, own_name, remove_tree, taken,
};
use super::search::walk;
use super::{
    BIN_STORE, FakeDisk, FindCall, Folder, OPEN_ROOT, SizeCall, StageCall, State, VERSION_ROOT, core_error,
    empty_folder, failure, held_and_stopped, key,
};
use crate::explorer::actions_types::{Measured, PinState, QuarterTurn};
use crate::explorer::archive_types::{
    AddRequest, CompressRequest, OpenHow, Packed, ProgressSink, Promise, Skipped, StagePurpose, Staged,
};
use crate::explorer::errors::{
    AccessError, ArchiveError, ClipboardError, CreateError, EjectError, FileOpError, FindError, InsideError,
    MountError, NewMenuError, OpenError, OpenWithError, QueueError, ResolveError, RevealError, ShellError, SizesError,
    VersionError,
};
use crate::explorer::everything::Beside;
use crate::explorer::find_types::{FindOptions, Found, SearchIndex};
use crate::explorer::folder_icons::Reach;
use crate::explorer::nav::same_item;
use crate::explorer::ops_types::{ClipboardFiles, ClipboardMode, FileOp, JobKind, NewItem, NewKind, Performed};
use crate::explorer::source::{DriveList, Effect, Fut, Resolved, Source};
use crate::explorer::types::{Drive, DriveKind, KnownFolder, ListError, ListKind, Listed};
use glint_core::access::Access;
use glint_core::archive::Forgotten;
use glint_core::fsx::Fingerprint;
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_core::index::Elsewhere;
use glint_core::plugins::{Carried, Step};
use glint_core::recycle::Held;
use glint_core::shell::{Done, Mover, WindowsError};
use glint_core::thumbs::FolderIcon;
use glint_model::better_names::Told;
use glint_model::covers::{Covers, covers};
use glint_model::entries::FileEntry;
use glint_model::location::{Location, Moves};
use glint_model::paths::{RECYCLE_BIN, into_text, parent_path};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use windows::Win32::Foundation::E_FAIL;

impl Source for FakeDisk {
    fn list(&self, location: &Location) -> Fut<Result<Listed, ListError>> {
        let state = self.state.clone();
        let location = location.clone();
        // The fake files its folders, and notes what was listed, by their paths as text.
        let path = location.text().into_owned();
        Box::pin(async move {
            let gate = state.borrow().gates.get(&key(&path)).cloned();
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            let mut state = state.borrow_mut();
            state.listed.push(path.clone());
            match state.folders.get(&key(&path)) {
                Some(Folder {
                    failure: Some((kind, message)),
                    ..
                }) => Err(ListError {
                    kind: *kind,
                    message: message.clone(),
                    path: path.clone(),
                    remote: false,
                }),
                Some(Folder {
                    trouble: Some(trouble), ..
                }) => Err(ListError {
                    kind: ListKind::Share(*trouble),
                    message: format!("{trouble:?}"),
                    path: path.clone(),
                    remote: true,
                }),
                Some(folder) if folder.denied => Err(ListError {
                    kind: ListKind::Denied,
                    message: "Access is denied".into(),
                    path: path.clone(),
                    remote: false,
                }),
                Some(folder) => Ok(Listed {
                    path: location,
                    entries: Arc::from(folder.entries.clone()),
                    elapsed: 1.5,
                    archive: folder.archive.clone(),
                    from_index: folder.from_index,
                }),
                None => Err(ListError {
                    kind: ListKind::Gone,
                    ..ListError::other(&path, "The system cannot find the path specified")
                }),
            }
        })
    }

    fn stamp(&self, location: &Location) -> Fut<Option<f64>> {
        let state = self.state.clone();
        let path = location.text().into_owned();
        Box::pin(async move { state.borrow().folders.get(&key(&path)).map(|f| f.stamp) })
    }

    fn drives(&self) -> Fut<Result<DriveList, JoinError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let gate = state.borrow().drives_gate.clone();
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            let state = state.borrow();
            let late = state.late_drives.clone();
            Ok(DriveList {
                drives: state.drives.clone(),
                late: late.unwrap_or_else(|| async_channel::unbounded().1),
            })
        })
    }

    fn known_folders(&self) -> Fut<Vec<KnownFolder>> {
        let known = self.state.borrow().known.clone();
        Box::pin(async move { known })
    }

    fn resolve(&self, text: &str) -> Fut<Result<Resolved, ResolveError>> {
        // As it is written when that is there, and else without the spaces around it, as core does.
        let state = self.state.borrow();
        let found = state
            .resolves
            .get(text)
            .or_else(|| state.resolves.get(text.trim()))
            .cloned();
        let text = text.to_string();
        Box::pin(async move { found.ok_or_else(|| glint_core::fsx::Error::NotFound(text).into()) })
    }

    fn open_item(&self, path: &Path) -> Fut<Result<Option<PathBuf>, OpenError>> {
        let found = self.state.borrow().opens.get(path).cloned();
        Box::pin(async move { found.ok_or_else(|| OpenError::Shell(core_error("no app opens it".to_string()))) })
    }

    fn grant_access(&self, folder: &Path) -> Fut<Result<Access, AccessError>> {
        let state = self.state.clone();
        let path = folder.to_path_buf();
        Box::pin(async move {
            // Granting makes the folder open.
            if let Some(folder) = state.borrow_mut().folders.get_mut(&key(&path)) {
                folder.denied = false;
            }
            Ok(Access::Granted)
        })
    }

    fn watch(&self, folders: Vec<PathBuf>, again: bool) -> bool {
        let mut state = self.state.borrow_mut();
        if !state.window {
            return false;
        }
        state.watched.push(folders);
        state.looks += usize::from(again);
        true
    }

    fn effect(&self, effect: Effect) {
        self.state.borrow_mut().effects.push(effect);
    }

    fn file_op(&self, op: FileOp, mover: Mover) -> Fut<Result<Performed, FileOpError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let gate = state.borrow().op_gate.clone();
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            let mut state = state.borrow_mut();
            state.ops.push(op.clone());
            state.movers.push(mover);
            apply(&mut state, &op).map_err(shell_failure)
        })
    }

    /// One after another, until one fails.
    fn carry_out(
        &self,
        steps: Vec<(usize, Step)>,
        mover: Mover,
        stop: Arc<AtomicBool>,
        at: Channel<usize>,
    ) -> Fut<Carried> {
        let disk = self.clone();
        Box::pin(async move {
            let mut carried = Carried::default();
            for (number, step) in steps {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let (op, change) = as_operation(step);
                match disk.file_op(op, mover).await {
                    Ok(performed) => {
                        let done = performed.items.into_iter().map(|item| Done {
                            from: item.from,
                            to: item.to,
                        });
                        carried.changes.push(change(done.collect()));
                        carried.done.push(number);
                    }
                    Err(error) => {
                        carried.trouble = Some(error.to_string());
                        break;
                    }
                }
                let _ = at.send(carried.done.len());
            }
            carried
        })
    }

    fn queue_add(
        &self,
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        verify: bool,
    ) -> Fut<Result<u64, QueueError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(error) = state.queue_error.take() {
                return Err(error.into());
            }
            state.queued.push((kind, sources, dest, verify));
            Ok(state.queued.len() as u64)
        })
    }

    fn clipboard_set_files(&self, paths: Vec<PathBuf>, mode: ClipboardMode) -> Fut<Result<(), ClipboardError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.clipboard_fail.take() {
                return Err(ClipboardError::Shell(core_error(message)));
            }
            state.clipboard = Some(ClipboardFiles { paths, mode });
            Ok(())
        })
    }

    fn clipboard_get_files(&self) -> Fut<Result<Option<ClipboardFiles>, ClipboardError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.clipboard_fail.take() {
                return Err(ClipboardError::Shell(core_error(message)));
            }
            Ok(state.clipboard.clone())
        })
    }

    fn clipboard_clear(&self) -> Fut<Result<(), ClipboardError>> {
        let state = self.state.clone();
        Box::pin(async move {
            state.borrow_mut().clipboard = None;
            Ok(())
        })
    }

    fn clipboard_paste_file(&self, folder: &Path) -> Fut<Result<Option<PathBuf>, ClipboardError>> {
        let state = self.state.clone();
        let folder = folder.to_path_buf();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            let Some(name) = state.paste_file.take() else {
                return Ok(None);
            };
            make_numbered(&mut state, &folder, &name, NewItem::File)
                .map(Some)
                .map_err(|why| ClipboardError::Shell(core_error(why)))
        })
    }

    fn paste_as_links(
        &self,
        sources: Vec<PathBuf>,
        dest: PathBuf,
    ) -> Fut<Result<glint_core::links::Report, JoinError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            // Core says in its report why each link wasn't made, so a failure asked for fails every link.
            let refused = state.fail.take();
            state.linked.push((sources.clone(), dest.clone()));
            let kind = state.link_kind.unwrap_or(glint_core::links::Kind::Hardlink);
            let mut report = glint_core::links::Report::default();
            for source in sources {
                // glint-core's report names the targets as text.
                let target = into_text(source);
                if let Some(why) = &refused {
                    report.failed.push((target, why.clone()));
                    continue;
                }
                let name = glint_model::paths::base_name(&target).to_string();
                match make_numbered(&mut state, &dest, &name, NewItem::File) {
                    Ok(path) => report.made.push(glint_core::links::Made { path, target, kind }),
                    Err(why) => report.failed.push((target, why.to_string())),
                }
            }
            Ok(report)
        })
    }

    fn recycle_empty(&self) -> Fut<Result<bool, FileOpError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.fail.take() {
                return Err(FileOpError::Shell(core_error(message)));
            }
            if std::mem::take(&mut state.answers.cancel) {
                return Ok(false);
            }
            state.folders.insert(key(RECYCLE_BIN), empty_folder());
            state.folders.insert(key(BIN_STORE), empty_folder());
            Ok(true)
        })
    }

    fn recycle_held(&self) -> Fut<Option<Held>> {
        let mut state = self.state.borrow_mut();
        state.bin_asked += 1;
        let held = state.folders.get(&key(RECYCLE_BIN)).map(|bin| Held {
            items: u64::try_from(bin.entries.len()).unwrap_or(u64::MAX),
            bytes: bin.entries.iter().map(|entry| entry.size).sum(),
        });
        Box::pin(async move { held })
    }

    fn create_entry(&self, parent: &Path, name: &str, item: NewItem) -> Fut<Result<PathBuf, CreateError>> {
        let state = self.state.clone();
        let (parent, name) = (parent.to_path_buf(), name.to_string());
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.fail.take() {
                return Err(CreateError::Disk(core_error(message)));
            }
            make_numbered(&mut state, &parent, &name, item).map_err(|why| CreateError::Disk(core_error(why)))
        })
    }

    fn new_kinds(&self) -> Fut<Result<Vec<NewKind>, NewMenuError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.fail.take() {
                return Err(NewMenuError::NewMenu(core_error(message)));
            }
            Ok(state.new_kinds.clone())
        })
    }

    fn new_file(&self, folder: &Path, ext: &str) -> Fut<Result<Option<PathBuf>, NewMenuError>> {
        let state = self.state.clone();
        let (folder, ext) = (folder.to_path_buf(), ext.to_string());
        Box::pin(async move {
            let mut state = state.borrow_mut();
            let kind = state
                .new_kinds
                .iter()
                .find(|k| k.ext == ext)
                .map(|k| k.name.clone())
                .ok_or(glint_core::newmenu::Error::NoSuchKind)?;
            if state.answers.new_pending {
                return Ok(None);
            }
            make_numbered(&mut state, &folder, &format!("New {kind}{ext}"), NewItem::File)
                .map(Some)
                .map_err(|why| NewMenuError::NewMenu(core_error(why)))
        })
    }

    fn eject(&self, path: &str) -> Fut<Result<(), EjectError>> {
        let state = self.state.clone();
        let path = path.to_string();
        Box::pin(async move {
            state.borrow_mut().ejected.push(path);
            Ok(())
        })
    }

    fn stage(
        &self,
        paths: Vec<String>,
        purpose: StagePurpose,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>> {
        let state = self.state.clone();
        let lane = lane.to_string();
        state.borrow_mut().arch.stages.push(StageCall {
            paths: paths.clone(),
            purpose,
            lane: lane.clone(),
        });
        Box::pin(async move {
            send_progress(&state, &progress);
            wait_stage(&state, &lane).await?;
            let mut state = state.borrow_mut();
            state.arch.stage_seq += 1;
            let folder = format!("{STAGE_ROOT}{}", state.arch.stage_seq);
            state.folders.insert(key(&folder), empty_folder());
            let (mut made, mut skipped, mut bytes) = (Vec::new(), Vec::new(), 0);
            for path in &paths {
                if let Some(reason) = state.arch.skip.get(&key(path)) {
                    skipped.push(Skipped {
                        path: path.clone(),
                        reason: reason.clone(),
                    });
                    continue;
                }
                match entry_of(&state, path) {
                    Some(entry) => {
                        bytes += entry.size;
                        made.push(into_text(copy_tree(
                            &mut state,
                            &entry,
                            Path::new(&folder),
                            own_name(&entry),
                        )));
                    }
                    None => skipped.push(Skipped {
                        path: path.clone(),
                        reason: "It isn't in the archive".to_string(),
                    }),
                }
            }
            if made.is_empty() {
                return Err(archive_failure("Nothing could be extracted".to_string()));
            }
            Ok(Staged {
                folder,
                paths: made,
                skipped,
                bytes,
            })
        })
    }

    fn forget_passwords(&self, shown: &[String], unused: Duration) -> Forgotten {
        let passwords = &mut self.state.borrow_mut().arch.passwords;
        passwords.asked.push((shown.to_vec(), unused));
        std::mem::take(&mut passwords.next)
    }

    fn idle(&self) -> Duration {
        self.state.borrow().arch.passwords.idle
    }

    fn clipboard_promises(&self) -> bool {
        !self.state.borrow().promised.is_empty()
    }

    fn stage_promised(&self, _: Promise, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>> {
        let state = self.state.clone();
        let lane = lane.to_string();
        Box::pin(async move {
            send_progress(&state, &progress);
            wait_stage(&state, &lane).await?;
            let mut state = state.borrow_mut();
            state.arch.stage_seq += 1;
            let folder = format!("{STAGE_ROOT}{}", state.arch.stage_seq);
            state.folders.insert(key(&folder), empty_folder());
            let (mut paths, mut skipped) = (Vec::new(), Vec::new());
            for name in state.promised.clone() {
                if let Some(reason) = state.arch.skip.get(&key(&name)).cloned() {
                    skipped.push(Skipped { path: name, reason });
                    continue;
                }
                let made = make_numbered(&mut state, &folder, &name, NewItem::File).map_err(archive_failure)?;
                paths.push(into_text(made));
            }
            Ok(Staged {
                folder,
                paths,
                skipped,
                bytes: 1,
            })
        })
    }

    fn compress(
        &self,
        request: CompressRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>> {
        let state = self.state.clone();
        let lane = lane.to_string();
        Box::pin(async move {
            send_progress(&state, &progress);
            wait_stage(&state, &lane).await?;
            let mut state = state.borrow_mut();
            state.arch.compressions.push((request.clone(), lane));
            let paths: Vec<PathBuf> = request.paths.iter().map(PathBuf::from).collect();
            let (skipped, whole) = pack(&state, &paths)?;
            let archive =
                make_numbered(&mut state, &request.folder, &request.name, NewItem::File).map_err(archive_failure)?;
            Ok(Packed {
                archive: into_text(archive),
                items: Vec::new(),
                skipped,
                bytes: 1,
                whole: if request.check { whole } else { Vec::new() },
            })
        })
    }

    fn add_to_archive(
        &self,
        request: AddRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>> {
        let state = self.state.clone();
        let lane = lane.to_string();
        Box::pin(async move {
            send_progress(&state, &progress);
            wait_stage(&state, &lane).await?;
            let mut state = state.borrow_mut();
            state.arch.additions.push((request.clone(), lane));
            add(&mut state, &request)
        })
    }

    fn extract_here(&self, path: &Path, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>> {
        let state = self.state.clone();
        let (archive, lane) = (path.to_path_buf(), lane.to_string());
        Box::pin(async move {
            send_progress(&state, &progress);
            wait_stage(&state, &lane).await?;
            let mut state = state.borrow_mut();
            // Core's staging names everything by text, and so does the fake's.
            let path = into_text(archive.as_path());
            state.arch.extractions.push((archive, lane));
            if entry_of(&state, &path).is_none() {
                return Err(archive_failure(format!("Can't find “{path}”")));
            }
            let parent = parent_path(&path);
            if let Some(inner) = state.arch.single.get(&key(&path)).cloned() {
                let file =
                    into_text(make_numbered(&mut state, &parent, &inner, NewItem::File).map_err(archive_failure)?);
                return Ok(Staged {
                    folder: file.clone(),
                    paths: vec![file],
                    skipped: Vec::new(),
                    bytes: 1,
                });
            }
            let name = path.rsplit('\\').next().unwrap_or(&path);
            let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem).to_string();
            let folder =
                into_text(make_numbered(&mut state, &parent, &stem, NewItem::Folder).map_err(archive_failure)?);
            let files = contents_of(&state.arch, &path);
            let mut made = Vec::new();
            for (name, size) in files {
                let made_path = make_numbered(&mut state, &folder, &name, NewItem::File).map_err(archive_failure)?;
                if let Some(entry) = state
                    .folders
                    .get_mut(&key(&folder))
                    .and_then(|f| f.entries.iter_mut().find(|e| same_item(&e.path, &made_path)))
                {
                    entry.size = size;
                }
                made.push(into_text(made_path));
            }
            Ok(Staged {
                folder,
                paths: made,
                skipped: Vec::new(),
                bytes: 1,
            })
        })
    }

    fn cancel_stage(&self, lane: &str) {
        self.state.borrow_mut().arch.stopped.push(lane.to_string());
    }

    fn is_staged(&self, path: &Path) -> bool {
        into_text(path).starts_with(STAGE_ROOT)
    }

    fn unstage(&self, folder: &Path) -> Fut<Result<(), ArchiveError>> {
        let state = self.state.clone();
        let folder = folder.to_path_buf();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            remove_tree(&mut state, &folder);
            state.arch.unstaged.push(folder);
            Ok(())
        })
    }

    fn extract_file(&self, path: &str) -> Fut<Result<PathBuf, ArchiveError>> {
        let state = self.state.clone();
        let path = path.to_string();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(error) = archive_refusal(&mut state.arch) {
                return Err(error);
            }
            let entry = entry_of(&state, &path).ok_or(glint_core::archive::Error::NotInArchive)?;
            state.arch.extracted_files.push(path);
            // Made once and reused.
            if taken(&state, Path::new(OPEN_ROOT), own_name(&entry)) {
                return Ok(Path::new(OPEN_ROOT).join(own_name(&entry)));
            }
            Ok(copy_tree(&mut state, &entry, Path::new(OPEN_ROOT), own_name(&entry)))
        })
    }

    fn mount_image(&self, path: &Path) -> Fut<Result<Option<String>, MountError>> {
        let state = self.state.clone();
        let path = path.to_path_buf();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.arch.fail.take() {
                return Err(MountError::Shell(core_error(message)));
            }
            state.arch.mounted.push(path);
            let drive = state.arch.mount_drive.clone();
            if let Some(drive) = &drive {
                state.drives.push(Drive {
                    path: drive.clone(),
                    label: "CD Drive".to_string(),
                    kind: DriveKind::Cdrom,
                    fs: "UDF".to_string(),
                    total: 100,
                    free: 0,
                });
            }
            Ok(drive)
        })
    }

    fn mounts_by_default(&self, _path: &Path) -> Fut<bool> {
        let yes = self.state.borrow().arch.mounts_by_default;
        Box::pin(async move { yes })
    }

    fn version_copy(&self, path: &Path) -> Fut<Result<PathBuf, VersionError>> {
        let state = self.state.clone();
        let path = path.to_path_buf();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.arch.fail.take() {
                return Err(VersionError::Version(core_error(message)));
            }
            let copy = Path::new(VERSION_ROOT).join(path.file_name().unwrap_or_default());
            state.arch.version_copies.push(path);
            Ok(copy)
        })
    }

    fn open_with(&self, path: &Path, how: &OpenHow) -> Fut<Result<(), OpenWithError>> {
        let state = self.state.clone();
        let (path, how) = (path.to_path_buf(), how.clone());
        Box::pin(async move {
            let mut state = state.borrow_mut();
            let failure = state.arch.fail_open.take().map(|message| match &how {
                OpenHow::Default => OpenWithError::Open(OpenError::Shell(core_error(message))),
                OpenHow::Picker => OpenWithError::Shell(core_error(message)),
                OpenHow::Editor(_) | OpenHow::EditorAt { .. } => OpenWithError::Editor(io::Error::other(message)),
            });
            state.arch.opened.push((path, how));
            failure.map_or(Ok(()), Err)
        })
    }

    fn all_exist(&self, paths: Vec<PathBuf>) -> Fut<bool> {
        let state = self.state.clone();
        Box::pin(async move {
            let state = state.borrow();
            paths.iter().all(|path| is_there(&state, path))
        })
    }

    fn missing(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>> {
        let state = self.state.clone();
        Box::pin(async move {
            let state = state.borrow();
            let gone = |path: &PathBuf| !is_there(&state, path) && !is_away(&state, path);
            paths.into_iter().filter(gone).collect()
        })
    }

    fn elsewhere(&self, path: PathBuf) -> Fut<Option<Elsewhere>> {
        let known = self.state.borrow().elsewhere.clone();
        Box::pin(async move { known.filter(|known| path.starts_with(&known.item)) })
    }

    fn folders_among(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>> {
        let state = self.state.clone();
        Box::pin(async move {
            let gates: Vec<_> = {
                let state = state.borrow();
                let gate = |path: &PathBuf| state.row_gates.get(&key(path)).cloned();
                paths.iter().filter_map(gate).collect()
            };
            for gate in gates {
                let _ = gate.recv().await;
            }
            let state = state.borrow();
            let is_folder = |path: &PathBuf| entry_of(&state, path).is_some_and(|entry| entry.dir);
            paths.into_iter().filter(is_folder).collect()
        })
    }

    fn fingerprints(&self, paths: Vec<PathBuf>) -> Fut<Vec<Option<Fingerprint>>> {
        let state = self.state.clone();
        Box::pin(async move {
            let state = state.borrow();
            let of = |entry: FileEntry| {
                let date = entry.modified.unsigned_abs();
                if entry.dir {
                    // What comes and goes in a folder doesn't change its date here, so that is when it was made.
                    Fingerprint::Folder { made: date }
                } else {
                    Fingerprint::File {
                        size: entry.size,
                        written: date,
                    }
                }
            };
            paths.iter().map(|path| entry_of(&state, path).map(of)).collect()
        })
    }

    fn find(
        &self,
        lane: &str,
        roots: Vec<String>,
        query: String,
        options: FindOptions,
    ) -> Fut<Result<async_channel::Receiver<Found>, FindError>> {
        let state = self.state.clone();
        let call = FindCall {
            lane: lane.to_string(),
            roots,
            query,
            options,
        };
        Box::pin(async move {
            let mut state = state.borrow_mut();
            state.finds.push(call.clone());
            if let Some(message) = state.find_error.take() {
                return Err(FindError::Find(glint_core::find::Error::Fd(message)));
            }
            if let Some(stream) = state.live_finds.remove(&call.query) {
                return Ok(stream);
            }
            let (sender, stream) = async_channel::unbounded();
            for found in walk(&state, &call) {
                let _ = sender.try_send(found);
            }
            Ok(stream)
        })
    }

    fn cancel_find(&self, lane: &str) {
        self.state.borrow_mut().cancelled.push(lane.to_string());
    }

    fn inside_start(&self, request: crate::explorer::inside::InsideRequest) -> Fut<Result<(), InsideError>> {
        let state = self.state.clone();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            state.inside.push(request);
            match state.inside_error.take() {
                Some(message) => Err(InsideError::Search(glint_core::SearchError::Fsx(core_error(message)))),
                None if state.inside_live => Ok(()),
                // Nobody sends this search's events: it ends at once, quietly, as a stopped one does.
                None => Err(InsideError::Cancelled),
            }
        })
    }

    fn inside_cancel(&self) {
        self.state.borrow_mut().inside_cancels += 1;
    }

    fn entries_of(&self, paths: Vec<PathBuf>) -> Fut<Vec<FileEntry>> {
        let state = self.state.clone();
        Box::pin(async move {
            let gates: Vec<_> = {
                let state = state.borrow();
                paths
                    .iter()
                    .filter_map(|path| state.row_gates.get(&key(path)).cloned())
                    .collect()
            };
            for gate in gates {
                let _ = gate.recv().await;
            }
            let state = state.borrow();
            paths
                .iter()
                .map(|path| {
                    // A file the fake disk doesn't hold still gets its row, as on disk.
                    entry_of(&state, path).unwrap_or_else(|| {
                        glint_model::entries::with_details(
                            glint_model::entries::RawEntry {
                                name: path.file_name().unwrap_or_default().to_os_string(),
                                path: Some(path.clone()),
                                ..Default::default()
                            },
                            "",
                        )
                    })
                })
                .collect()
        })
    }

    fn covers(&self, folder: &Path) -> Fut<Covers> {
        let state = self.state.clone();
        let folder = folder.to_path_buf();
        Box::pin(async move {
            let gate = state.borrow().gates.get(&key(&folder)).cloned();
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            let mut state = state.borrow_mut();
            state.looked_into.push(folder.clone());
            let held = state.folders.get(&key(&folder));
            covers(held.into_iter().flat_map(|held| held.entries.iter().cloned()))
        })
    }

    fn folder_icon(&self, folder: &Path, reach: Reach) -> Fut<io::Result<Option<FolderIcon>>> {
        let state = self.state.clone();
        let folder = folder.to_path_buf();
        let gate = state.borrow().gates.get(&key(&folder)).cloned();
        state.borrow_mut().icons_asked.push((folder.clone(), reach));
        let icon = state.borrow().folder_icons.get(&folder).cloned();
        Box::pin(async move {
            if let Some(gate) = gate {
                let _ = gate.recv().await;
            }
            if is_away(&state.borrow(), &folder) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Ok(icon)
        })
    }

    fn told(&self, path: &Path) -> Fut<Told> {
        let told = self.state.borrow().told.get(path).cloned();
        Box::pin(async move { told.unwrap_or_default() })
    }

    fn reveal(&self, paths: Vec<PathBuf>) -> Fut<Result<(), RevealError>> {
        let state = self.state.clone();
        Box::pin(async move {
            if let Some(message) = failure(&state, "reveal") {
                return Err(RevealError::NotShown(WindowsError { code: E_FAIL, message }));
            }
            state.borrow_mut().act.revealed.push(paths);
            Ok(())
        })
    }

    fn forget_recent(&self, paths: Vec<String>) -> Fut<Result<(), ShellError>> {
        let state = self.state.clone();
        Box::pin(async move {
            if let Some(message) = failure(&state, "forget_recent") {
                return Err(ShellError::Shell(core_error(message)));
            }
            state.borrow_mut().act.forgotten.push(paths);
            Ok(())
        })
    }

    fn keep_recent(&self, on: bool) {
        self.state.borrow_mut().act.recent_kept.push(on);
    }

    fn want_on_disk(&self, on: bool) {
        self.state.borrow_mut().act.on_disk_wanted.push(on);
    }

    fn want_everything(&self, on: bool) {
        self.state.borrow_mut().act.everything_wanted.push(on);
    }

    fn everything(&self) -> Fut<Option<Beside>> {
        let act = &mut self.state.borrow_mut().act;
        act.everything_asked += 1;
        let answer = act.everything.clone();
        Box::pin(async move { answer })
    }

    fn count_recent(&self) -> Fut<usize> {
        let state = self.state.borrow();
        let lines = state.act.recent_held.split(|byte| *byte == b'\n');
        let files = lines.filter(|line| !line.is_empty()).count();
        Box::pin(async move { files })
    }

    fn recent_follows(&self, moves: Moves) -> Fut<()> {
        self.state.borrow_mut().act.recent_followed.push(moves);
        Box::pin(async {})
    }

    fn clear_recent(&self) -> Fut<io::Result<Vec<u8>>> {
        let state = self.state.clone();
        Box::pin(async move {
            if let Some(message) = failure(&state, "clear_recent") {
                return Err(io::Error::other(message));
            }
            Ok(std::mem::take(&mut state.borrow_mut().act.recent_held))
        })
    }

    fn restore_recent(&self, held: Vec<u8>) -> Fut<io::Result<()>> {
        let state = self.state.clone();
        Box::pin(async move {
            if let Some(message) = failure(&state, "restore_recent") {
                return Err(io::Error::other(message));
            }
            state.borrow_mut().act.recent_held.extend(held);
            Ok(())
        })
    }

    fn set_wallpaper(&self, path: &Path) -> Fut<Result<(), ShellError>> {
        let state = self.state.clone();
        let path = path.to_path_buf();
        Box::pin(async move {
            if let Some(message) = failure(&state, "wallpaper") {
                return Err(ShellError::Shell(core_error(message)));
            }
            state.borrow_mut().act.wallpapers.push(path);
            Ok(())
        })
    }

    fn rotate_image(&self, path: &Path, turn: QuarterTurn) -> Fut<Result<(), ShellError>> {
        let state = self.state.clone();
        let path = path.to_path_buf();
        Box::pin(async move {
            let mut state = state.borrow_mut();
            if let Some(message) = state.act.fail_rotate.get(&key(&path)) {
                return Err(ShellError::Shell(core_error(message.clone())));
            }
            state.act.rotated.push((path, turn));
            Ok(())
        })
    }

    fn set_cloud_pin(&self, paths: Vec<PathBuf>, pin: PinState) -> Fut<Result<(), ShellError>> {
        let state = self.state.clone();
        Box::pin(async move {
            if let Some(message) = failure(&state, "pin") {
                return Err(ShellError::Shell(core_error(message)));
            }
            state.borrow_mut().act.pins.push((paths, pin));
            Ok(())
        })
    }

    #[expect(clippy::disallowed_methods, reason = "the fake disk keys its folders by text")]
    fn folder_sizes(&self, path: &str, lane: &str, index_only: bool) -> Fut<Result<Measured, SizesError>> {
        let state = self.state.clone();
        let (path, lane) = (path.to_string(), lane.to_string());
        let gate = {
            let mut state = state.borrow_mut();
            state.act.sizing.push(SizeCall {
                path: path.clone(),
                lane: lane.clone(),
                index_only,
            });
            state.act.sizes_gate.clone()
        };
        Box::pin(async move {
            if held_and_stopped(&state, gate, &lane, |st| &mut st.act.sizes_stopped).await {
                return Err(SizesError::Cancelled);
            }
            if let Some(message) = failure(&state, "sizes") {
                return Err(sizes_failure(message));
            }
            let state = state.borrow();
            let indexed = state.act.indexed.contains(&key(&path));
            if index_only && !indexed {
                return Err(SizesError::Sizes(glint_core::sizes::Error::NotIndexed));
            }
            if let Some(forced) = state.act.measured.get(&key(&path)) {
                return Ok(forced.clone());
            }
            let sizes: Vec<(String, u64)> = state
                .folders
                .get(&key(&path))
                .map(|f| {
                    f.entries
                        .iter()
                        .filter(|e| e.dir)
                        .map(|e| (e.name.clone(), tree_size(&state, &e.path.to_string_lossy())))
                        .collect()
                })
                .unwrap_or_default();
            Ok(Measured {
                total: tree_size(&state, &path),
                sizes,
                on_disk: None,
                elapsed: 1.5,
                engine: if indexed { "index" } else { "pdu" }.to_string(),
            })
        })
    }

    fn cancel_folder_sizes(&self, lane: &str) {
        self.state.borrow_mut().act.sizes_stopped.push(lane.to_string());
    }

    fn search_index(&self) -> Fut<Option<SearchIndex>> {
        let mut state = self.state.borrow_mut();
        state.index_asked += 1;
        let index = state.index.clone();
        Box::pin(async move { index })
    }
}

/// Whether something is at `path`. No folder lists a drive, which is there.
fn is_there(state: &State, path: &Path) -> bool {
    path.parent().is_none() || entry_of(state, path).is_some()
}

/// A fake operation's failure as core gives it: one that stopped partway keeps what it did.
fn shell_failure(why: DiskError) -> FileOpError {
    fn kept(why: DiskError) -> glint_core::shell::Error {
        match why {
            DiskError::Stopped { done, why } => glint_core::shell::Error::Incomplete {
                done: done
                    .into_iter()
                    .map(|item| Done {
                        from: item.from,
                        to: item.to,
                    })
                    .collect(),
                error: Box::new(kept(*why)),
            },
            DiskError::TooBig(paths) => glint_core::shell::Error::TooBig(paths),
            DiskError::Taken(items) => glint_core::shell::Error::Taken(
                items
                    .into_iter()
                    .map(|item| glint_core::shell::Back {
                        path: item.path,
                        folder: item.folder,
                        name: item.name,
                    })
                    .collect(),
            ),
            why => core_error(why.to_string()),
        }
    }
    FileOpError::Shell(kept(why))
}
