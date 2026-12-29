//! What a tab runs in its lane, with progress and Cancel: a selection staged out of archives for Windows' file engine
//! to copy from, Compress, Pack archive, and Extract here.

use super::copies::check_ratio;
use super::extract::Extraction;
use super::open::spot;
use super::read::ItemIndex;
use super::tree::{ROOT, Tree};
use super::{
    Error, Failure, Format, Opened, StageProgress, add, compress, extract, guarded, is_inside, is_read_only, state,
};
use crate::host::async_runtime::spawn_blocking;
use crate::host::ipc::Channel;
use crate::marks::caps::keeps_streams;
use crate::xray::DownloadMark;
use crate::{device, fsx};
use glint_model::archives::CompressFormat;
use glint_model::better_names::without_number;
use glint_model::paths::{into_text, is_device_path};
use glint_win::security::secret::Secret;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// A file that couldn't be had (password-protected, damaged…), with the reason.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    /// The path as the window writes it.
    pub path: String,
    /// Why it couldn't be extracted, as a sentence.
    pub reason: String,
}

/// What files are staged out of archives for, which decides how long their folder stays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StagePurpose {
    /// A copy made in Glint, whose folder is deleted once the copy is done.
    Copy,
    /// Files for the clipboard or a drag, whose folder Glint deletes once they are off the clipboard.
    Out,
    /// Files that a program opens, chosen in its file dialog: read-only copies, whose folder stays as the one of
    /// [`Self::Out`] does.
    Program,
}

/// What a staging or an extraction made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Staged {
    /// The folder they're in, to delete once they're copied. After Extract here, the folder made (or the one file,
    /// for a single compressed file).
    pub folder: String,
    /// The copy of each item asked for (in that order) that could be made, folders with what they hold.
    pub paths: Vec<String>,
    /// Files that couldn't be extracted, and why.
    pub skipped: Vec<Skipped>,
    /// The bytes the extracted files take once unpacked.
    pub bytes: u64,
}

/// A new archive to make: what Compress is asked.
#[derive(Clone, Debug)]
pub struct CompressRequest {
    /// The files and folders on disk to pack.
    pub paths: Vec<String>,
    /// The folder the archive goes in.
    pub folder: String,
    /// The archive's name with its extension, which gets a number when it's taken.
    pub name: String,
    /// What kind of archive it is.
    pub format: CompressFormat,
    /// A zip's or a 7z's password (AES-256; a 7z's file names too).
    pub password: Option<Secret>,
    /// Whether the archive is read back, for [`Packed::whole`].
    pub check: bool,
}

/// Files and folders on disk to add to a zip or a 7z.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddRequest {
    /// What to add.
    pub paths: Vec<PathBuf>,
    /// The zip or the 7z.
    pub archive: PathBuf,
    /// The folder in the archive that they go in, as the window shows it (`2024\summer`), or nothing for its top.
    pub folder: String,
    /// Whether the archive is read back, for [`Packed::whole`].
    pub check: bool,
}

/// An archive that files and folders were packed into.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packed {
    /// Its path.
    pub archive: String,
    /// Where each item asked for went in it, as the window writes it (`C:\a.zip\2024\photo.jpg`), also
    /// that of one that was left out.
    pub items: Vec<String>,
    /// Files that couldn't be read, and why.
    pub skipped: Vec<Skipped>,
    /// The bytes of the files that were to be packed.
    pub bytes: u64,
    /// Those of the paths asked for that the archive holds whole, as they are on the disk now, so that they can go. None
    /// when that wasn't to be checked.
    pub whole: Vec<PathBuf>,
}

/// One file to extract: where it is and where it goes.
struct Job {
    archive: Arc<Opened>,
    node: u32,
    dest: PathBuf,
    /// Its path as the UI writes it, for what's reported.
    path: String,
}

/// Extracts files and folders from archives into a new staging folder, keeping their folders, for Windows' file engine
/// to copy from, for the other pane or for other apps as `purpose` says. Files on a phone are copied there: only Windows
/// reports that, and can be told to stop it. Reports progress, and stops when the tab `lane` cancels. Files that can't be
/// extracted (encrypted, damaged…) are left out and reported, and it fails when nothing could be.
///
/// # Errors
///
/// When a path is neither in an archive nor on a phone, the files don't fit on the drive, nothing could be extracted, or
/// the tab cancels.
pub async fn archive_stage(
    paths: Vec<String>,
    purpose: StagePurpose,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| Ok(stage(&paths, purpose, cancel, &on_progress)?)).await
}

/// Runs `work` with a Cancel of its own for the tab `lane` (`cancel_archive_stage`); a newer run in
/// the tab cancels it.
///
/// # Errors
///
/// Any error from `work`, or when its task fails.
pub(super) async fn in_lane<T: Send + 'static>(
    lane: String,
    work: impl FnOnce(&AtomicBool) -> Result<T, Error> + Send + 'static,
) -> Result<T, Error> {
    let cancel = Arc::new(AtomicBool::new(false));
    let previous = state().stages.insert(lane.clone(), cancel.clone());
    if let Some(previous) = previous {
        previous.store(true, Ordering::SeqCst);
    }
    let ours = cancel.clone();
    let result = spawn_blocking(move || work(&cancel)).await;
    // Unless a newer run in the tab took its place (its Cancel must keep working).
    let mut guard = state();
    if guard
        .stages
        .get(&lane)
        .is_some_and(|current| Arc::ptr_eq(current, &ours))
    {
        guard.stages.remove(&lane);
    }
    result?
}

/// Compresses files and folders on disk into the new archive that `request` asks for, numbered like Explorer's if its
/// name is taken ("photos (2).zip"), with progress. Cancel (the tab `lane`) or a failure leaves nothing behind, and files
/// that can't be read are left out and reported.
///
/// # Errors
///
/// When the folder or a path is inside an archive, a tar is given a password, the new archive can't be made or doesn't
/// read back, nothing could be read, or the tab cancels.
pub async fn archive_compress(
    request: CompressRequest,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Packed, Error> {
    if is_read_only(&request.folder) || request.paths.iter().any(|p| is_inside(p)) {
        return Err(fsx::Error::ReadOnlyArchive.into());
    }
    if request.password.is_some() && !request.format.can_have_password() {
        return Err(Error::TarPassword);
    }
    in_lane(lane, move |cancel| {
        let archive = fsx::create_numbered(&request.folder, &request.name, fsx::NewItem::File)?;
        let packed = compress::compress(&request, &archive, cancel, &|done, total| {
            let _ = on_progress.send(StageProgress { done, total });
        });
        if packed.is_err() {
            fsx::tidy(std::fs::remove_file(&archive));
        }
        packed
    })
    .await
}

/// Adds files and folders on disk to the zip or 7z that `request` names, numbering a name that is already in the folder
/// they go in ("report (2).pdf") and reporting progress. The new archive is written next to it and takes its place only
/// once it reads back as written, so Cancel (the tab `lane`) or a failure leaves the archive as it was. Files that can't
/// be read are left out and reported.
///
/// # Errors
///
/// When the archive can't be added to (see [`AddError`](super::AddError)) or read or has no such folder, a path is inside
/// another archive, nothing could be read, the new archive can't be written or take the old one's place, or the tab
/// cancels.
pub async fn archive_add(
    request: AddRequest,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Packed, Error> {
    in_lane(lane, move |cancel| {
        add::add_to(&request, cancel, &|done, total| {
            let _ = on_progress.send(StageProgress { done, total });
        })
    })
    .await
}

/// Extract here: a whole archive on disk into a new folder next to it named after it, as Explorer's
/// Extract All does ("photos" for photos.zip or photos.tar.gz, numbered if taken), with the same
/// limits and checks as every extraction, and progress. An archive that holds nothing but one folder
/// of that name comes out as that folder, not as a folder in a folder. A single compressed file is written next to
/// it instead ("notes.txt" for notes.txt.gz), as gzip -d would. Cancel (the tab `lane`) or a failure
/// leaves nothing behind; files that can't be extracted are left out and reported. The folder (or the
/// one file) is `folder` of what comes back.
///
/// # Errors
///
/// When `path` isn't an archive Glint reads or is empty, the new folder can't be made, nothing could be extracted, or
/// the tab cancels.
pub async fn archive_extract_here(
    path: String,
    lane: String,
    on_progress: Channel<StageProgress>,
) -> Result<Staged, Error> {
    in_lane(lane, move |cancel| extract_beside(&path, cancel, &on_progress)).await
}

/// Extract here's work: the archive at `path` (on disk) into a new folder next to it, or a single
/// compressed file as the file itself; `folder` of what comes back is what was made.
///
/// # Errors
///
/// When `path` isn't an archive Glint reads or is empty, the new folder can't be made, nothing could be extracted, or
/// `cancel` is set.
pub(crate) fn extract_beside(
    path: &str,
    cancel: &AtomicBool,
    on_progress: &Channel<StageProgress>,
) -> Result<Staged, Error> {
    // Made from text, so each part is text too.
    let archive = Path::new(path);
    let (Some(parent), Some(stem)) = (
        archive.parent().and_then(Path::to_str),
        archive.file_stem().and_then(OsStr::to_str),
    ) else {
        return Err(Failure::NotFound.into());
    };
    let spot = spot(path).ok_or(Failure::NotFound)??;
    let tree = &spot.archive.tree;
    let tops: Vec<(String, &str)> = tree
        .node(spot.node)
        .children
        .iter()
        .map(|&c| (format!("{path}\\{}", tree.node(c).name), &*tree.node(c).name))
        .collect();
    if let (Format::Single(_), [(top, name)]) = (spot.archive.format, tops.as_slice()) {
        let file = fsx::create_numbered(parent, name, fsx::NewItem::File)?;
        let named = Path::new(&file)
            .file_name()
            .and_then(OsStr::to_str)
            .map(str::to_owned)
            .unwrap_or_default();
        return match guarded(|| {
            stage_into(
                Path::new(parent),
                std::slice::from_ref(top),
                Some(&named),
                0,
                cancel,
                on_progress,
            )
        }) {
            // Its one file came out, or `stage_into` failed with why it didn't.
            Ok(staged) if !staged.paths.is_empty() => Ok(Staged { folder: file, ..staged }),
            other => {
                fsx::tidy(std::fs::remove_file(&file));
                Err(other.map_or_else(Error::from, |_| Failure::NotFound.into()))
            }
        };
    }
    let name = without_tar(stem);
    // A folder around the one it holds would say the same twice.
    let is_that_folder = match (tree.node(spot.node).children.as_slice(), tops.as_slice()) {
        ([only], [(_, held)]) => tree.node(*only).dir && is_named_after(name, held),
        _ => false,
    };
    let tops: Vec<String> = tops.into_iter().map(|(top, _)| top).collect();
    let folder = fsx::create_numbered(parent, name, fsx::NewItem::Folder)?;
    let made = Path::new(&folder).file_name().and_then(OsStr::to_str);
    match guarded(|| match made.filter(|_| is_that_folder) {
        Some(made) => stage_into(Path::new(parent), &tops, Some(made), 0, cancel, on_progress),
        None => stage_into(Path::new(&folder), &tops, None, 0, cancel, on_progress),
    }) {
        Ok(staged) if !staged.paths.is_empty() => Ok(Staged { folder, ..staged }),
        // Nothing in it: a file that failed made `stage_into` fail with why.
        other => {
            fsx::tidy(std::fs::remove_dir_all(&folder));
            Err(other.map_or_else(Error::from, |_| Error::Empty))
        }
    }
}

/// Whether an archive called `name` has the name of the folder `held` in it. A browser numbers what is downloaded again.
fn is_named_after(name: &str, held: &str) -> bool {
    let held = held.to_lowercase();
    [Some(name), without_number(name)]
        .into_iter()
        .flatten()
        .any(|name| name.to_lowercase() == held)
}

/// A compressed tar's name without its ".tar" ("photos" for the "photos.tar" of photos.tar.gz).
fn without_tar(stem: &str) -> &str {
    match stem.split_at_checked(stem.len().saturating_sub(4)) {
        Some((name, end)) if !name.is_empty() && end.eq_ignore_ascii_case(".tar") => name,
        _ => stem,
    }
}

/// Extracts `paths` into a new folder for the copy engine to take from, one of this run's for a copy made in Glint or
/// one that outlasts the run for other apps. The folder is removed again unless something was extracted.
///
/// # Errors
///
/// When a path is neither in an archive nor on a phone, the files don't fit on the drive, nothing could be extracted, or
/// `cancel` is set.
pub(super) fn stage(
    paths: &[String],
    purpose: StagePurpose,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    let folder = match purpose {
        StagePurpose::Copy => extract::new_folder(Extraction::Copy)?,
        StagePurpose::Out | StagePurpose::Program => {
            // Older copies handed over (an hour or more ago) that aren't on the clipboard go now.
            extract::sweep_out(Duration::from_secs(3600));
            extract::new_out_folder()?
        }
    };
    let result = guarded(|| {
        let staged = if paths.iter().any(|path| is_device_path(path)) {
            device::stage(paths, &folder)?
        } else {
            stage_into(&folder, paths, None, extract::SPACE_MARGIN, cancel, progress)?
        };
        if purpose == StagePurpose::Program {
            for copy in &staged.paths {
                extract::make_read_only(Path::new(copy))?;
            }
        }
        Ok(staged)
    });
    if !matches!(&result, Ok(staged) if !staged.paths.is_empty()) {
        extract::remove_tree(&folder);
    }
    match result {
        // Nothing asked for is there: a file that failed made `stage_into` fail with why.
        Ok(staged) if staged.paths.is_empty() => Err(Failure::NotFound),
        other => other,
    }
}

/// The files to extract for `paths`, each with where it goes below `folder`, and the paths that
/// land in `folder` (one per path asked for).
///
/// # Errors
///
/// When a path isn't in an archive, or a folder can't be made.
fn plan_jobs(folder: &Path, paths: &[String], named: Option<&str>) -> Result<(Vec<Job>, Vec<String>), Failure> {
    let mut jobs = Vec::new();
    let mut staged = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (k, path) in paths.iter().enumerate() {
        let spot = spot(path).ok_or(Failure::NotFound)??;
        let top = named.map_or_else(|| spot.node().name.to_string(), str::to_string);
        // Two of the same name (search results from different folders) each get a folder of their own.
        let dest_top = if used.insert(top.to_lowercase()) {
            extract::inside(folder, &[&top])?
        } else {
            extract::inside(folder, &[&k.to_string(), &top])?
        };
        if spot.node().dir {
            for f in spot.archive.tree.folders_under(spot.node) {
                std::fs::create_dir_all(dest_top.join(relative(&spot.archive.tree, spot.node, f)))?;
            }
        }
        for file in spot.archive.tree.files_under(spot.node) {
            let rel = relative(&spot.archive.tree, spot.node, file);
            let parts: Vec<&str> = rel.split('\\').filter(|p| !p.is_empty()).collect();
            let dest = if parts.is_empty() {
                dest_top.clone()
            } else {
                extract::inside(&dest_top, &parts)?
            };
            let shown = if rel.is_empty() {
                path.clone()
            } else {
                format!("{}\\{rel}", path.trim_end_matches('\\'))
            };
            jobs.push(Job {
                archive: spot.archive.clone(),
                node: file,
                dest,
                path: shown,
            });
        }
        // The window takes the copies as text.
        staged.push(into_text(dest_top));
    }
    Ok((jobs, staged))
}

/// Takes out the jobs that can't be extracted at all, and reports them in `missed` without trying.
fn drop_unextractable(jobs: &mut Vec<Job>, missed: &mut Vec<(String, Failure)>) {
    jobs.retain(|job| {
        let n = job.archive.tree.node(job.node);
        let item = n.item as ItemIndex;
        let problem = job
            .archive
            .source
            .problem(item)
            .map_or_else(|| check_ratio(&job.archive.source, item, n.size), Err);
        match problem {
            Err(e) => {
                missed.push((job.path.clone(), e));
                false
            }
            Ok(()) => true,
        }
    });
}

/// The bytes to decompress for `jobs`: in a solid 7z block, what's read through to reach a file too.
fn work_of(jobs: &[Job]) -> u64 {
    let mut reach: HashMap<(String, usize), u64> = HashMap::new();
    let mut total = 0u64;
    for job in jobs {
        let n = job.archive.tree.node(job.node);
        let item = n.item as ItemIndex;
        match job.archive.source.block_of(item) {
            Some(b) => {
                let end = job.archive.source.cost(item, n.size);
                let at = reach.entry((job.archive.path.to_lowercase(), b)).or_default();
                *at = (*at).max(end);
            }
            None => total = total.saturating_add(n.size),
        }
    }
    total.saturating_add(reach.values().fold(0u64, |sum, &n| sum.saturating_add(n)))
}

/// Tells `progress` how far a staging of `total` bytes is, a few times a second, or nothing when the total isn't known. What
/// it gives back takes each piece as it is written, and says whether to go on: not once `cancel` is set.
pub(super) fn counted<'a>(
    total: u64,
    cancel: &'a AtomicBool,
    progress: &'a Channel<StageProgress>,
) -> impl Fn(u64) -> bool + 'a {
    let done = std::cell::Cell::new(0u64);
    let last = std::cell::Cell::new(Instant::now());
    let tell = move |done| {
        if total > 0 {
            let _ = progress.send(StageProgress { done, total });
        }
    };
    tell(0);
    move |n| {
        done.set(done.get() + n);
        if last.get().elapsed() >= Duration::from_millis(100) {
            last.set(Instant::now());
            tell(done.get());
        }
        !cancel.load(Ordering::Relaxed)
    }
}

/// Extracts `jobs` into `folder`, archive by archive (a selection can come from search results in nested
/// archives), reports what failed in `missed`, and sends progress against `total` bytes. What comes out of an archive
/// from the internet is marked as from there too.
///
/// # Errors
///
/// `Failure::Cancelled` when `cancel` is set.
fn extract_jobs(
    folder: &Path,
    jobs: &[Job],
    total: u64,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
    missed: &mut Vec<(String, Failure)>,
) -> Result<(), Failure> {
    let tick = counted(total, cancel, progress);
    let mut by_archive: Vec<(Arc<Opened>, Vec<&Job>)> = Vec::new();
    for job in jobs {
        match by_archive.iter_mut().find(|(a, _)| Arc::ptr_eq(a, &job.archive)) {
            Some((_, jobs_of)) => jobs_of.push(job),
            None => by_archive.push((job.archive.clone(), vec![job])),
        }
    }
    // Asked once, not for each file. A drive that can't be asked may keep them.
    let keeps_marks = keeps_streams(folder).unwrap_or(true);
    for (archive, its_jobs) in by_archive {
        let mark = keeps_marks
            .then(|| DownloadMark::on(Path::new(&archive.outer)))
            .flatten();
        let by_item: HashMap<ItemIndex, &Job> = its_jobs
            .iter()
            .map(|j| (archive.tree.node(j.node).item as ItemIndex, *j))
            .collect();
        let items: Vec<ItemIndex> = by_item.keys().copied().collect();
        let mut failures = Vec::new();
        let failed = archive.source.read_each(
            &archive.file,
            &items,
            &mut |item, reader| {
                // `read_each` gives only the items asked for, which are the keys of `by_item`.
                let Some(&job) = by_item.get(&item) else {
                    return true;
                };
                let n = archive.tree.node(job.node);
                let entry = extract::Entry {
                    size: Some(n.size),
                    modified: n.modified,
                    mark: mark.as_ref(),
                    read_only: false,
                };
                match extract::write_entry(reader, &job.dest, entry, &mut |n| tick(n)) {
                    Ok(()) => true,
                    Err(Failure::Cancelled) => false,
                    Err(e) => {
                        failures.push((item, e));
                        true
                    }
                }
            },
            &mut |n| tick(n),
        );
        if cancel.load(Ordering::Relaxed) {
            return Err(Failure::Cancelled);
        }
        for (item, e) in failures.into_iter().chain(failed) {
            if let Some(job) = by_item.get(&item) {
                missed.push((job.path.clone(), e));
            }
        }
    }
    let _ = progress.send(StageProgress { done: total, total });
    Ok(())
}

/// Extracts `paths` into `folder`, each by its own name, or by `named` (one path only: Extract here's
/// single file, under the free name it found). `margin` is the space left free there.
///
/// # Errors
///
/// When a path isn't in an archive, the files don't fit on the drive, or `cancel` is set. When every file failed, or
/// every item asked for, with why the first file failed.
fn stage_into(
    folder: &Path,
    paths: &[String],
    named: Option<&str>,
    margin: u64,
    cancel: &AtomicBool,
    progress: &Channel<StageProgress>,
) -> Result<Staged, Failure> {
    let (mut jobs, mut staged) = plan_jobs(folder, paths, named)?;
    let files = jobs.len();
    let mut missed = Vec::new();
    drop_unextractable(&mut jobs, &mut missed);
    let bytes = jobs
        .iter()
        .fold(0u64, |total, j| total.saturating_add(j.archive.tree.node(j.node).size));
    extract::check_space(folder, bytes, margin)?;
    extract_jobs(folder, &jobs, work_of(&jobs), cancel, progress, &mut missed)?;
    // An item asked for whose files all failed isn't there to copy.
    staged.retain(|p| Path::new(p).exists());
    // Nothing to copy when every file failed (empty folders alone are worth copying).
    if !missed.is_empty() && (missed.len() >= files || staged.is_empty()) {
        return Err(missed.swap_remove(0).1);
    }
    let skipped = missed
        .into_iter()
        .map(|(path, failure)| Skipped {
            path,
            reason: failure.to_string(),
        })
        .collect();
    Ok(Staged {
        // The window takes the folder as text.
        folder: into_text(folder),
        paths: staged,
        skipped,
        bytes,
    })
}

/// The path of `node` below `top`, "\" between folders ("" for `top` itself).
fn relative(tree: &Tree, top: u32, mut node: u32) -> String {
    let mut parts = Vec::new();
    while node != top && node != ROOT {
        parts.push(&*tree.node(node).name);
        node = tree.node(node).parent;
    }
    parts.reverse();
    parts.join("\\")
}

/// Stops the tab's running copy out of an archive.
pub fn cancel_archive_stage(lane: &str) {
    if let Some(cancel) = state().stages.get(lane) {
        cancel.store(true, Ordering::SeqCst);
    }
}

/// Deletes a staging folder once Windows' file engine has copied what's in it.
///
/// # Errors
///
/// `Error::NotExtracted` when `folder` isn't one Glint extracted to.
pub async fn archive_unstage(folder: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || {
        if !extract::is_ours(&folder) {
            return Err(Error::NotExtracted);
        }
        extract::remove_tree(&folder);
        Ok(())
    })
    .await?
}
