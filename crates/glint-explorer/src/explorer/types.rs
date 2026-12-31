//! The explorer's plain types: ids, load states, drives, events and the notices views turn into toasts.
//!
//! Nothing here touches GPUI or the disk, so it is all easy to test.

use super::find_types::{FindEngine, Wider};
use glint_core::index::Elsewhere;
use glint_model::entries::{FileEntry, InArchive};
use glint_model::location::{Location, Place};
use glint_model::paths::{is_root, is_shadow_path, shadow_name};
use std::fmt;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Why a search failed ([`FindRun::error`]), for the views that word it.
pub use super::errors::FindError;
/// Why a search inside files couldn't start ([`InsideFailure::Start`]).
pub use super::errors::InsideError;
pub use glint_model::paths::KnownId;
pub use glint_model::store::ViewMode;

/// A tab's identity: a number ([`fmt::Display`] prints "tab1"). Ids are never reused within one
/// [`Explorer`](super::Explorer).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(pub u32);

impl fmt::Display for TabId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "tab{}", self.0)
    }
}

/// A pane of the window: its tabs in order, and the one on screen. A further folder of a set has a pane with one tab, its
/// own ([`TabSet`](super::TabSet)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pane {
    /// The pane's tabs, first to last.
    pub tabs: Vec<TabId>,
    /// The tab on screen, one of `tabs`.
    pub active: TabId,
}

impl Pane {
    /// A pane with one tab.
    pub(super) fn of(tab: TabId) -> Self {
        Self {
            tabs: vec![tab],
            active: tab,
        }
    }

    /// What is under a number that no pane has now.
    pub(super) fn free() -> Self {
        Self {
            tabs: Vec::new(),
            active: TabId(0),
        }
    }

    /// Whether this is only a number that no pane has now.
    #[must_use]
    pub fn is_free(&self) -> bool {
        self.tabs.is_empty()
    }
}

/// A folder handed to Glint from outside (File Explorer's "open with Glint", a double-click, the command line):
/// `select` is an item in it to select. Comes from the launch module (`platform::launch`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LaunchTarget {
    /// The folder to open.
    pub path: Location,
    /// The item to select once the folder is open, or `None` to select nothing.
    pub select: Option<PathBuf>,
}

/// A known folder (Home, Desktop…), with its path (no trailing separator).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnownFolder {
    /// Which known folder this is.
    pub id: KnownId,
    /// The folder's name in English, the same for every language of the interface.
    pub name: &'static str,
    /// Where it is on disk now, without a trailing separator.
    pub path: PathBuf,
}

/// A drive (or WSL distribution) and what kind of volume it is, as core's `list_drives` reports them.
pub use glint_core::fsx::{Drive, DriveKind, Late};

/// "Local Disk (C:)", like Explorer, "Ubuntu (WSL)" for WSL2 distributions, or a phone's name alone. What a drive with no
/// label is called is in the interface's language.
#[must_use]
pub fn drive_name(drive: &Drive) -> String {
    let label = match drive.kind {
        // It has no letter, and its path says no more than its name.
        DriveKind::Device => return drive.label.clone(),
        _ if !drive.label.is_empty() => drive.label.clone().into(),
        DriveKind::Fixed => crate::t!("Local Disk"),
        DriveKind::External(_) | DriveKind::Removable => crate::t!("USB Drive"),
        DriveKind::Network => crate::t!("Network Drive"),
        DriveKind::Cdrom => crate::t!("DVD Drive"),
        DriveKind::Ram => crate::t!("RAM Disk"),
        DriveKind::Wsl => crate::t!("Linux"),
        DriveKind::Unknown => crate::t!("Drive"),
    };
    if drive.kind == DriveKind::Wsl {
        format!("{label} (WSL)")
    } else {
        format!("{label} ({})", drive.path.strip_suffix('\\').unwrap_or(&drive.path))
    }
}

/// What goes when `drive` is ejected, by name: the drive, and with a USB hard disk the others of `drives` that are on it,
/// as "Photos (E:) and Films (F:)".
#[must_use]
pub fn eject_name(drive: &Drive, drives: &[Drive]) -> String {
    let goes_with_it = |other: &&Drive| {
        matches!(drive.kind, DriveKind::External(_)) && other.kind == drive.kind && other.path != drive.path
    };
    let others = drives.iter().filter(goes_with_it).map(drive_name);
    glint_model::i18n::list(&std::iter::once(drive_name(drive)).chain(others).collect::<Vec<_>>())
}

/// The drive whose root `location` is, in any case and with or without a closing separator.
#[must_use]
pub fn drive_at<'a>(drives: &'a [Drive], location: &Location) -> Option<&'a Drive> {
    // glint-core names a drive's root as text.
    drives.iter().find(|d| location.same(&Location::parse(&d.path)))
}

/// "This PC", "Recycle Bin", a drive's name, or the folder's. The fixed names ("This PC", "Recycle Bin", "Recent",
/// "Gallery") are in the interface's language; a folder's own name is as it is, and a plugin's page is called what its
/// `plugin.json` calls it.
#[must_use]
pub fn tab_name(location: &Location, drives: &[Drive]) -> String {
    match location {
        Location::Place(Place::ThisPc) => return crate::t!("This PC").to_string(),
        Location::Place(Place::RecycleBin) => return crate::t!("Recycle Bin").to_string(),
        Location::Place(Place::Recent) => return crate::t!("Recent").to_string(),
        Location::Place(Place::Gallery) => return crate::t!("Gallery").to_string(),
        Location::Place(Place::Plugin(place)) => return place.label().to_string(),
        Location::Device(_) => return location.base_name().into_owned(),
        Location::Disk(_) | Location::Archive { .. } => {}
    }
    // The rules for shadow copies are text, and a root no drive has is named by its path.
    let path = location.text();
    if is_shadow_path(&path) && is_root(&path) {
        return shadow_name(&path);
    }
    if !location.is_root() {
        return location.base_name().into_owned();
    }
    match drive_at(drives, location) {
        Some(drive) => drive_name(drive),
        None => path.into_owned(),
    }
}

/// Why a folder couldn't be listed, as glint-core says it.
pub use glint_core::fsx::{ListError, ListKind};

/// A folder's contents as the engine read them, decoded: what a tab shows (the entries are shared rather than copied,
/// since views, rows and prefetches all hold them).
#[derive(Clone, Debug)]
pub struct Listed {
    /// The folder that was listed.
    pub path: Location,
    /// In the order the engine sent them: folders first, natural name order ("presorted").
    pub entries: Arc<[FileEntry]>,
    /// Milliseconds the engine spent enumerating and sorting (or reading the archive's list).
    pub elapsed: f64,
    /// Set for a folder in an archive (read-only).
    pub archive: Option<InArchive>,
    /// Listed from instant search's index: Windows keeps the folder closed to this account.
    pub from_index: bool,
}

impl Listed {
    /// Which engine produced it.
    #[must_use]
    pub fn engine(&self) -> Engine {
        if let Some(archive) = &self.archive {
            Engine::Archive(archive.format)
        } else if self.from_index {
            Engine::Index
        } else if matches!(
            self.path,
            Location::Place(Place::RecycleBin | Place::Recent | Place::Gallery)
        ) {
            Engine::Place
        } else {
            Engine::Disk
        }
    }
}

/// Who answered for a folder: shown in the status bar beside the time it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// Win32's enumeration of a folder on disk (or on a share).
    Disk,
    /// An archive's own list of entries; the format's label ("zip", "7z"…).
    Archive(&'static str),
    /// Instant search's index (a folder Windows keeps closed to this account).
    Index,
    /// The Recycle Bin, Recent or the Gallery.
    Place,
    /// This PC or a plugin's page: no listing.
    Page,
}

/// A folder Windows doesn't let this account open: its tab says why, and what can be done about it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NoAccess {
    /// On another computer, which decides who may open it: File Explorer can ask for another user name and password.
    pub remote: bool,
    /// Get access was asked for, and even administrators may not change who opens it.
    pub refused: bool,
    /// Get access gave this account permission, yet a rule in the folder's permissions denies it.
    pub still_denied: bool,
    /// A Windows share Windows won't open, and why, when the folder view can help: a sign-in right there, or waking
    /// its server.
    pub share: Option<glint_core::remote::smb::Trouble>,
}

impl NoAccess {
    /// Whether [`Explorer::get_access`](super::Explorer::get_access) may open the folder.
    #[must_use]
    pub fn can_get(&self) -> bool {
        !self.remote && !self.refused
    }
}

/// How much of a tab's folder is there to show.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    /// Never listed: a tab that hasn't been shown yet (a restored tab opens its folder when first shown).
    Idle,
    /// The first listing is being read. (A tab that already shows a folder keeps showing it while the next
    /// one is read; [`Tab::loading`](super::Tab::loading) says so.)
    Loading,
    /// The first listing failed, with the reason. (When a tab already shows a folder, a failed navigation
    /// leaves it as it was and raises [`Notice::CannotOpen`] instead.)
    Failed(String),
    /// Windows keeps the folder closed to this account. The tab may still list what the index has in it.
    NoAccess(NoAccess),
    /// Listed: how long the engine took, and which one it was.
    Ready(Loaded),
}

/// What a finished listing tells about itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loaded {
    /// Milliseconds the engine spent reading the folder (`Listing.elapsed`).
    pub read_ms: f64,
    /// Which engine read the folder.
    pub engine: Engine,
}

/// What a search's answer is not: all of what was asked for, or exactly as it was typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caveats {
    /// The search stopped at the results limit.
    pub limited: bool,
    /// Nothing matched as typed: these are close matches.
    pub fuzzy: bool,
    /// Hidden items weren't searched, as they weren't shown when it began.
    pub no_hidden: bool,
}

/// A name search's run, in a tab: while it exists the tab shows its `entries` instead of the folder's listing, and
/// navigating away drops it. The methods that make and end it are in `find.rs`
/// ([`Explorer::run_find`](super::Explorer::run_find) and the rest).
#[derive(Clone, Debug, Default)]
pub struct FindRun {
    /// Tells this run from the run it replaced, so that a late answer for the old one is ignored.
    pub id: u64,
    /// The words searched for; empty for a flat view, which lists every file below the folder instead.
    pub query: String,
    /// A flat view (Ctrl+B): every file in the folder and its subfolders as one list, not the answer to words.
    /// It is a search with nothing to match, so it streams, sorts, groups and renames as results do.
    pub flat: bool,
    /// Who answers; None until known.
    pub engine: Option<FindEngine>,
    /// Folder searched (with its subfolders); This PC searches every drive.
    pub scope: Location,
    /// How much more widely than Settings say it was asked to search.
    pub wider: Wider,
    /// The matches found so far, in the order they arrived.
    pub entries: Arc<[FileEntry]>,
    /// Matches that were deleted or moved away since, for Undo to bring back (`gone.rs`).
    pub lost: Arc<[FileEntry]>,
    /// The same folder was searched again, and no name was found yet: `entries` are the older search's, but for the
    /// files this one has found by their contents ([`Inside::only`]).
    pub kept: bool,
    /// True until the last answer has arrived or the search was stopped.
    pub running: bool,
    /// How long the search took, once it has ended (zero while it runs), by the executor's clock.
    pub elapsed: Duration,
    /// How far the answer falls short of what was typed.
    pub caveats: Caveats,
    /// Why the search failed, if it did. It is worded where it is shown, in the interface's language then.
    pub error: Option<Arc<FindError>>,
    /// What it didn't look in, as Settings → Search set it. The views word it.
    pub skipped: Vec<NotSearched>,
    /// What the same words found inside files (`inside.rs`): their files are among `entries` too.
    pub inside: Inside,
}

impl FindRun {
    /// What the same search is asked with again: where it ran, and as widely.
    #[must_use]
    pub fn again(&self) -> Wider {
        Wider {
            scope: Some(self.scope.clone()),
            ..self.wider.clone()
        }
    }
}

/// What a search didn't look in ([`FindRun::skipped`], [`Inside::skipped`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotSearched {
    /// What a name or a wildcard of Settings → Search matches (`node_modules`, `*.tmp`), as it is typed there.
    Named(String),
    /// What `.gitignore` files list.
    GitIgnored,
}

/// Why a search inside files failed ([`Inside::error`]).
#[derive(Clone, Debug)]
pub enum InsideFailure {
    /// It couldn't start.
    Start(Arc<InsideError>),
    /// It stopped, in the words of the tool that searched (ripgrep, the documents' reader).
    Said(String),
}

/// One line that matched inside a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    /// The line's number, from 1: in the file, or among the lines at the place that `label` names.
    pub line: Option<u64>,
    /// A document's match: where it is ("p. 3", "slide 2").
    pub label: Option<String>,
    /// What matched first in it, as a place in the file's own line, in bytes.
    pub first: Option<Range<usize>>,
    /// The line, trimmed for one row, in plain and matching parts.
    pub parts: Vec<glint_model::text::Segment>,
}

/// Every file's matching lines, by path.
pub type Hits = std::collections::HashMap<String, Arc<[Hit]>>;

/// What a search found inside files (`inside.rs`). The files whose lines matched are rows like any other result:
/// the ones the name search didn't list are added to [`FindRun::entries`] and named in `only`. The search names
/// files by their paths as text, so an entry whose path isn't valid Unicode is never among them.
#[derive(Clone, Debug, Default)]
pub struct Inside {
    /// The words looked for inside files ("" when the search has none: only filters, a path, a wildcard).
    pub words: String,
    /// The files found by what is in them and not by their names.
    pub only: Arc<std::collections::HashSet<String>>,
    /// The matching lines of each file, by the file's path.
    pub hits: Arc<Hits>,
    /// The files whose every matching line is listed under their row, not only the first few
    /// ([`Explorer::expand_hits`](super::Explorer::expand_hits)).
    pub expanded: Arc<std::collections::HashSet<String>>,
    /// How many lines matched in all.
    pub matches: usize,
    /// True while the contents are still being searched.
    pub running: bool,
    /// It stopped at the result limit.
    pub limited: bool,
    /// Why the search inside files failed, if it did.
    pub error: Option<InsideFailure>,
    /// How long the search inside files took, once it has ended (core's own count when it gave one, else the
    /// executor's clock). `None` while it runs, when it was stopped before that, or another one took its place, and when
    /// none was started.
    pub took: Option<Duration>,
    /// What the files' contents weren't searched in, beside what the search by name left out too ([`FindRun::skipped`]).
    pub skipped: Arc<[NotSearched]>,
    /// The contents weren't searched because the place is big (a whole drive): the results' bar offers to.
    pub offered: bool,
}

impl Inside {
    /// Whether the lines of files were looked through, or are being. Not when that failed, nor when it was stopped before
    /// anything was found.
    #[must_use]
    pub fn looked(&self) -> bool {
        let started = self.running || !self.hits.is_empty() || self.took.is_some();
        started && !self.words.is_empty() && self.error.is_none()
    }

    /// What the lines looked through were not of ([`Inside::skipped`]). Nothing where no lines were looked through.
    #[must_use]
    pub fn left_out(&self) -> Arc<[NotSearched]> {
        if self.looked() {
            self.skipped.clone()
        } else {
            Arc::default()
        }
    }

    /// How many files have matching lines.
    #[must_use]
    pub fn files(&self) -> usize {
        self.hits.len()
    }
}

/// How to open a folder (`NavOptions`).
#[derive(Clone, Debug, Default)]
pub struct NavOptions {
    /// Paths to select once the folder is open.
    pub select: Option<Vec<PathBuf>>,
    /// When the operation began that made what is to be selected. Whoever turned to another item in the folder since stays
    /// there, and what was made is only pointed out.
    pub since: Option<Instant>,
    /// Don't record in Back/Forward history.
    pub no_history: bool,
    /// Keep the current list on screen while loading, as a refresh does.
    pub quiet: bool,
    /// Don't report failures; the caller handles them.
    pub silent: bool,
    /// The tab to open it in (default: the active one).
    pub tab: Option<TabId>,
    /// A place brought back from Back or Forward: shown as it was left (its search's results, its box, selection
    /// and scroll), and the history moves to it. Set by the history's walk (`history.rs`).
    pub restore: Option<Box<super::history::Visit>>,
}

impl NavOptions {
    /// Options for opening in `tab`.
    #[must_use]
    pub fn in_tab(tab: TabId) -> Self {
        NavOptions {
            tab: Some(tab),
            ..Default::default()
        }
    }

    /// Selecting one item.
    #[must_use]
    pub fn selecting(mut self, path: impl Into<PathBuf>) -> Self {
        self.select = Some(vec![path.into()]);
        self
    }
}

/// Things a view says to the person. The model never touches the interface. It raises one of these, and the
/// workspace turns it into a notification with `t!` (the comments give the words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// `Can't open “{name}”` with the message as description. A navigation failed.
    CannotOpen {
        /// The folder that couldn't be opened.
        path: String,
        /// Why it couldn't be opened, as the description.
        message: String,
    },
    /// An archive whose list of files is encrypted: ask for its password, then navigate to `path`
    /// again, selecting `select`, in `tab`.
    ArchivePassword {
        /// The archive, or the folder in it, that was being opened.
        path: Location,
        /// The tab that was opening it.
        tab: TabId,
        /// Paths to select once it is open, as they were asked for.
        select: Option<Vec<PathBuf>>,
        /// Why the list couldn't be read.
        message: String,
    },
    /// `“{name}” opens with 7-Zip`: offers to install it, then to open `path` again.
    NeedsSevenZip {
        /// The file that needs 7-Zip.
        path: Location,
        /// The tab that was opening it.
        tab: TabId,
        /// Paths to select once it is open.
        select: Option<Vec<PathBuf>>,
    },
    /// `“{name}” is no longer available`: a refresh found the folder gone; the tab went to its parent.
    NoLongerAvailable {
        /// The folder that is gone.
        path: String,
    },
    /// `“{name}” is now “{now}”`, with Go there ([`Explorer::go_after`](super::Explorer::go_after)): where the folder of
    /// one of the notices above is, once that is known. It takes that notice's place.
    Elsewhere {
        /// The folder that wasn't there.
        path: String,
        /// The tab that it was opened or shown in.
        tab: TabId,
        /// The item that went, it or a folder it was in, and where it is.
        elsewhere: Elsewhere,
    },
    /// `Windows keeps “{name}” closed`, with Get access where it helps.
    Closed {
        /// The folder Windows keeps closed.
        path: String,
        /// The tab that shows it.
        tab: TabId,
        /// True when the tab lists the folder from instant search's index.
        from_index: bool,
        /// True when Get access can be offered for this folder.
        can_get_access: bool,
    },
    /// `In the Recycle Bin`: restore an item to use it again.
    InRecycleBin,
    /// `Not possible in an archive`: files can only be added there, and only to a zip or a 7z.
    ReadOnly,
    /// `Shared by {server}`: only the server adds, renames and removes the folders it shares.
    SharedBy {
        /// The server, as its address names it.
        server: String,
    },
    /// Only what is in the storages of a phone can be changed.
    StoragesOf {
        /// The phone, camera or player, by its name.
        device: String,
    },
    /// `Not possible on {device}`: what a disk takes and a phone doesn't, such as a link or an archive.
    NotOnDevice {
        /// The phone, camera or player, by its name.
        device: String,
    },
    /// `Couldn't open “{name}”` for a file that wouldn't open.
    CouldNotOpenFile {
        /// The file that wouldn't open.
        path: String,
        /// Why, as the description.
        message: String,
    },
    /// `Couldn't get access to “{name}”` (not shown when it was cancelled).
    CouldNotGetAccess {
        /// The folder access was asked for.
        path: String,
        /// Why it failed, as the description.
        message: String,
    },
    /// Words shown as they are, as when a path typed in the address bar didn't resolve or the marks of items copied
    /// or moved didn't come along.
    Message(String),
}

/// What the archive-reading notice is told (the explorer's navigation tells it while a folder takes a moment).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadingNote {
    /// The first read of `archive` (what `target` is in) has come this far: `done` of `total` compressed bytes.
    Progress {
        /// The folder being opened inside the archive, as text.
        target: String,
        /// The archive file that holds it.
        archive: String,
        /// Compressed bytes read so far.
        done: u64,
        /// Compressed bytes in the archive.
        total: u64,
    },
    /// The folder opened, failed or was stopped: the notice goes, and the taskbar button with it if it was shown.
    Ended {
        /// The folder that was being opened.
        target: String,
        /// True when the notice was shown, so the taskbar button is to be reset.
        shown: bool,
    },
}

/// Opening that needs a file copied out, mounted or extracted first (a previous version, a disk image, a file in an
/// archive). The explorer raises it as [`ExplorerEvent::Handoff`], and the window hands it back to
/// [`Explorer::handoff`](super::Explorer::handoff), which does it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Handoff {
    /// A previous version of a file (a shadow copy): opens as a read-only copy.
    VersionFile(PathBuf),
    /// A disc or disk image (.iso, .vhd…): mounts as a drive when that's Windows' default, else opens in its
    /// app.
    DiskImage(PathBuf),
    /// A file inside an archive: extracted to a temporary place, then opened.
    ArchivedFile(Box<FileEntry>),
}

/// What changed in the [`Explorer`](super::Explorer), for views that need more than "something did"
/// (`cx.observe` covers that). Subscribe with `cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| ...)`.
#[derive(Clone, Debug, PartialEq)]
pub enum ExplorerEvent {
    /// Tabs or panes were added, removed, moved or reordered, or another tab came on screen, or dual-pane view
    /// was switched.
    TabsChanged,
    /// Another pane has the keyboard.
    PaneFocused,
    /// Something about one tab changed (its path, history, load state, view mode, filter…).
    TabChanged(TabId),
    /// A tab's first painted frame was timed (`Tab::shown_in`). Observed by the status bar so recording the
    /// timing doesn't trigger a full second window redraw or session save.
    ShownTimed(TabId),
    /// A tab's folder was listed (or listed again): `same` when it is the same folder re-read in place.
    ListingChanged {
        /// The tab that was listed.
        tab: TabId,
        /// True when the same folder was read again in place.
        same: bool,
    },
    /// Views that list folders by themselves are to list them again: Glint did something to files, or F5 was pressed.
    /// Windows tells of what changed too, but later, and on a USB stick not at all.
    ListAgain,
    /// Glint forgot the passwords of these archives. What a view made of one of them, or of something in it, was made with
    /// its password, and is to be made again.
    Locked(Vec<String>),
    /// What the Recycle Bin holds may have changed: something was recycled, restored or deleted for good, the window is back
    /// in front, or F5 was pressed in the bin.
    BinChanged,
    /// A tab's rows (sorted, filtered, grouped) were rebuilt: a new listing, a new sort, a setting.
    RowsChanged(TabId),
    /// A tab's selection, focus or anchor changed.
    SelectionChanged(TabId),
    /// A tab's sort, group, columns, view mode or tile size changed.
    ViewChanged(TabId),
    /// The plugin's page in a tab is to begin anew (F5).
    PageRefreshed(TabId),
    /// Quick Look is to open, or to close ([`Explorer::quick_look`](super::Explorer::quick_look)).
    QuickLookChanged,
    /// A folder read ahead has its listing ([`Explorer::peeks`](super::Explorer::peeks)): its row, tile or card
    /// can say what is in it. Told as an event and not to every observer of the explorer: it comes after every
    /// arrow key that lands on a folder, and changes nothing the bars, the head or the dock show.
    PrefetchReady,
    /// The drives were read again.
    DrivesChanged,
    /// The known folders (Home, Desktop…) were found, or Glint speaks another language, in which they and the drives
    /// have other names.
    KnownFoldersChanged,
    /// The set of briefly highlighted paths changed.
    FlashChanged,
    /// A tab closed. Its running search was stopped (`find_running`); the views that work or keep things for a tab
    /// (disk usage, thumbnails, Time Machine) let go of them.
    TabClosed {
        /// The tab that closed.
        tab: TabId,
        /// True when the tab's search was still running.
        find_running: bool,
    },
    /// A tab's search was dropped because the tab moved to another folder (stopped too if it was running).
    FindDropped {
        /// The tab that moved.
        tab: TabId,
        /// True when the search was still running.
        was_running: bool,
    },
    /// The person should be told something.
    Notice(Notice),
    /// How far the first read of an archive being opened has come, or that it ended (see [`ReadingNote`]).
    Reading(ReadingNote),
    /// Searching has something to say that is not about one file (see [`FindNotice`](super::FindNotice)).
    Find(super::FindNotice),
    /// Opening that needs work first: hand it to [`Explorer::handoff`](super::Explorer::handoff) (see [`Handoff`]).
    Handoff(Handoff),
    /// Something the app keeps between runs changed: the last folder, the session, the visits or a folder's
    /// own view. The persistence module saves [`Explorer::memory`](super::Explorer::memory).
    MemoryChanged,

    /// What a file operation has to tell the person: done (with Undo offered), failed, nothing to do.
    Operation(super::OpNotice),
    /// Slow work started showing or ended: the "Copying 3 items…" toast and the taskbar button.
    Busy(super::BusyEvent),
    /// A question to ask before acting; the answer calls a method (see [`Ask`](super::Ask)).
    Ask(super::Ask),
    /// Work on files in an archive or on a remote connection: hand it to
    /// [`Explorer::run_archive_job`](super::Explorer::run_archive_job).
    FromArchive(super::ArchiveJob),
    /// What archive work tells the person: progress and Stop while it runs, what it made or couldn't do (see
    /// [`ArchiveNotice`](super::ArchiveNotice)).
    Archive(super::ArchiveNotice),
    /// F2 on several items: the batch rename dialog opens with these paths.
    BatchRename(Vec<String>),
    /// The items cut to the clipboard changed (they show dimmed until pasted):
    /// [`Explorer::cut_paths`](super::Explorer::cut_paths).
    CutChanged,
    /// What Ctrl+Z would take back changed: [`Explorer::next_undo`](super::Explorer::next_undo).
    UndoChanged,
    /// What Do the rest offers in a tab changed, or it offers nothing there any more:
    /// [`Explorer::rest_of`](super::Explorer::rest_of).
    RestChanged(TabId),
    /// A copy or move went to the copy queue: show its panel.
    QueueOpened,
    /// The New menu's kinds were read: [`Explorer::new_kinds`](super::Explorer::new_kinds).
    NewKindsChanged,

    /// What a menu action has to tell the person: done, failed, or what it needs next.
    Action(super::ActionNotice),
    /// Work for the workspace: a new window, a script in the terminal, a tool to install.
    Request(super::Request),
    /// A folder's sizes were measured, started, stopped or came with an archive's listing
    /// ([`Explorer::size_run`](super::Explorer::size_run)). The list, grid, status bar and preview redraw.
    SizesChanged {
        /// The folder whose sizes changed.
        path: PathBuf,
    },
}
