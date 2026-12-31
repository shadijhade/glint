//! A fake disk for the model tests: folders with entries, held in memory, behind the same
//! [`Source`](super::Source) the app uses for glint-core. Listings can be held back and released, to test results that
//! arrive out of order.

use super::actions_types::{Measured, PinState, QuarterTurn};
use super::archive_types::{AddRequest, CompressRequest, OpenHow, StagePurpose};
use super::everything::Beside;
use super::find_types::{FindOptions, Found, SearchIndex};
use super::folder_icons::Reach;
use super::ops_types::{ClipboardFiles, FileOp, JobKind, NewKind};
use super::source::{Effect, Resolved};
use super::types::{Drive, KnownFolder, Late, ListKind};
use glint_core::archive::Forgotten;
use glint_core::index::Elsewhere;
use glint_core::marks::carry::Uncarried;
use glint_core::shell::Mover;
use glint_core::thumbs::FolderIcon;
use glint_model::better_names::Told;
use glint_model::entries::{
    FileEntry, FoldersAt, InArchive, RawEntry, Sort, SortKey, attr, sort_entries, with_details,
};
use glint_model::paths::into_text;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

mod actions;
mod archives;
mod disk;
mod harness;
mod operations;
mod search;
mod source;

pub use harness::{EventRig, ExplorerRig, GoAsserts, GoSettles, explorer_on_disk, indexed, rows_drawn, tab_names};
pub use search::{fd_said, inside_event, inside_match};

/// A file entry in `dir`.
#[must_use]
pub fn file(dir: &str, name: &str, size: u64, modified: i64) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            size,
            modified,
            ..Default::default()
        },
        dir,
    )
}

/// A folder entry in `dir`.
#[must_use]
pub fn folder(dir: &str, name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            dir: true,
            attrs: attr::DIRECTORY,
            ..Default::default()
        },
        dir,
    )
}

/// A hidden file entry in `dir`.
#[must_use]
pub fn hidden(dir: &str, name: &str) -> FileEntry {
    with_details(
        RawEntry {
            name: name.into(),
            attrs: attr::HIDDEN,
            ..Default::default()
        },
        dir,
    )
}

/// The path `before`, the UTF-16 unit `unit`, then `after`. With a lone surrogate for `unit` it names an item that
/// Windows allows and no `String` can hold.
#[must_use]
pub fn path_with_unit(before: &str, unit: u16, after: &str) -> PathBuf {
    let units: Vec<u16> = before
        .encode_utf16()
        .chain([unit])
        .chain(after.encode_utf16())
        .collect();
    PathBuf::from(OsString::from_wide(&units))
}

/// A file entry at `path`, named as `path` names it (with an unpaired surrogate, too).
#[must_use]
pub fn file_at(path: &Path, size: u64, modified: i64) -> FileEntry {
    with_details(
        RawEntry {
            name: path.file_name().unwrap_or_default().to_os_string(),
            size,
            modified,
            ..Default::default()
        },
        path.parent().unwrap_or_else(|| Path::new("")),
    )
}

/// What the fake holds for one folder.
struct Folder {
    entries: Vec<FileEntry>,
    stamp: f64,
    denied: bool,
    /// Listed as a folder in an archive (read-only), when set.
    archive: Option<InArchive>,
    /// Listed from instant search's index: Windows keeps the folder closed to this account.
    from_index: bool,
    /// A Windows share Windows won't open, and why (glint-core's remote/smb.rs).
    trouble: Option<glint_core::remote::smb::Trouble>,
    /// Listing it fails for this kind, saying this.
    failure: Option<(ListKind, String)>,
}

/// What a test makes the file operations do.
#[derive(Default)]
struct OpAnswers {
    /// A New menu file whose app has not made it yet.
    new_pending: bool,
    /// The next operation is cancelled by the person.
    cancel: bool,
    /// The most bytes an item may have to go to the Recycle Bin, when there is a limit.
    bin_limit: Option<u64>,
    /// There is no Recycle Bin.
    no_bin: bool,
    /// An item that another program has open.
    in_use: Option<PathBuf>,
    /// A drive or share that doesn't answer, by a folder on it.
    away: Option<PathBuf>,
    /// The marks that the next operation leaves behind.
    uncarried: Vec<Uncarried>,
}

#[derive(Default)]
struct State {
    folders: HashMap<String, Folder>,
    /// Listings held back until released: path (lower case) to the gate's receiver.
    gates: HashMap<String, async_channel::Receiver<()>>,
    /// Reads of a path as a row (`entries_of`) held back the same way.
    row_gates: HashMap<String, async_channel::Receiver<()>>,
    drives: Vec<Drive>,
    /// Reading the drives waits here until released.
    drives_gate: Option<async_channel::Receiver<()>>,
    late_drives: Option<async_channel::Receiver<Late>>,
    known: Vec<KnownFolder>,
    resolves: HashMap<String, Resolved>,
    opens: HashMap<PathBuf, Option<PathBuf>>,
    watched: Vec<Vec<PathBuf>>,
    /// How many times the watched folders were to be looked at again.
    looks: usize,
    effects: Vec<Effect>,
    listed: Vec<String>,
    /// What instant search knows of an item that isn't where it was.
    elsewhere: Option<Elsewhere>,
    /// The folders asked for what stands for them ([`Source::covers`](super::Source::covers)), in order.
    looked_into: Vec<PathBuf>,
    /// The icons that folders were given in Windows, and those asked for one, in order.
    folder_icons: HashMap<PathBuf, FolderIcon>,
    icons_asked: Vec<(PathBuf, Reach)>,
    /// What files say of themselves.
    told: HashMap<PathBuf, Told>,
    window: bool,
    bin_seq: u64,
    /// How many times it was asked what the Recycle Bin holds.
    bin_asked: usize,
    clipboard: Option<ClipboardFiles>,
    /// The names of the files on the clipboard that have no path.
    promised: Vec<String>,
    /// The name of the file a paste with no files on the clipboard makes (a picture or text there).
    paste_file: Option<String>,
    /// What Paste as link was asked to link, and where, in order.
    linked: Vec<(Vec<PathBuf>, PathBuf)>,
    /// What Paste as link makes of a file: a hardlink unless a test says otherwise (a clone, on a ReFS drive).
    link_kind: Option<glint_core::links::Kind>,
    new_kinds: Vec<NewKind>,
    ops: Vec<FileOp>,
    movers: Vec<Mover>,
    queued: Vec<(JobKind, Vec<PathBuf>, PathBuf, bool)>,
    queue_error: Option<glint_core::queue::Error>,
    ejected: Vec<String>,
    fail: Option<String>,
    /// How the file operations answer.
    answers: OpAnswers,
    clipboard_fail: Option<String>,
    /// File operations wait here until released (slow work).
    op_gate: Option<async_channel::Receiver<()>>,
    /// Every search started, in order.
    finds: Vec<FindCall>,
    /// The lanes asked to end, in order.
    cancelled: Vec<String>,
    /// Searches a test drives by hand: the stream a query gets, by the query.
    live_finds: HashMap<String, async_channel::Receiver<Found>>,
    /// A search that is refused (a bad filter), once.
    find_error: Option<String>,
    index: Option<SearchIndex>,
    /// How many times instant search was asked how it does.
    index_asked: usize,
    /// Every search inside files started, in order.
    inside: Vec<super::inside::InsideRequest>,
    /// How many times the search inside files was told to stop.
    inside_cancels: usize,
    /// A search inside files that can't start, once.
    inside_error: Option<String>,
    /// A test drives the searches inside files by hand (`Explorer::inside_heard`); otherwise each one ends as it
    /// starts, having found nothing.
    inside_live: bool,
    arch: ArchiveFake,
    act: ActionFake,
}

/// A measuring the fake was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct SizeCall {
    /// The folder asked to be measured, as text.
    pub path: String,
    /// The name the work runs under, which a request to stop it names.
    pub lane: String,
    /// True when only what the index holds was asked for.
    pub index_only: bool,
}

/// What the fake keeps for the menu actions: what it was asked, and what it answers.
#[derive(Default)]
struct ActionFake {
    revealed: Vec<Vec<PathBuf>>,
    forgotten: Vec<Vec<String>>,
    /// Each time it was told whether what is opened is noted for Recent.
    recent_kept: Vec<bool>,
    /// Each time it was told whether listings and folder sizes say what is taken up on the disk.
    on_disk_wanted: Vec<bool>,
    /// Each time it was told whether Everything is asked for names and folder sizes.
    everything_wanted: Vec<bool>,
    /// What Everything answers for, and how many times that was asked.
    everything: Option<Beside>,
    everything_asked: usize,
    /// What Glint's own list of recent files was to follow.
    recent_followed: Vec<glint_model::location::Moves>,
    /// What that list holds, as far as clearing it and putting it back go.
    recent_held: Vec<u8>,
    wallpapers: Vec<PathBuf>,
    rotated: Vec<(PathBuf, QuarterTurn)>,
    pins: Vec<(Vec<PathBuf>, PinState)>,
    sizing: Vec<SizeCall>,
    sizes_stopped: Vec<String>,
    /// Measuring waits here until released (slow work).
    sizes_gate: Option<async_channel::Receiver<()>>,
    /// Folders the index has (lower-case keys): measured as "index", and the only ones an index-only ask answers.
    indexed: HashSet<String>,
    /// What a folder measures to when a test says so (lower-case keys).
    measured: HashMap<String, Measured>,
    /// The next call of this kind ("reveal"...) fails with this.
    fail: HashMap<&'static str, String>,
    /// Pictures that can't be turned (lower-case keys), with the reason.
    fail_rotate: HashMap<String, String>,
}

/// What the fake keeps for archives, disk images and previous versions.
#[derive(Default)]
struct ArchiveFake {
    stage_seq: u32,
    /// Staging, compressing and extracting wait here until released (slow work).
    gate: Option<async_channel::Receiver<()>>,
    /// Sent to the progress sink when a staging starts.
    progress: Vec<(u64, u64)>,
    stages: Vec<StageCall>,
    compressions: Vec<(CompressRequest, String)>,
    /// Each adding to an archive asked for, with its lane.
    additions: Vec<(AddRequest, String)>,
    extractions: Vec<(PathBuf, String)>,
    /// The lanes asked to stop.
    stopped: Vec<String>,
    unstaged: Vec<PathBuf>,
    extracted_files: Vec<String>,
    mounted: Vec<PathBuf>,
    /// The drive the next mount gives (and adds to the drives).
    mount_drive: Option<String>,
    mounts_by_default: bool,
    version_copies: Vec<PathBuf>,
    opened: Vec<(PathBuf, OpenHow)>,
    /// The next archive call fails saying this.
    fail: Option<String>,
    /// The next staging, compressing or extracting is stopped.
    stop: bool,
    /// The next open fails with this.
    fail_open: Option<String>,
    /// Items that can't be extracted (lower-case path to reason).
    skip: HashMap<String, String>,
    /// Items that change while they are packed (lower-case paths).
    changing: HashSet<String>,
    /// What an archive file extracts to (lower-case path to names and sizes); a readme otherwise.
    contents: HashMap<String, Vec<(String, u64)>>,
    /// A single compressed file (lower-case path) extracts as this one file.
    single: HashMap<String, String>,
    passwords: PasswordFake,
}

/// What the fake keeps for the passwords of archives.
#[derive(Default)]
struct PasswordFake {
    /// Each time some were to be forgotten: the places looked at, and how long one may have been unused.
    asked: Vec<(Vec<String>, Duration)>,
    /// What the next time forgets, and whether others are left then.
    next: Forgotten,
    /// How long nobody has touched the keyboard or the mouse.
    idle: Duration,
}

/// A staging the fake was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct StageCall {
    /// Paths of the items to extract.
    pub paths: Vec<String>,
    /// Why they are extracted.
    pub purpose: StagePurpose,
    /// The name the work runs under, which a request to stop it names.
    pub lane: String,
}

/// Where the fake stages what it extracts. Each staging gets a folder named with this and a counter.
pub const STAGE_ROOT: &str = "C:\\Temp\\Glint\\stage";
/// The folder where the fake puts a copy of a file in an archive that is opened.
pub const OPEN_ROOT: &str = "C:\\Temp\\Glint\\open";
/// The folder where the fake puts the copy of a previous version.
pub const VERSION_ROOT: &str = "C:\\Temp\\Glint\\Previous versions";

/// A search the fake was asked to start.
#[derive(Clone, Debug, PartialEq)]
pub struct FindCall {
    /// The name the search runs under, which a request to cancel it names.
    pub lane: String,
    /// The folders to search.
    pub roots: Vec<String>,
    /// The words searched for.
    pub query: String,
    /// The filters and switches of the search.
    pub options: FindOptions,
}

/// Where the fake keeps what is in the Recycle Bin (the listing of the bin itself holds only their entries).
const BIN_STORE: &str = "C:\\$Recycle.Bin";

/// The fake disk and the source reading it. Cloning shares the disk.
#[derive(Clone, Default)]
pub struct FakeDisk {
    state: Rc<RefCell<State>>,
}

/// The fake's key for a folder: its path as lowercase text without a closing separator. A test's paths are Unicode,
/// so the text stands for the path.
fn key(path: impl AsRef<Path>) -> String {
    into_text(path.as_ref()).trim_end_matches(['\\', '/']).to_lowercase()
}

fn empty_folder() -> Folder {
    Folder {
        entries: Vec::new(),
        stamp: 1.0,
        denied: false,
        archive: None,
        from_index: false,
        trouble: None,
        failure: None,
    }
}

fn sorted(entries: Vec<FileEntry>) -> Vec<FileEntry> {
    sort_entries(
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
    )
}

/// Takes the failure asked for `kind`, once.
fn failure(state: &Rc<RefCell<State>>, kind: &'static str) -> Option<String> {
    state.borrow_mut().act.fail.remove(kind)
}

/// One of core's errors that says `message`, for a call a test asked to fail.
fn core_error<E: From<std::io::Error>>(message: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> E {
    std::io::Error::other(message).into()
}

/// Waits while the gate is held; true when the lane was asked to stop meanwhile (the ask is used up).
async fn held_and_stopped(
    state: &Rc<RefCell<State>>,
    gate: Option<async_channel::Receiver<()>>,
    lane: &str,
    stopped: fn(&mut State) -> &mut Vec<String>,
) -> bool {
    if let Some(gate) = gate {
        let _ = gate.recv().await;
    }
    let mut state = state.borrow_mut();
    let list = stopped(&mut state);
    match list.iter().position(|l| l == lane) {
        Some(at) => {
            list.remove(at);
            true
        }
        None => false,
    }
}
