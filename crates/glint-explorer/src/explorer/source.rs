//! Where the explorer gets folders from: glint-core in the app, a fake in tests.
//!
//! The model never calls glint-core directly. It holds a [`Source`], so the model tests list a fake disk and
//! never touch the real one. Every method returns a future the model awaits in a GPUI task:
//! [`CoreSource`](super::CoreSource) runs them on core's runtime, so the UI thread never waits, and decodes big
//! listings off the UI thread too.

use super::actions_types::{Measured, PinState, QuarterTurn};
use super::archive_types::{AddRequest, CompressRequest, OpenHow, Packed, ProgressSink, Promise, StagePurpose, Staged};
use super::errors::{
    AccessError, ArchiveError, ClipboardError, CreateError, EjectError, FileOpError, FindError, InsideError,
    MountError, NewMenuError, OpenError, OpenWithError, QueueError, ResolveError, RevealError, ShellError, SizesError,
    VersionError,
};
use super::everything::Beside;
use super::find_types::{FindOptions, Found, SearchIndex};
use super::folder_icons::Reach;
use super::inside::InsideRequest;
use super::ops_types::{ClipboardFiles, ClipboardMode, FileOp, JobKind, NewItem, NewKind, Performed};
use super::types::{Drive, KnownFolder, Late, ListError, Listed};
use glint_core::access::Access;
use glint_core::archive::Forgotten;
use glint_core::fsx::Fingerprint;
use glint_core::host::async_runtime::JoinError;
use glint_core::host::ipc::Channel;
use glint_core::index::Elsewhere;
use glint_core::links;
use glint_core::plugins::{Carried, Step};
use glint_core::recycle::Held;
use glint_core::shell::Mover;
use glint_core::thumbs::FolderIcon;
use glint_model::better_names::Told;
use glint_model::covers::Covers;
use glint_model::location::{Location, Moves};
use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// A future the model awaits on the UI thread (so it needn't be `Send`).
pub type Fut<T> = Pin<Box<dyn Future<Output = T>>>;

/// A typed location, checked: a file resolves too, so its folder can be opened with it selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved {
    /// A folder or a place, which opens as it is. An archive and the folders in it count.
    Folder(Location),
    /// A file, whose folder opens with it selected.
    File(PathBuf),
}

/// Things the model does that nobody waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The folder shown, for the file dialog jump: Ctrl+Alt+G or Ctrl+G in a file dialog (`report_folder`, dialogs.rs).
    ReportFolder(String),
    /// The folders shown now, for the next start to read ahead (`startup_hint`, startup.rs).
    StartupHint(Vec<String>),
    /// The first folder was painted: with `GLINT_BENCH_START` set, the time since start is written and Glint
    /// quits (`bench_first_folder`, startup.rs; a no-op otherwise).
    BenchFirstFolder,
}

/// The drives, phones and WSL distributions, as [`Source::drives`] reads them.
#[derive(Debug)]
pub struct DriveList {
    /// All of them. One that is slow to answer is there as it was known before, or without its name and size.
    pub drives: Vec<Drive>,
    /// What wasn't quick enough for the list.
    pub late: async_channel::Receiver<Late>,
}

/// Everything the explorer reads from or tells to the outside world.
pub trait Source {
    /// A folder (or archive, remote, Recycle Bin, Recent, Gallery) listed and decoded. Never called for This PC.
    fn list(&self, location: &Location) -> Fut<Result<Listed, ListError>>;
    /// The folder's own last-write time in ms: a prefetched listing is good while it's the same.
    fn stamp(&self, location: &Location) -> Fut<Option<f64>>;
    /// The drives, phones and WSL distributions. It fails only when core's task gave no answer.
    fn drives(&self) -> Fut<Result<DriveList, JoinError>>;
    /// Home, Desktop, Documents… with their paths (the ones this PC has).
    fn known_folders(&self) -> Fut<Vec<KnownFolder>>;
    /// Checks a typed location, given with the spaces typed around it: a name on the disk may end in one.
    fn resolve(&self, text: &str) -> Fut<Result<Resolved, ResolveError>>;
    /// Opens a file as a double-click in File Explorer does; a shortcut to a folder comes back as that folder.
    fn open_item(&self, path: &Path) -> Fut<Result<Option<PathBuf>, OpenError>>;
    /// Get access to a folder Windows keeps closed. `Err(AccessError::Cancelled)` when the approval was declined.
    fn grant_access(&self, folder: &Path) -> Fut<Result<Access, AccessError>>;
    /// Watches exactly these folders; each change raises core's "dir-changed". A watch can end without a word: with
    /// `again` each folder is watched anew, and one that may have changed unheard is told as stale. Returns whether it
    /// took (false when there is no window yet to watch for: the model asks again at its next change).
    fn watch(&self, folders: Vec<PathBuf>, again: bool) -> bool;
    /// Fire and forget.
    fn effect(&self, effect: Effect);

    /// A copy, move, rename, delete or restore through Windows' own file engine: its progress and conflict dialogs
    /// belong to the main window. `mover` says who moves what only needs a rename. Says what became of each item.
    fn file_op(&self, op: FileOp, mover: Mover) -> Fut<Result<Performed, FileOpError>>;
    /// Does the steps of a plugin's plan, each with its number, by the same operations (`plugins::carry_out`). `at` hears
    /// how many are done, and `stop` keeps the next ones from being begun. Why it ended early is in what it gives.
    fn carry_out(
        &self,
        steps: Vec<(usize, Step)>,
        mover: Mover,
        stop: Arc<AtomicBool>,
        at: Channel<usize>,
    ) -> Fut<Carried>;
    /// Adds a copy or move to Glint's copy queue (`queue_add`): the job's id. The queue tells how it goes with
    /// core's "copy-queue" event.
    fn queue_add(
        &self,
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        verify: bool,
    ) -> Fut<Result<u64, QueueError>>;
    /// Puts files on the clipboard, copied or cut, the way File Explorer does.
    fn clipboard_set_files(&self, paths: Vec<PathBuf>, mode: ClipboardMode) -> Fut<Result<(), ClipboardError>>;
    /// The files copied or cut, here or in File Explorer, if the clipboard holds any.
    fn clipboard_get_files(&self) -> Fut<Result<Option<ClipboardFiles>, ClipboardError>>;
    /// Empties the clipboard.
    fn clipboard_clear(&self) -> Fut<Result<(), ClipboardError>>;
    /// Paste with no files on the clipboard: its picture or text as a new file in `folder`; the file made.
    fn clipboard_paste_file(&self, folder: &Path) -> Fut<Result<Option<PathBuf>, ClipboardError>>;
    /// Paste as link: links to `sources` made in `dest` (junctions, hardlinks, shortcuts), what was made and what
    /// couldn't be (`glint_core::links::paste_as_links`). It fails only when core's task gave no answer.
    fn paste_as_links(&self, sources: Vec<PathBuf>, dest: PathBuf) -> Fut<Result<links::Report, JoinError>>;
    /// Empties the Recycle Bin, every drive's, without asking: whether it's empty now (false when it was cancelled).
    fn recycle_empty(&self) -> Fut<Result<bool, FileOpError>>;
    /// What the Recycle Bin holds, on all the drives together. `None` where that isn't known (`glint_core::recycle::held`).
    fn recycle_held(&self) -> Fut<Option<Held>>;
    /// A folder or empty file in `parent`, numbered like Explorer when the name is taken: its path.
    fn create_entry(&self, parent: &Path, name: &str, item: NewItem) -> Fut<Result<PathBuf, CreateError>>;
    /// The kinds of file File Explorer's New menu has on this PC (`new_kinds`).
    fn new_kinds(&self) -> Fut<Result<Vec<NewKind>, NewMenuError>>;
    /// Makes a file of the kind with extension `ext` in `folder`: its path, or `None` when its app hasn't made
    /// it within a few seconds.
    fn new_file(&self, folder: &Path, ext: &str) -> Fut<Result<Option<PathBuf>, NewMenuError>>;
    /// Ejects a drive: a USB drive made safe to remove, a mounted disc image, a disc.
    fn eject(&self, path: &str) -> Fut<Result<(), EjectError>>;

    /// Extracts files and folders from archives (or downloads them from a remote connection) into a new staging folder,
    /// keeping their folders. Each tab works in its own `lane`; `progress` hears how far it has come, from any thread.
    /// Files that can't be had are in [`Staged::skipped`]; it is an `Err` when nothing could be, and
    /// `Err(ArchiveError::Cancelled)` when [`Source::cancel_stage`] stopped it.
    fn stage(
        &self,
        paths: Vec<String>,
        purpose: StagePurpose,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Staged, ArchiveError>>;
    /// Whether another program has files on the clipboard that have no path, and that it makes once they are asked for:
    /// attachments copied in Outlook, what was copied in a Remote Desktop window.
    fn clipboard_promises(&self) -> bool;
    /// Writes the files that another program offers without a path into a new staging folder, as
    /// [`stage`](Source::stage) does with those of an archive.
    fn stage_promised(&self, promise: Promise, lane: &str, progress: ProgressSink)
    -> Fut<Result<Staged, ArchiveError>>;
    /// Compress to: files and folders on disk into a new archive, numbered like Explorer's if its name is taken.
    fn compress(
        &self,
        request: CompressRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>>;
    /// Files and folders on disk added to a folder of a zip or a 7z, a name already there numbered. An add that fails or
    /// is stopped leaves the archive as it was, and those to the same archive wait for each other.
    fn add_to_archive(
        &self,
        request: AddRequest,
        lane: &str,
        progress: ProgressSink,
    ) -> Fut<Result<Packed, ArchiveError>>;
    /// Extract here: the archive on disk into a new folder next to it, named after it; a single compressed file
    /// (.gz...) comes out as the file itself. The folder (or file) is [`Staged::folder`].
    fn extract_here(&self, path: &Path, lane: &str, progress: ProgressSink) -> Fut<Result<Staged, ArchiveError>>;
    /// Stops the lane's running staging, compression or extraction. Not waited for.
    fn cancel_stage(&self, lane: &str);
    /// Whether the file at `path` is a copy that [`stage`](Source::stage) made, which goes when it is no longer needed.
    fn is_staged(&self, path: &Path) -> bool;
    /// Deletes a staging folder once its contents are copied.
    fn unstage(&self, folder: &Path) -> Fut<Result<(), ArchiveError>>;
    /// Forgets the passwords of archives that nothing has used for `unused`, with all that was read with them. Somebody is
    /// looking at the places `shown`, which uses the passwords of the archives they are in.
    fn forget_passwords(&self, shown: &[String], unused: Duration) -> Forgotten;
    /// How long nobody has touched the PC's keyboard or mouse.
    fn idle(&self) -> Duration;
    /// One file in an archive extracted to a read-only temporary copy, made once and reused: its
    /// path.
    fn extract_file(&self, path: &str) -> Fut<Result<PathBuf, ArchiveError>>;
    /// Mounts a disc or disk image as a drive: the drive (`F:\`) if one showed up.
    fn mount_image(&self, path: &Path) -> Fut<Result<Option<String>, MountError>>;
    /// Whether opening this image mounts it: Windows' own Mount is its default app.
    fn mounts_by_default(&self, path: &Path) -> Fut<bool>;
    /// A file in a shadow copy copied to a temporary folder, read-only, for its app to open.
    fn version_copy(&self, path: &Path) -> Fut<Result<PathBuf, VersionError>>;
    /// Opens a file on disk the way `how` says.
    fn open_with(&self, path: &Path, how: &OpenHow) -> Fut<Result<(), OpenWithError>>;
    /// Whether every one of these is still on disk (a drag's extracted copies may be gone by the next drag).
    fn all_exist(&self, paths: Vec<PathBuf>) -> Fut<bool>;
    /// Which of these are gone from the disk (search results brought back from the history). Only an answer of "not
    /// there" counts: a path Windows won't say anything about (closed to this account, a share that's offline) is
    /// not gone.
    fn missing(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>>;
    /// Where what was at `path` is, when it, or a folder it was in, isn't there any more and instant search knows.
    fn elsewhere(&self, path: PathBuf) -> Fut<Option<Elsewhere>>;
    /// Which of these are folders on disk. Only a sure answer counts: a path Windows won't say anything about is left
    /// out, and so is one on a hard disk that stands still, which isn't started for this.
    fn folders_among(&self, paths: Vec<PathBuf>) -> Fut<Vec<PathBuf>>;
    /// The [`Fingerprint`] of what is at each of these paths now; `None` where nothing is, or Windows won't say.
    fn fingerprints(&self, paths: Vec<PathBuf>) -> Fut<Vec<Option<Fingerprint>>>;

    /// Starts a name search of `roots` for `query` in `lane`: the stream of what it says, ending with the search. Each
    /// tab searches in its own lane (its id), so a newer search in a tab ends that tab's older one and no other. An
    /// `Err` is a query core refuses (a bad filter, nothing to look for).
    fn find(
        &self,
        lane: &str,
        roots: Vec<String>,
        query: String,
        options: FindOptions,
    ) -> Fut<Result<async_channel::Receiver<Found>, FindError>>;
    /// Ends the lane's search, if one runs. A search started after this call isn't touched by it.
    fn cancel_find(&self, lane: &str);
    /// How instant search stands (`IndexInfo`), or `None` when that can't be said.
    fn search_index(&self) -> Fut<Option<SearchIndex>>;
    /// Starts a search inside files; what it finds arrives as core's `search-event`s
    /// ([`Explorer::inside_heard`](super::Explorer::inside_heard)). A search replaced by a newer one, or stopped
    /// while it starts, resolves to `Err(InsideError::Cancelled)`.
    fn inside_start(&self, request: InsideRequest) -> Fut<Result<(), InsideError>>;
    /// Stops the search inside files that runs. Never waits on the UI thread. A search started after this call isn't
    /// touched by it.
    fn inside_cancel(&self);
    /// These files as rows: each with its size and date as they are on disk now (a search inside files names
    /// only their paths). One that can't be read still gets its row.
    fn entries_of(&self, paths: Vec<PathBuf>) -> Fut<Vec<glint_model::entries::FileEntry>>;
    /// The files that stand for `folder` on its picture, from the first of its items; none when it can't be read.
    /// Looked up when nothing else wants the disk. One no longer waited for (its future dropped) isn't looked up.
    fn covers(&self, folder: &Path) -> Fut<Covers>;
    /// The icon that `folder` was given in Windows, if it was, looked for no further than `reach`. An error when that can't
    /// be told now.
    fn folder_icon(&self, folder: &Path, reach: Reach) -> Fut<io::Result<Option<FolderIcon>>>;
    /// What a file on this PC says of itself that a name can be made of. One no longer waited for (its future dropped)
    /// isn't begun, and a document is left in the middle.
    fn told(&self, path: &Path) -> Fut<Told>;

    /// Shows items in File Explorer with them selected, one window for each folder they are in.
    fn reveal(&self, paths: Vec<PathBuf>) -> Fut<Result<(), RevealError>>;
    /// Takes items out of Recent; the files stay where they are.
    fn forget_recent(&self, paths: Vec<String>) -> Fut<Result<(), ShellError>>;
    /// Says whether Glint keeps its own list of recent files, as Settings has it: what is opened is noted in it, and
    /// Recent lists it.
    fn keep_recent(&self, on: bool);
    /// Says whether listings and folder sizes tell what is taken up on the disk too, as Settings has it.
    fn want_on_disk(&self, on: bool);
    /// Says whether searches by name and folder sizes ask an installed Everything first, as Settings has it.
    fn want_everything(&self, on: bool);
    /// What Everything answers for. `None` while it doesn't.
    fn everything(&self) -> Fut<Option<Beside>>;
    /// How many files Glint's own list of recent files has.
    fn count_recent(&self) -> Fut<usize>;
    /// Takes Glint's own list of recent files along with what was renamed or moved.
    fn recent_follows(&self, moves: Moves) -> Fut<()>;
    /// Empties Glint's own list of recent files, and gives what it held, for [`Source::restore_recent`].
    fn clear_recent(&self) -> Fut<io::Result<Vec<u8>>>;
    /// Puts back what [`Source::clear_recent`] gave, beside what was noted since.
    fn restore_recent(&self, held: Vec<u8>) -> Fut<io::Result<()>>;
    /// Sets the desktop background.
    fn set_wallpaper(&self, path: &Path) -> Fut<Result<(), ShellError>>;
    /// Turns a picture a quarter, as `turn` says, in place.
    fn rotate_image(&self, path: &Path, turn: QuarterTurn) -> Fut<Result<(), ShellError>>;
    /// Keeps cloud files on this device, frees up their space or leaves them to Windows.
    fn set_cloud_pin(&self, paths: Vec<PathBuf>, state: PinState) -> Fut<Result<(), ShellError>>;
    /// The sizes of a folder's subfolders: from the index when it has the folder, else with pdu (an archive's folders
    /// are in its list). With `index_only` it is an `Err` instead of running pdu when the index can't answer. Each tab
    /// measures in its own `lane`; `Err(SizesError::Cancelled)` when [`Source::cancel_folder_sizes`] stopped it.
    fn folder_sizes(&self, path: &str, lane: &str, index_only: bool) -> Fut<Result<Measured, SizesError>>;
    /// Stops the lane's measuring. Not waited for.
    fn cancel_folder_sizes(&self, lane: &str);
}
