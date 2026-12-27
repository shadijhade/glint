use super::feed::{Available, InstallerRef, parse_version};
use super::files::{KeepError, PartError, ReadyRecord, RemoveError, Target, Tickets, keep_ready, remove};
use super::installer::{LaunchError, Launcher};
use super::signature::{Refusal, verify_file};
use super::source::{CheckError, DownloadError, Source};
use super::{CHECK_EVERY, LOOK_AGAIN_AFTER_AWAY, PUBLIC_KEY, RELEASES, RETRY_AFTER, TICK, scoop};
use crate::kit::prelude::*;
use crate::persistence;
use glint_core::fsx::on_other_computer;
use glint_core::portable;
use glint_model::paths::into_text;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

mod check;
mod download;
mod install;
mod marks;
mod schedule;
mod scoops;

/// After a start in the tray, an update waits this long before installing itself (start-up settles first).
const SETTLE: Duration = Duration::from_secs(20);

/// A Scoop copy beside this one that is still behind is tried again after this long (Scoop's bucket follows a
/// release by minutes, and Scoop skips an app that is running).
const SIBLING_AGAIN: Duration = Duration::from_hours(6);

/// Whether and how this copy updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    /// The setup program installed it, or it is portable: it downloads, checks and installs updates itself, with the
    /// setup program.
    SelfUpdating,
    /// Scoop installed it for this user: Scoop updates it, started by Glint once it has quit ([`scoop`]), so
    /// Scoop's record of the version stays right.
    Scoop,
    /// One Scoop installed for all users, or that was only unpacked: it says a newer version exists and links to it.
    LinkOnly,
    /// The Microsoft Store's copy: the Store keeps it up to date, so it never looks.
    Store,
    /// A debug build: it never updates.
    Off,
}

impl Policy {
    /// This copy's policy: the Store's first, then debug builds, then by how it was installed. `is_portable` says that
    /// the setup program can update it as a portable copy.
    #[must_use]
    fn detect(is_portable: bool) -> Policy {
        if glint_core::store_copy() {
            Policy::Store
        } else if cfg!(debug_assertions) {
            Policy::Off
        } else if is_portable || glint_core::installed_by_setup() {
            Policy::SelfUpdating
        } else if std::env::current_exe()
            .ok()
            .and_then(|exe| scoop::this_copy(&exe))
            .is_some()
        {
            Policy::Scoop
        } else {
            Policy::LinkOnly
        }
    }

    /// Whether this copy installs an update itself (the setup program, or Scoop for it).
    #[must_use]
    pub(crate) fn installs(self) -> bool {
        matches!(self, Policy::SelfUpdating | Policy::Scoop)
    }
}

/// How the last check went.
#[derive(Clone, Debug)]
pub(crate) enum Status {
    /// Nothing asked yet, or an update was found (see [`Updater::available`]).
    Idle,
    /// Looking.
    Checking,
    /// Nothing newer exists.
    Latest,
    /// The check failed, with the reason.
    Failed(Arc<CheckError>),
    /// The Microsoft Store keeps this copy up to date.
    Store,
    /// A debug build, which never updates.
    Off,
}

/// How far installing has got (and what follows the download).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Install {
    /// Not installing.
    None,
    /// Downloading: `received` bytes of `total`, when the server said.
    Downloading { received: u64, total: Option<u64> },
    /// Checking the signature.
    Verifying,
    /// Downloaded and checked: it waits for a restart, for Glint to quit, or for the questions before quitting.
    Ready,
    /// Saving, stopping the tools and starting the setup program (or handing over to Scoop).
    Launching,
}

impl Install {
    /// Whether the Update button spins: work is going on.
    #[must_use]
    pub(crate) fn working(&self) -> bool {
        matches!(
            self,
            Install::Downloading { .. } | Install::Verifying | Install::Launching
        )
    }

    /// The percent downloaded, when the total is known.
    #[must_use]
    pub(crate) fn percent(&self) -> Option<u8> {
        match self {
            Install::Downloading { received, total } => total.map(|total| percent(*received, total)),
            _ => None,
        }
    }
}

/// `floor(100 * received / total)`, at most 100.
pub(super) fn percent(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    u8::try_from((received.saturating_mul(100) / total).min(100)).unwrap_or(100)
}

/// What a notice about a newer version offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Offer {
    /// Install: it downloads with its progress showing, then Glint restarts into it.
    Install,
    /// Update: Scoop updates Glint once it has quit, then Glint starts again.
    Scoop,
    /// Download: the release page, for a copy that can't install it.
    Download,
}

/// What a downloaded and checked update waits for before it installs ([`Updater::waits`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Waits {
    /// Glint to quit, or Restart now: updates install by themselves.
    Quit,
    /// Restart now: updates don't install by themselves, or this one can't.
    Restart,
    /// Restart now: the last install of this version didn't take, so it isn't tried again unattended.
    Retry,
}

/// The model's events, which [`show`](super::show) turns into notices.
#[derive(Clone, Debug)]
pub(crate) enum UpdaterEvent {
    /// A check nobody asked for found a version it hasn't told about yet, which isn't coming in by itself: "Update
    /// available".
    Found { version: String, offer: Offer },
    /// Downloaded and checked. `waits`: it came in the background and waits for that ("Update ready", with Restart
    /// now); none when Glint restarts into it right away.
    Ready { version: String, waits: Option<Waits> },
    /// The first start after an update: "Updated to Glint X" with What's new.
    Updated { version: String },
    /// The download the person asked for goes on: `percent` when the size is known.
    Downloading { version: String, percent: Option<u8> },
    /// The download the person asked for stopped, because a newer version took the offer's place.
    Replaced,
    /// The setup program (or Scoop) is starting and Glint is about to quit.
    Installing { version: String },
    /// Installing didn't work. `url` is the release page, for downloading it by hand.
    Failed { error: Arc<InstallError>, url: String },
}

/// Why installing an update failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum InstallError {
    /// The download stopped.
    #[error("The download failed: {0}")]
    Download(#[source] DownloadError),
    /// The download ended without a byte.
    #[error("The download was empty")]
    Empty,
    /// The download's signature was refused, and the file removed.
    #[error(transparent)]
    Refused(#[from] Refusal),
    /// The checked download couldn't be kept.
    #[error(transparent)]
    Keep(#[from] KeepError),
    /// Windows didn't start the setup program.
    #[error(transparent)]
    Launch(#[from] LaunchError),
    /// The Scoop helper didn't start.
    #[error(transparent)]
    Helper(#[from] scoop::StartError),
    /// Scoop ran and didn't update Glint. `said` is the last line it printed.
    #[error("Scoop didn't update Glint{}", .said.as_ref().map_or_else(String::new, |said| format!(": {said}")))]
    Scoop { said: Option<String> },
    /// An install nobody asked for didn't start, because without its installing mark a failed install would be tried
    /// again unattended.
    #[error("The update didn't install by itself, because its installing mark couldn't be saved: {0}")]
    Unmarked(#[from] MarkError),
}

/// Why the marks couldn't be saved.
#[derive(Debug, thiserror::Error)]
pub(crate) enum MarkError {
    /// There's no file to keep them in.
    #[error("there's no file to keep the updater's marks in")]
    NoFile,
    /// They couldn't be turned into JSON.
    #[error("couldn't encode the updater's marks: {0}")]
    Encode(#[source] serde_json::Error),
    /// The file couldn't be written.
    // glint-explorer doesn't export `write_atomic`'s error type, only this one that wraps it.
    #[error("couldn't save the updater's marks: {0}")]
    Write(#[source] persistence::SaveError),
}

/// The question before quitting: given what to do on yes.
pub(crate) type ConfirmQuit = Rc<dyn Fn(&mut App, Box<dyn FnOnce(&mut App)>)>;

/// How the model reaches the rest of the app. All run on the UI thread.
#[derive(Clone)]
pub(crate) struct Hooks {
    /// Asks what quitting asks (file operations end first, then a copy still in the queue asks) and runs the callback
    /// only on yes, at once when nothing is in the way; on no it drops the callback. Until the callback runs or is
    /// dropped, the offer asked about keeps its place. startup.rs's `confirm_quit_for_update` is this.
    pub(crate) confirm_quit: ConfirmQuit,
    /// Quits Glint (startup.rs's `quit`: the window's place is kept, then GPUI quits).
    pub(crate) quit: Rc<dyn Fn(&mut App)>,
    /// Whether something is going on that a restart nobody asked for would cut short (a copy or move, Compare's
    /// edits): an update then waits instead of installing itself.
    pub(crate) busy: Rc<dyn Fn(&App) -> bool>,
}

impl Default for Hooks {
    fn default() -> Self {
        Hooks {
            confirm_quit: Rc::new(|cx, go| go(cx)),
            quit: Rc::new(|cx| cx.quit()),
            busy: Rc::new(|_| false),
        }
    }
}

/// Everything about this copy the model needs, so tests can set it.
#[derive(Clone, Debug)]
pub(super) struct Config {
    /// This build's version (`CARGO_PKG_VERSION`).
    pub(super) current: String,
    pub(super) policy: Policy,
    /// Where downloaded setup programs wait, with `ready.json`, and where the Scoop helper and its files go:
    /// `%LOCALAPPDATA%\<id>\updates` (a temporary folder in tests).
    pub(super) work_dir: PathBuf,
    /// `%TEMP%`, where versions before 0.14 left the folders of their downloads.
    pub(super) legacy_dir: Option<PathBuf>,
    /// The small file that remembers the last version run and the last one told about; none, nothing is kept.
    pub(super) marks: Option<PathBuf>,
    /// Whether this person ran Glint before (saved settings exist), so an update from a version that kept no
    /// version of its own is still greeted.
    pub(super) returning: bool,
    /// Started in the tray (`--tray`: with Windows).
    pub(super) started_in_tray: bool,
    /// The minisign public key downloads are checked with: [`PUBLIC_KEY`] in the app, a throwaway key in tests.
    pub(super) public_key: String,
    /// The folder of this copy when it is portable, which is all that the setup program changes then.
    pub(super) portable: Option<PathBuf>,
    /// Whether an update waits for Restart now however updates are to install ([`waits_for_restart`]).
    pub(super) waits_for_restart: bool,
    /// This copy, when Scoop installed it ([`Policy::Scoop`]).
    pub(super) scoop: Option<scoop::Copy>,
    /// A Scoop copy beside this one (the setup program's), brought along after this one updates itself.
    pub(super) sibling: Option<scoop::Copy>,
    /// This process, which the Scoop helper waits for.
    pub(super) pid: u32,
    /// The wall clock, where time asleep counts; tests turn a clock of their own.
    pub(super) clock: fn() -> SystemTime,
}

impl Config {
    /// This copy, for the app. Read it before the first state write: `returning` looks for the saved state.
    pub(super) fn for_app(started_in_tray: bool) -> Config {
        let exe = std::env::current_exe().ok();
        let exe_name = exe
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or_else(|| OsStr::new("Glint.exe"));
        // The setup program doesn't know the program under another name, and would leave it as it is.
        let portable = portable::folder()
            .filter(|_| exe_name.eq_ignore_ascii_case("Glint.exe"))
            .map(Path::to_path_buf);
        let policy = Policy::detect(portable.is_some());
        let work_dir = glint_core::host::PathResolver.app_local_data_dir().map_or_else(
            |_| std::env::temp_dir().join("glint-updates"),
            |dir| dir.join("updates"),
        );
        Config {
            current: env!("CARGO_PKG_VERSION").to_string(),
            policy,
            waits_for_restart: policy == Policy::SelfUpdating && waits_for_restart(portable.as_deref(), &work_dir),
            legacy_dir: Some(std::env::temp_dir()),
            marks: glint_core::host::PathResolver
                .app_data_dir()
                .ok()
                .map(|dir| dir.join("updater.json")),
            returning: persistence::state_path().is_some_and(|path| path.exists()),
            started_in_tray,
            public_key: PUBLIC_KEY.to_string(),
            scoop: (policy == Policy::Scoop)
                .then(|| exe.as_deref().and_then(scoop::this_copy))
                .flatten(),
            sibling: (policy == Policy::SelfUpdating && portable.is_none())
                .then(|| scoop::installed("glint", exe_name))
                .flatten(),
            work_dir,
            portable,
            pid: std::process::id(),
            clock: SystemTime::now,
        }
    }
}

/// Whether an update waits for Restart now even where updates install by themselves. Once Glint has quit, somebody can
/// take the stick out that it is on, and Windows can ask before it starts the setup program of `work_dir` when that is
/// on another computer.
fn waits_for_restart(portable: Option<&Path>, work_dir: &Path) -> bool {
    portable.is_some_and(portable::is_on_a_stick) || on_other_computer(&into_text(work_dir))
}

/// What is remembered between runs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Marks {
    /// The version that ran last.
    last_version: Option<String>,
    /// The version the "Update available" (or "Update ready") notice was last shown for.
    noticed: Option<String>,
    /// The version a Scoop copy beside this one was last asked to come to, and when (seconds since 1970).
    #[serde(skip_serializing_if = "Option::is_none")]
    sibling_tried: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sibling_tried_at: Option<u64>,
    /// The version an installer (or Scoop) was last started for. Still newer than the version running at the next
    /// start, it didn't take: that version isn't installed unattended again.
    #[serde(skip_serializing_if = "Option::is_none")]
    installing: Option<String>,
    /// The version whose failed update through Scoop was last told about (told once, not at every start).
    #[serde(skip_serializing_if = "Option::is_none")]
    scoop_told: Option<String>,
}

/// The update state shared by the header button, Settings → About and the notices.
pub(crate) struct Updater {
    source: Arc<dyn Source>,
    launcher: Arc<dyn Launcher>,
    hooks: Hooks,
    config: Config,
    current: Version,
    offer: Option<Offered>,
    status: Status,
    /// Why the last install failed, shown in About.
    install_error: Option<Arc<InstallError>>,
    marks: Marks,
    /// How many times the marks were saved, and the newest save on disk: writes land in order.
    marks_saved: u64,
    marks_written: Arc<Mutex<u64>>,
    /// Updates install by themselves (Settings → About): downloaded in the background, installed on quitting or
    /// after a start in the tray.
    pub(super) auto: bool,
    /// Which download may write in the updates folder.
    tickets: Tickets,
    /// The setup program whose download was refused (its signature): it isn't fetched again by itself, though the
    /// same version signed again is.
    refused: Option<InstallerRef>,
    /// A version whose install was started before and didn't take: it installs again only when asked.
    failed_before: Option<String>,
    /// A version whose installing mark couldn't be saved: it installs only when asked for the rest of this run, since
    /// a failed install of it wouldn't be remembered.
    unmarked: Option<String>,
    /// When Glint last looked (by the wall clock), whether that failed, and when it last downloaded by itself.
    last_check: Option<SystemTime>,
    last_failed: bool,
    last_quiet_try: Option<SystemTime>,
    /// When this run started (by the wall clock).
    started_at: SystemTime,
    tray: Tray,
    /// Whether a check's answer is acted on as it comes, or waits for start-up to read the marks.
    answers: Answers,
    /// Alive while the person is asked before an install ([`Hooks::confirm_quit`]) and hasn't answered: the offer
    /// asked about keeps its place until then, so that a yes installs the version they agreed to.
    asking: Weak<()>,
}

/// What happens to a check's answer ([`Updater::found`]).
enum Answers {
    /// It is acted on as it comes.
    Apply,
    /// Start-up is reading the marks, and the answer that comes meanwhile waits here until they're read. Acted on
    /// now, it could save the marks over the file before start-up has read it, and the installing mark in the file
    /// would be lost.
    Hold(Option<Answer>),
}

impl Answers {
    /// Gives the answer that waited, and has answers acted on as they come from now on.
    fn release(&mut self) -> Option<Answer> {
        match std::mem::replace(self, Answers::Apply) {
            Answers::Hold(held) => held,
            Answers::Apply => None,
        }
    }
}

/// A check's answer, and whether the person asked for the check.
struct Answer {
    result: Result<Option<Available>, CheckError>,
    manual: bool,
}

/// The newer version on offer, with how far getting it has come. Its download, the download's check and the checked
/// file belong to it, so a newer offer takes their place along with it.
struct Offered {
    available: Available,
    stage: Stage,
}

/// How far the offered version has come.
enum Stage {
    /// Nothing downloaded: no try yet, or the last one failed.
    Idle,
    /// Coming in: `received` bytes of `total`, when the server said.
    Downloading {
        job: Job,
        received: u64,
        total: Option<u64>,
    },
    /// In, with its signature being checked.
    Checking { job: Job },
    /// Downloaded and checked against this offer's signature: the setup program waits at this path.
    Ready(PathBuf),
    /// The setup program (or Scoop) is starting, and Glint quits once it has. `file` is the checked setup program it
    /// runs (none for Scoop), which waits again when it didn't start.
    Launching { file: Option<PathBuf> },
}

/// A download under way.
#[derive(Clone, Copy)]
struct Job {
    /// The ticket it writes with ([`Tickets`]): its result counts only while this is the offer's.
    ticket: u64,
    by: By,
}

/// Who started a download.
#[derive(Clone, Copy, PartialEq, Eq)]
enum By {
    /// Glint, in the background: no progress notices, and it waits once it is in.
    Glint,
    /// The person (Install, or Restart now while it came in): its progress shows, and Glint restarts into it once it
    /// is in.
    Person,
}

/// What starts the install of the offered version ([`Updater::starter`]).
struct Starter {
    version: String,
    start: Start,
    /// The checked setup program `start` runs (none for Scoop).
    file: Option<PathBuf>,
}

/// Starts the setup program, or Scoop's helper, through the launcher.
type Start = Box<dyn FnOnce(&dyn Launcher) -> Result<(), InstallError> + Send>;

/// Where a start in the tray stands.
struct Tray {
    /// Started in the tray, and the window not opened since: an update installs as soon as it is ready.
    untouched: bool,
    /// A later try at installing by itself is already on the clock.
    install_later: bool,
}

impl EventEmitter<UpdaterEvent> for Updater {}

impl Updater {
    /// A model that has looked at nothing yet. [`Updater::start`] begins the checking.
    pub(super) fn new(source: Arc<dyn Source>, launcher: Arc<dyn Launcher>, hooks: Hooks, config: Config) -> Self {
        // A build whose own version can't be read counts as version 0, so any release is newer.
        let current = parse_version(&config.current).unwrap_or(Version::new(0, 0, 0));
        let status = match config.policy {
            Policy::Store => Status::Store,
            Policy::Off => Status::Off,
            _ => Status::Idle,
        };
        let started_at = (config.clock)();
        let untouched = config.started_in_tray;
        Self {
            source,
            launcher,
            hooks,
            config,
            current,
            offer: None,
            status,
            install_error: None,
            marks: Marks::default(),
            marks_saved: 0,
            marks_written: Arc::new(Mutex::new(0)),
            auto: false,
            tickets: Tickets::default(),
            refused: None,
            failed_before: None,
            unmarked: None,
            last_check: None,
            last_failed: false,
            last_quiet_try: None,
            started_at,
            tray: Tray {
                untouched,
                install_later: false,
            },
            answers: Answers::Apply,
            asking: Weak::new(),
        }
    }

    /// The newer version, once one is found.
    #[must_use]
    pub(crate) fn available(&self) -> Option<&Available> {
        self.offer.as_ref().map(|offer| &offer.available)
    }

    /// How the last check went.
    #[must_use]
    pub(crate) fn status(&self) -> &Status {
        &self.status
    }

    /// How far installing the offered version has got.
    #[must_use]
    pub(crate) fn install_state(&self) -> Install {
        match self.stage() {
            None | Some(Stage::Idle) => Install::None,
            Some(&Stage::Downloading { received, total, .. }) => Install::Downloading { received, total },
            Some(Stage::Checking { .. }) => Install::Verifying,
            Some(Stage::Ready(_)) => Install::Ready,
            Some(Stage::Launching { .. }) => Install::Launching,
        }
    }

    fn stage(&self) -> Option<&Stage> {
        self.offer.as_ref().map(|offer| &offer.stage)
    }

    /// Whether a version is on offer with nothing downloaded for it.
    fn idle(&self) -> bool {
        matches!(self.stage(), Some(Stage::Idle))
    }

    fn set_stage(&mut self, stage: Stage) {
        if let Some(offer) = &mut self.offer {
            offer.stage = stage;
        }
    }

    /// Why the last install failed.
    #[must_use]
    pub(crate) fn install_error(&self) -> Option<&InstallError> {
        self.install_error.as_deref()
    }

    /// How this copy updates.
    #[must_use]
    pub(crate) fn policy(&self) -> Policy {
        self.config.policy
    }

    /// Whether this copy's updates wait for Restart now, however they are to install.
    #[must_use]
    pub(crate) fn waits_for_restart(&self) -> bool {
        self.config.waits_for_restart
    }

    /// The setup program waiting to be run, once downloaded and checked.
    #[cfg(test)]
    #[must_use]
    pub(super) fn downloaded(&self) -> Option<&Path> {
        match self.stage() {
            Some(Stage::Ready(path)) => Some(path),
            _ => None,
        }
    }

    /// When Glint last looked, by the wall clock.
    #[must_use]
    pub(crate) fn last_checked(&self) -> Option<SystemTime> {
        self.last_check
    }

    /// Whether the download going on is one Glint started by itself (nothing to do until it is in).
    #[must_use]
    pub(crate) fn fetching_quietly(&self) -> bool {
        matches!(
            self.stage(),
            Some(Stage::Downloading { job, .. } | Stage::Checking { job }) if job.by == By::Glint
        )
    }

    /// What the offered version waits for once it is in: Glint to quit when it may install by itself, or Restart now.
    /// None while nothing is offered.
    #[must_use]
    pub(crate) fn waits(&self) -> Option<Waits> {
        let version = &self.available()?.version;
        Some(if self.failed_before.as_ref() == Some(version) {
            Waits::Retry
        } else if self.auto && self.unattended(version) {
            Waits::Quit
        } else {
            Waits::Restart
        })
    }

    /// Updates install by themselves, or not (Settings → About). Turning it on starts getting an update already
    /// known.
    pub(crate) fn set_auto(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.auto == on {
            return;
        }
        self.auto = on;
        if on && self.idle() && self.can_fetch_quietly() {
            self.download(By::Glint, cx);
        }
        cx.notify();
    }
}

/// What a finished download needs on the background thread where it ends: its part, the ticket it writes with, and
/// the record and key its file is checked and kept with.
struct Ending {
    target: Arc<Mutex<Target>>,
    tickets: Tickets,
    ticket: u64,
    record: ReadyRecord,
    key: String,
    dir: PathBuf,
}

impl Ending {
    /// Closes the part, checks its signature, and keeps the checked file with `ready.json`: the file, or why there is
    /// none. Each step that writes in the updates folder runs only while the ticket is current; none once it isn't,
    /// as the offer has moved on and cleared the folder for it.
    fn end(self, downloaded: Result<(), DownloadError>) -> Option<Result<PathBuf, InstallError>> {
        let Ending {
            target,
            tickets,
            ticket,
            record,
            key,
            dir,
        } = self;
        // Closed before the lock is taken, because the flush to disk can take a while.
        let (closed, part) = {
            let mut target = locked(&target);
            (target.close(), target.part().to_path_buf())
        };
        if !tickets.is_current(ticket) {
            return None;
        }
        // What came is kept, to be picked up from there, unless nothing came, it may not all be on disk, more came
        // than any installer holds, or the server answered with another part of the file, which picking up from there
        // would get again.
        let unwanted = matches!(closed, Ok(Some(0)) | Err(_))
            || matches!(
                downloaded,
                Err(DownloadError::Save(PartError::TooBig) | DownloadError::WrongPart)
            );
        if unwanted && let Err(error) = tickets.write(ticket, || remove(&part))? {
            note_left(&error);
        }
        let received = match (downloaded, closed) {
            (Err(error), _) => return Some(Err(InstallError::Download(error))),
            (Ok(()), Err(error)) => return Some(Err(InstallError::Download(DownloadError::Save(error)))),
            (Ok(()), Ok(received)) => received,
        };
        if received.is_none_or(|received| received == 0) {
            return Some(Err(InstallError::Empty));
        }
        let checked = verify_file(&part, &record.signature, &key, &record.version);
        tickets.write(ticket, || match checked {
            Ok(()) => keep_ready(&dir, &part, &record).map_err(InstallError::Keep),
            Err(refused) => {
                if let Err(error) = remove(&part) {
                    note_left(&error);
                }
                Err(InstallError::Refused(refused))
            }
        })
    }
}

/// Notes in the crash log a file of the updates folder that should have gone and stays, as a later start may find it.
pub(super) fn note_left(error: &RemoveError) {
    glint_core::crash::note(format_args!("{error}"));
}

pub(super) fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_auto;
#[cfg(test)]
mod tests_scoop;
