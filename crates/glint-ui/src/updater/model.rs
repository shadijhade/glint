use super::feed::{Available, InstallerRef, parse_version};
use super::files::{
    KeepError, PartError, ReadyRecord, RemoveError, STALE_AFTER, Target, Tickets, download_files, file_name,
    forget_ready, keep_or_clear, keep_ready, read_marks, remove, sweep,
};
use super::installer::{LaunchError, Launcher, Relaunch, installer_parameters};
use super::signature::{Refusal, verify_file};
use super::source::{CheckError, DownloadError, Sink, Source, find};
use super::{CHECK_EVERY, LOOK_AGAIN_AFTER_AWAY, PUBLIC_KEY, RELEASES, RETRY_AFTER, TICK, scoop};
use crate::kit::prelude::*;
use crate::{core_bridge, persistence};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// After a start in the tray, an update waits this long before installing itself (start-up settles first).
const SETTLE: Duration = Duration::from_secs(20);

/// A Scoop copy beside this one that is still behind is tried again after this long (Scoop's bucket follows a
/// release by minutes, and Scoop skips an app that is running).
const SIBLING_AGAIN: Duration = Duration::from_hours(6);

/// Whether and how this copy updates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    /// The setup program installed it: it downloads, checks and installs updates itself.
    SelfUpdating,
    /// Scoop installed it for this user: Scoop updates it, started by Glint once it has quit ([`scoop`]), so
    /// Scoop's record of the version stays right.
    Scoop,
    /// A portable copy, or one Scoop installed for all users: it says a newer version exists and links to it.
    LinkOnly,
    /// The Microsoft Store's copy: the Store keeps it up to date, so it never looks.
    Store,
    /// A debug build: it never updates.
    Off,
}

impl Policy {
    /// This copy's policy: the Store's first, then debug builds, then by how it was installed.
    #[must_use]
    fn detect() -> Policy {
        if glint_core::store_copy() {
            Policy::Store
        } else if cfg!(debug_assertions) {
            Policy::Off
        } else if glint_core::installed_by_setup() {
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
        let policy = Policy::detect();
        let exe = std::env::current_exe().ok();
        let exe_name = exe
            .as_deref()
            .and_then(Path::file_name)
            .unwrap_or_else(|| OsStr::new("Glint.exe"));
        Config {
            current: env!("CARGO_PKG_VERSION").to_string(),
            policy,
            work_dir: glint_core::host::PathResolver.app_local_data_dir().map_or_else(
                |_| std::env::temp_dir().join("glint-updates"),
                |dir| dir.join("updates"),
            ),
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
            sibling: (policy == Policy::SelfUpdating)
                .then(|| scoop::installed("glint", exe_name))
                .flatten(),
            pid: std::process::id(),
            clock: SystemTime::now,
        }
    }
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

    fn now(&self) -> SystemTime {
        (self.config.clock)()
    }

    /// How long ago `then` was; a clock turned back makes it long ago.
    fn since(&self, then: Option<SystemTime>) -> Option<Duration> {
        then.map(|then| self.now().duration_since(then).unwrap_or(Duration::MAX))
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

    /// At start: reads what was remembered, greets a first start after an update, takes back a setup program a run
    /// before downloaded, hears how an update through Scoop went, brings a Scoop copy beside this one along, looks, and
    /// keeps looking by the clock. A check that answers before the marks are read waits for them ([`Answers::Hold`]),
    /// and counts as start-up's look.
    pub(super) fn start(&mut self, cx: &mut Context<Self>) {
        // A secondary window leaves the updating (and the marks file) to the main process.
        if crate::platform::secondary::is_secondary() {
            return;
        }
        self.answers = Answers::Hold(None);
        let marks_path = self.config.marks.clone();
        let work_dir = self.config.work_dir.clone();
        let legacy_dir = self.config.legacy_dir.clone();
        let returning = self.config.returning;
        let policy = self.config.policy;
        let (current, key) = (self.current.clone(), self.config.public_key.clone());
        cx.spawn(async move |this, cx| {
            let (marks, kept, scoop_said) = cx
                .background_spawn(async move {
                    if let Some(legacy) = &legacy_dir {
                        sweep(legacy, STALE_AFTER);
                    }
                    // A crash mid-write leaves updater.json.<pid>.tmp behind for good otherwise.
                    if let Some(path) = marks_path.as_deref() {
                        persistence::sweep_scratch(path);
                    }
                    let saved = marks_path.as_deref().filter(|path| path.exists()).map(read_marks);
                    // The setup program's copy keeps its downloads in the folder; a Scoop copy shares it and leaves
                    // them be.
                    let kept = (policy == Policy::SelfUpdating)
                        .then(|| keep_or_clear(&work_dir, &current, &key))
                        .flatten();
                    let scoop_said = (policy == Policy::Scoop)
                        .then(|| scoop::take_outcome(&work_dir))
                        .flatten();
                    (saved.unwrap_or_default(), kept, scoop_said)
                })
                .await;
            let started = this.update(cx, |this, cx| {
                let held = this.answers.release();
                this.marks = marks;
                this.greet(returning, cx);
                if let Some((record, path)) = kept {
                    this.restore(record, path, cx);
                }
                if let Some(said) = scoop_said {
                    this.scoop_said(&said, cx);
                }
                this.bring_sibling_along(cx);
                match held {
                    Some(Answer { result, manual }) => this.found(result, manual, cx),
                    None => this.check(false, cx),
                }
            });
            if started.is_err() {
                return;
            }
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update(cx, Self::tick).is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// Every [`TICK`]: looks when an hour has gone by on the clock (ten minutes after a look that failed), tries
    /// again a download by itself that broke off, and installs an update nobody has looked at since a start in the
    /// tray once nothing is in the way.
    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        let wait = if self.last_failed { RETRY_AFTER } else { CHECK_EVERY };
        if self.since(self.last_check).is_none_or(|since| since >= wait) {
            self.check(false, cx);
        }
        if self.idle()
            && self.since(self.last_quiet_try).is_none_or(|since| since >= RETRY_AFTER)
            && self.can_fetch_quietly()
        {
            self.download(By::Glint, cx);
        }
        self.install_if_untouched(cx);
    }

    /// The window came to the front: nobody waits unseen any more, and after a long time away Glint looks again. An
    /// update whose install waited for start-up to settle is told about now.
    pub(super) fn window_shown(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.tray.untouched, false) && self.tray.install_later {
            self.announce(cx);
        }
        if self
            .since(self.last_check)
            .is_some_and(|away| away >= LOOK_AGAIN_AFTER_AWAY)
        {
            self.check(false, cx);
        }
    }

    /// The first start after an update says so once, with the release's notes a click away. A fresh install has
    /// no earlier settings and says nothing; versions before 0.6 kept no version, so an update from one of them
    /// counts by its settings (`returning`). Going back to an older version (another copy of Glint on the PC) is
    /// not greeted.
    fn greet(&mut self, returning: bool, cx: &mut Context<Self>) {
        let version = self.config.current.clone();
        let before = self.marks.last_version.clone();
        let mut changed = before.as_deref() != Some(&version);
        self.marks.last_version = Some(version.clone());
        // An install started last time that left an older version running didn't take (the setup program stopped,
        // or Scoop did): that version waits for Restart now, which shows what goes wrong.
        if let Some(installing) = self.marks.installing.clone() {
            if parse_version(&installing).is_some_and(|wanted| wanted > self.current) {
                self.failed_before = Some(installing);
            } else {
                self.marks.installing = None;
                changed = true;
            }
        }
        if changed {
            self.save_marks(cx);
        }
        let went_up = match before.as_deref().map(parse_version) {
            Some(Some(before)) => before < self.current,
            Some(None) => true,
            None => returning,
        };
        if went_up {
            cx.emit(UpdaterEvent::Updated { version });
        }
    }

    /// At start: the setup program a run before downloaded and checked (checked again just now) is ready at once,
    /// without the network. It was told about then; the header's button and Settings say it waits. A check's answer is
    /// weighed against it afterwards, as start-up holds answers until then ([`Answers::Hold`]).
    fn restore(&mut self, record: ReadyRecord, path: PathBuf, cx: &mut Context<Self>) {
        // Nothing is offered before this. An offer that came first some other way would keep its place, and the file
        // would wait for the next start to take it back or clear it away.
        if self.offer.is_some() {
            return;
        }
        self.offer = Some(Offered {
            available: Available {
                url: Available::release_page(&record.version),
                version: record.version,
                notes: None,
                installer: Some(InstallerRef {
                    url: record.url,
                    signature: record.signature,
                }),
            },
            stage: Stage::Ready(path),
        });
        self.install_if_untouched(cx);
        cx.notify();
    }

    /// At start: how this copy's last update through Scoop went. A failure is said; the update is still offered.
    fn scoop_said(&mut self, outcome: &scoop::Outcome, cx: &mut Context<Self>) {
        let arrived = parse_version(&outcome.target).is_some_and(|target| self.current >= target);
        if outcome.ok || arrived || self.marks.scoop_told.as_deref() == Some(outcome.target.as_str()) {
            return;
        }
        self.marks.scoop_told = Some(outcome.target.clone());
        self.save_marks(cx);
        let said = outcome
            .message
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(|line| line.chars().take(240).collect::<String>());
        let error = Arc::new(InstallError::Scoop { said });
        self.install_error = Some(error.clone());
        let url = if parse_version(&outcome.target).is_some() {
            Available::release_page(&outcome.target)
        } else {
            RELEASES.to_string()
        };
        cx.emit(UpdaterEvent::Failed { error, url });
    }

    /// The setup program's copy: a Scoop copy beside it that is behind is brought along by Scoop, so that Scoop
    /// (and UniGetUI, which reads it) stops listing the old version. Nothing waits and nothing starts; once per
    /// version, and again after a while if it is still behind (Scoop's bucket lags the release by minutes, and
    /// Scoop skips a copy that is running).
    fn bring_sibling_along(&mut self, cx: &mut Context<Self>) {
        if !self.auto || self.config.policy != Policy::SelfUpdating {
            return;
        }
        let Some(sibling) = self.config.sibling.clone() else {
            return;
        };
        let behind = sibling
            .version
            .as_deref()
            .and_then(parse_version)
            .is_some_and(|version| version < self.current);
        if !behind {
            return;
        }
        let now = unix_seconds(self.now());
        let tried_lately = self.marks.sibling_tried.as_deref() == Some(self.config.current.as_str())
            && self
                .marks
                .sibling_tried_at
                .is_some_and(|at| now.saturating_sub(at) < SIBLING_AGAIN.as_secs());
        if tried_lately {
            return;
        }
        self.marks.sibling_tried = Some(self.config.current.clone());
        self.marks.sibling_tried_at = Some(now);
        self.save_marks(cx);
        let job = scoop::Job::new(
            &sibling,
            &self.config.current,
            self.config.work_dir.join(scoop::SIBLING_RESULT),
        );
        let (dir, launcher) = (self.config.work_dir.clone(), self.launcher.clone());
        cx.background_spawn(async move {
            if let Err(error) = scoop::start(&dir, scoop::SIBLING_JOB, &job, &*launcher) {
                glint_core::crash::note(format_args!("couldn't bring Scoop's copy of Glint along: {error}"));
            }
        })
        .detach();
    }

    /// Whether `version` is new for the notice, remembering that it was shown. Without storage a notice can repeat,
    /// which beats never showing it.
    fn first_notice(&mut self, version: &str, cx: &mut Context<Self>) -> bool {
        if self.marks.noticed.as_deref() == Some(version) {
            return false;
        }
        self.marks.noticed = Some(version.to_string());
        self.save_marks(cx);
        true
    }

    /// Writes the marks now, on this thread: for what must be on disk before Glint quits.
    ///
    /// # Errors
    ///
    /// When there's no file for them, or it can't be written.
    fn save_marks_now(&mut self) -> Result<(), MarkError> {
        let path = self.config.marks.clone().ok_or(MarkError::NoFile)?;
        let text = serde_json::to_string_pretty(&self.marks).map_err(MarkError::Encode)?;
        self.marks_saved += 1;
        let mut newest = locked(&self.marks_written);
        write_marks(&path, &text)?;
        *newest = self.marks_saved;
        Ok(())
    }

    /// Whether `version` may install without anyone asking: not one whose install didn't take before, nor one whose
    /// installing mark couldn't be saved.
    fn unattended(&self, version: &str) -> bool {
        self.failed_before.as_deref() != Some(version) && self.unmarked.as_deref() != Some(version)
    }

    /// Writes the marks on a background thread. The writes land in order: an earlier snapshot finishing late never
    /// replaces a later one (a greeting's and a notice's, saved a moment apart). A write that fails goes to the crash
    /// log; without a file nothing is kept, and a notice can repeat, which beats never showing it.
    fn save_marks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.config.marks.clone() else {
            return;
        };
        let text = match serde_json::to_string_pretty(&self.marks) {
            Ok(text) => text,
            Err(error) => return note_unsaved(&MarkError::Encode(error)),
        };
        self.marks_saved += 1;
        let (saved, written) = (self.marks_saved, self.marks_written.clone());
        cx.background_spawn(async move {
            let mut newest = locked(&written);
            if saved > *newest {
                match write_marks(&path, &text) {
                    Ok(()) => *newest = saved,
                    Err(error) => note_unsaved(&error),
                }
            }
        })
        .detach();
    }

    /// Looks for a newer version, also when one is known already (a newer release takes its place). On its own (at
    /// start and by the clock) it says so once per version; asked from Settings (`manual`), the outcome shows there.
    /// Nothing happens while checking or installing, or in a copy that never updates.
    pub(crate) fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        if crate::platform::secondary::is_secondary() {
            return;
        }
        if matches!(self.status, Status::Checking | Status::Store | Status::Off) || self.install_state().working() {
            return;
        }
        self.status = Status::Checking;
        self.last_check = Some(self.now());
        cx.notify();
        let source = self.source.clone();
        let policy = self.config.policy;
        let current = self.current.clone();
        let finding = core_bridge::call(async move { find(&*source, policy, &current).await });
        cx.spawn(async move |this, cx| {
            let result = finding.await;
            this.update(cx, |this, cx| this.found(result, manual, cx)).ok();
        })
        .detach();
    }

    fn found(&mut self, result: Result<Option<Available>, CheckError>, manual: bool, cx: &mut Context<Self>) {
        if let Answers::Hold(held) = &mut self.answers {
            *held = Some(Answer { result, manual });
            return;
        }
        match result {
            Ok(Some(found)) => {
                self.status = Status::Idle;
                self.last_failed = false;
                if self.takes_place(&found) {
                    self.offer(found, manual, cx);
                }
            }
            Ok(None) => {
                self.status = Status::Latest;
                self.last_failed = false;
            }
            Err(error) => {
                self.status = Status::Failed(Arc::new(error));
                self.last_failed = true;
            }
        }
        cx.notify();
    }

    /// Whether `found` takes the place of the version on offer: it is newer, or it is the same version with a setup
    /// program other than the offer's (the feed answered where GitHub's fallback answered before, or the release's
    /// setup program was signed or uploaded again). An offer without a setup program never pushes out one with a
    /// setup program. GitHub's fallback answers only while the feed can't be read, so the newer version takes the place
    /// at a later look that reads the feed, or is offered once the older one is installed. A version that is being
    /// installed keeps its place until Glint has quit or the install didn't start, and one the person is asked about
    /// installing keeps it until they answer.
    fn takes_place(&self, found: &Available) -> bool {
        match &self.offer {
            None => true,
            Some(Offered {
                stage: Stage::Launching { .. },
                ..
            }) => false,
            Some(_) if self.asking.strong_count() > 0 => false,
            Some(Offered { available: known, .. }) if known.installer.is_some() && found.installer.is_none() => false,
            Some(Offered { available: known, .. }) => {
                is_newer(&found.version, &known.version)
                    || (is_same(&found.version, &known.version) && found.installer != known.installer)
            }
        }
    }

    /// Offers `found` in place of the version offered so far, whose download stops and whose files go. It then comes
    /// in by itself when it can (and says so once it's in), installs at once after a start in the tray (Scoop), or is
    /// told about once. A download the person asked for of the same version goes on with `found`'s setup program.
    fn offer(&mut self, found: Available, manual: bool, cx: &mut Context<Self>) {
        let mut asked = false;
        if let Some(old) = self.offer.take() {
            self.withdraw(&old, cx);
            if let Stage::Downloading { job, .. } | Stage::Checking { job } = old.stage
                && job.by == By::Person
            {
                asked = is_same(&old.available.version, &found.version);
                if !asked {
                    cx.emit(UpdaterEvent::Replaced);
                }
            }
        }
        self.install_error = None;
        let version = found.version.clone();
        self.offer = Some(Offered {
            available: found,
            stage: Stage::Idle,
        });
        if asked {
            self.download(By::Person, cx);
        } else if self.can_fetch_quietly() {
            self.download(By::Glint, cx);
        } else if self.config.policy == Policy::Scoop && self.install_if_untouched(cx) {
            // Handed to Scoop before anyone looks.
        } else if !manual && self.first_notice(&version, cx) {
            cx.emit(UpdaterEvent::Found {
                version,
                offer: self.offer_kind(),
            });
        }
    }

    /// Clears away what the offer `old` left: its download may no longer write, and its part, its checked file and
    /// `ready.json` are removed on a background thread, before any later download starts ([`Tickets`]).
    fn withdraw(&self, old: &Offered, cx: &mut Context<Self>) {
        if let Some(installer) = &old.available.installer {
            let name = file_name(&installer.url);
            self.tickets.void(download_files(&self.config.work_dir, &name));
            let tickets = self.tickets.clone();
            cx.background_spawn(async move { tickets.clear().iter().for_each(note_left) })
                .detach();
        }
    }

    /// Whether the offered update can come in without asking: updates install by themselves, this is the setup
    /// program's copy, the feed names a setup program (not one refused before), and the connection isn't metered.
    fn can_fetch_quietly(&self) -> bool {
        self.auto
            && self.config.policy == Policy::SelfUpdating
            && self.available().is_some_and(|available| {
                available
                    .installer
                    .as_ref()
                    .is_some_and(|installer| self.refused.as_ref() != Some(installer))
            })
            && !self.source.metered()
    }

    fn offer_kind(&self) -> Offer {
        match self.config.policy {
            Policy::SelfUpdating if self.available().is_some_and(|a| a.installer.is_some()) => Offer::Install,
            Policy::Scoop => Offer::Scoop,
            _ => Offer::Download,
        }
    }

    /// Install, Restart now, Update: a checked download restarts into it now (after the questions before quitting); one
    /// coming in the background restarts once it's in, with its progress showing; otherwise the setup program downloads
    /// with progress and then restarts. A Scoop copy hands over to Scoop, and a copy that can't install it opens the
    /// release page.
    pub(crate) fn install(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = &self.offer else {
            return;
        };
        match self.config.policy {
            Policy::Store | Policy::Off => return,
            Policy::Scoop if self.config.scoop.is_some() => return self.go_ahead(Relaunch::Window, cx),
            Policy::SelfUpdating if offer.available.installer.is_some() => {}
            _ => return cx.open_url(&offer.available.url),
        }
        let percent = self.install_state().percent();
        let Some(offer) = &mut self.offer else {
            return;
        };
        match &mut offer.stage {
            Stage::Downloading { job, .. } | Stage::Checking { job } if job.by == By::Glint => {
                job.by = By::Person;
                cx.emit(UpdaterEvent::Downloading {
                    version: offer.available.version.clone(),
                    percent,
                });
                cx.notify();
            }
            Stage::Downloading { .. } | Stage::Checking { .. } | Stage::Launching { .. } => {}
            Stage::Ready(_) => self.go_ahead(Relaunch::Window, cx),
            Stage::Idle => self.download(By::Person, cx),
        }
    }

    /// Downloads the offered setup program into the updates folder (`<name>.part`, picked up where an earlier try
    /// stopped), checks its signature on a background thread before anything else touches it, and keeps it there
    /// with `ready.json`. The download writes with a ticket of its own, so once a newer version takes the offer's
    /// place it stops, and what it comes to changes nothing. The folder is only touched off this thread.
    fn download(&mut self, by: By, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let Some(installer) = offer.available.installer.clone() else {
            return;
        };
        let version = offer.available.version.clone();
        let job = Job {
            ticket: self.tickets.take(),
            by,
        };
        offer.stage = Stage::Downloading {
            job,
            received: 0,
            total: None,
        };
        self.install_error = None;
        match by {
            By::Glint => self.last_quiet_try = Some(self.now()),
            By::Person => cx.emit(UpdaterEvent::Downloading {
                version: version.clone(),
                percent: Some(0),
            }),
        }
        cx.notify();

        let name = file_name(&installer.url);
        let target = Target::new(&self.config.work_dir, &name);
        let part = target.part().to_path_buf();
        let target = Arc::new(Mutex::new(target));
        let (progress_in, progress_out) = async_channel::unbounded::<(u64, Option<u64>)>();
        let sink: Sink = {
            let (tickets, target) = (self.tickets.clone(), target.clone());
            Box::new(move |piece| {
                tickets
                    .write(job.ticket, || locked(&target).take(piece, &progress_in))
                    .unwrap_or(Err(PartError::Withdrawn))
            })
        };
        cx.spawn(async move |this, cx| {
            while let Ok((received, total)) = progress_out.recv().await {
                if this
                    .update(cx, |this, cx| this.progress(job.ticket, received, total, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        let (source, url, tickets) = (self.source.clone(), installer.url.clone(), self.tickets.clone());
        let ending = Ending {
            target,
            tickets: self.tickets.clone(),
            ticket: job.ticket,
            record: ReadyRecord {
                version,
                file: name,
                url: installer.url,
                signature: installer.signature,
            },
            key: self.config.public_key.clone(),
            dir: self.config.work_dir.clone(),
        };
        cx.spawn(async move |this, cx| {
            let begun = cx.background_spawn(async move {
                let (from, stay) = tickets.begin(job.ticket, &part);
                stay.iter().for_each(note_left);
                from
            });
            // A newer offer took this one's place meanwhile, so nothing is asked for.
            let Some(from) = begun.await else {
                return;
            };
            let downloaded = core_bridge::call(source.download(url, from, sink)).await;
            if downloaded.is_ok() {
                this.update(cx, |this, cx| this.checking(job.ticket, cx)).ok();
            }
            let ended = cx.background_spawn(async move { ending.end(downloaded) }).await;
            this.update(cx, |this, cx| this.fetched(job.ticket, ended, cx)).ok();
        })
        .detach();
    }

    /// The download with `ticket` has `received` bytes of `total`, applied while it is still the one coming in.
    fn progress(&mut self, ticket: u64, received: u64, total: Option<u64>, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let Stage::Downloading {
            job,
            received: had,
            total: of,
        } = &mut offer.stage
        else {
            return;
        };
        if job.ticket != ticket {
            return;
        }
        let before = of.map(|of| percent(*had, of));
        (*had, *of) = (received, total);
        let now = total.map(|total| percent(received, total));
        if job.by == By::Person && (now != before || total.is_none()) {
            cx.emit(UpdaterEvent::Downloading {
                version: offer.available.version.clone(),
                percent: now,
            });
        }
        cx.notify();
    }

    /// The download with `ticket` is in, and its signature is being checked.
    fn checking(&mut self, ticket: u64, cx: &mut Context<Self>) {
        if let Some(offer) = &mut self.offer
            && let Stage::Downloading { job, .. } = offer.stage
            && job.ticket == ticket
        {
            offer.stage = Stage::Checking { job };
            cx.notify();
        }
    }

    /// What the download with `ticket` came to: its checked file, or why there is none. A download the offer has
    /// moved on from (none: it stopped writing) changes nothing, and [`Updater::withdraw`] cleared its files.
    fn fetched(&mut self, ticket: u64, ended: Option<Result<PathBuf, InstallError>>, cx: &mut Context<Self>) {
        let Some(offer) = &mut self.offer else {
            return;
        };
        let (Stage::Downloading { job, .. } | Stage::Checking { job }) = offer.stage else {
            return;
        };
        let Some(ended) = ended.filter(|_| job.ticket == ticket) else {
            return;
        };
        let version = offer.available.version.clone();
        match ended {
            Ok(path) => {
                offer.stage = Stage::Ready(path);
                self.now_ready(version, job.by, cx);
            }
            Err(error) => {
                offer.stage = Stage::Idle;
                if matches!(error, InstallError::Refused(_)) {
                    self.refused.clone_from(&offer.available.installer);
                }
                self.failed(error, job.by == By::Glint, cx);
            }
        }
    }

    /// The download is in and checked: Glint restarts into it if the person asked; after a start in the tray that
    /// nobody has looked at, it installs unseen; otherwise it waits, and says so once, with what it waits for.
    fn now_ready(&mut self, version: String, by: By, cx: &mut Context<Self>) {
        if by == By::Person {
            cx.emit(UpdaterEvent::Ready { version, waits: None });
            cx.notify();
            return self.go_ahead(Relaunch::Window, cx);
        }
        cx.notify();
        if self.install_if_untouched(cx) {
            return;
        }
        if let Some(waits) = self.waits()
            && self.first_notice(&version, cx)
        {
            cx.emit(UpdaterEvent::Ready {
                version,
                waits: Some(waits),
            });
        }
    }

    /// Installing didn't work. A download Glint started by itself (`quiet`) fails quietly: the update is offered as
    /// it would have been (once), and the clock tries the download again. Otherwise the notice says why, and the
    /// crash log keeps the cause in English.
    fn failed(&mut self, error: InstallError, quiet: bool, cx: &mut Context<Self>) {
        let error = Arc::new(error);
        self.install_error = Some(error.clone());
        match self.available().cloned() {
            Some(available) if quiet => {
                if self.first_notice(&available.version, cx) {
                    cx.emit(UpdaterEvent::Found {
                        version: available.version,
                        offer: self.offer_kind(),
                    });
                }
            }
            available => {
                glint_core::crash::note(format_args!("couldn't install the update: {error}"));
                cx.emit(UpdaterEvent::Failed {
                    error,
                    url: available.map_or_else(|| RELEASES.to_string(), |a| a.url),
                });
            }
        }
        cx.notify();
    }

    /// Asks what quitting asks, and on yes starts the setup program (or Scoop). On no it stays [`Install::Ready`]:
    /// Install asks again without downloading again. A newer version found before the answer waits for the next
    /// look ([`Updater::takes_place`]).
    fn go_ahead(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        let confirm = self.hooks.confirm_quit.clone();
        let asking = self.asking.upgrade().unwrap_or_else(|| {
            let asking = Rc::new(());
            self.asking = Rc::downgrade(&asking);
            asking
        });
        // After this update ends: a hook that has nothing to ask calls straight back into the model.
        cx.defer(move |cx| {
            confirm(
                cx,
                Box::new(move |cx| {
                    me.update(cx, |this, cx| {
                        if let Err(error) = this.launch(relaunch, cx) {
                            this.failed(error, false, cx);
                        }
                    })
                    .ok();
                    // Answered: from now on a newer version may take the offer's place.
                    drop(asking);
                }),
            );
        });
    }

    /// Saves, stops the tools (the setup program replaces rg, fd and the sizing workers' Glint.exe, which it can't
    /// while they run), checks the file once more and runs it, or hands over to Scoop; then quits. Anything that
    /// goes wrong leaves Glint running.
    ///
    /// # Errors
    ///
    /// When the install would run unattended and its installing mark can't be saved; nothing starts then.
    fn launch(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) -> Result<(), InstallError> {
        // The offer asked about keeps its place until the answer, so nothing is ready only after an earlier yes to it
        // (Install pressed twice), which started the install or said why it couldn't.
        let Some(Starter { version, start, file }) = self.starter(relaunch) else {
            return Ok(());
        };
        let before = match self.mark_installing(&version) {
            Ok(before) => before,
            Err(error) if relaunch.unattended() => return Err(error.into()),
            // The person asked for it and sees the setup program's progress and errors, and updates keep working
            // while the data folder can't be written.
            Err(error) => {
                glint_core::crash::note(format_args!("installing {version} as asked, without its mark: {error}"));
                self.marks.installing.clone()
            }
        };
        self.set_stage(Stage::Launching { file });
        cx.emit(UpdaterEvent::Installing { version });
        cx.notify();
        // Settings, the history and the rest are written now, before anything can end the process.
        persistence::save_now(cx);
        let app = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let stopping = glint_core::host::async_runtime::spawn(async move {
            use glint_core::host::Manager;
            match app.as_ref().and_then(Manager::try_state::<glint_core::AppState>) {
                Some(state) => glint_core::stop_tools(state).await,
                None => Ok(()),
            }
        });
        let launcher = self.launcher.clone();
        let quit = self.hooks.quit.clone();
        cx.spawn(async move |this, cx| {
            // The tools were told to stop either way. An install that fails on one still running is marked as tried.
            if let Err(error) = stopping.await.and_then(|stopped| stopped) {
                glint_core::crash::note(format_args!(
                    "couldn't wait for the tools to stop before installing: {error}"
                ));
            }
            let started = cx.background_spawn(async move { start(&*launcher) }).await;
            match started {
                Ok(()) => {
                    cx.update(|cx| quit(cx));
                }
                Err(error) => {
                    // Glint keeps running, and the notice says why. Without the model Glint is closing, and the
                    // installing mark left on disk keeps the next start from installing this version unattended.
                    this.update(cx, |this, cx| {
                        this.not_started(&error, before);
                        this.failed(error, false, cx);
                    })
                    .ok();
                }
            }
        })
        .detach();
        Ok(())
    }

    /// How the offered version installs as things stand: the checked setup program, checked once more because it
    /// has waited in a folder since, or Scoop's helper. None when it is ready for neither.
    fn starter(&self, relaunch: Relaunch) -> Option<Starter> {
        let offer = self.offer.as_ref()?;
        let version = offer.available.version.clone();
        let (start, file): (Start, _) = match (self.config.policy, &offer.stage) {
            (Policy::SelfUpdating, Stage::Ready(path)) => {
                let installer = offer.available.installer.clone()?;
                let (file, key, wanted) = (path.clone(), self.config.public_key.clone(), version.clone());
                let (path, parameters, dir) = (
                    path.clone(),
                    installer_parameters(relaunch),
                    self.config.work_dir.clone(),
                );
                let start: Start = Box::new(move |launcher| {
                    if let Err(refused) = verify_file(&path, &installer.signature, &key, &wanted) {
                        // The next start checks a file left here again, and refuses it again.
                        for left in [remove(&path), forget_ready(&dir)] {
                            if let Err(error) = left {
                                note_left(&error);
                            }
                        }
                        return Err(InstallError::Refused(refused));
                    }
                    launcher.launch(&path, &parameters).map_err(InstallError::Launch)
                });
                (start, Some(file))
            }
            (Policy::Scoop, Stage::Idle) => {
                let job = self.scoop_job(&version, relaunch)?;
                let dir = self.config.work_dir.clone();
                let start: Start = Box::new(move |launcher| {
                    scoop::start(&dir, scoop::JOB, &job, launcher).map_err(InstallError::Helper)
                });
                (start, None)
            }
            _ => return None,
        };
        Some(Starter { version, start, file })
    }

    /// Marks `version` as installing, on disk before anything starts, and says what the mark was before.
    ///
    /// # Errors
    ///
    /// When the mark can't be saved. It stays as it was then, and `version` doesn't install unattended for the rest of
    /// this run.
    fn mark_installing(&mut self, version: &str) -> Result<Option<String>, MarkError> {
        let before = self.marks.installing.replace(version.to_string());
        match self.save_marks_now() {
            Ok(()) => Ok(before),
            Err(error) => {
                self.marks.installing = before;
                self.unmarked = Some(version.to_string());
                Err(error)
            }
        }
    }

    /// The install didn't start: the mark goes back to what it was (`before`), and the checked file waits again
    /// unless `error` says it was refused or is gone.
    fn not_started(&mut self, error: &InstallError, before: Option<String>) {
        if self.marks.installing != before {
            self.marks.installing = before;
            // Left on disk, the mark makes the next start wait for Restart now, which is the safe way to be wrong.
            if let Err(error) = self.save_marks_now() {
                glint_core::crash::note(format_args!("couldn't take back the installing mark: {error}"));
            }
        }
        if let Some(offer) = &mut self.offer
            && let Stage::Launching { file } = &mut offer.stage
        {
            let intact = matches!(
                error,
                InstallError::Launch(LaunchError::Denied | LaunchError::Failed(_))
            );
            offer.stage = file.take().filter(|_| intact).map_or(Stage::Idle, Stage::Ready);
        }
    }

    /// The Scoop helper's job for this copy: to `version`, waiting for this process, then starting Glint again as
    /// `relaunch` says.
    fn scoop_job(&self, version: &str, relaunch: Relaunch) -> Option<scoop::Job> {
        let copy = self.config.scoop.as_ref()?;
        let mut job = scoop::Job::new(copy, version, self.config.work_dir.join(scoop::RESULT));
        job.wait_for = self.config.pid;
        if relaunch != Relaunch::No {
            job.relaunch = Some(copy.current_exe());
        }
        if relaunch == Relaunch::Tray {
            job.relaunch_args = vec!["--tray".to_string()];
        }
        Some(job)
    }

    /// Glint is quitting (from `on_app_quit`, before the process ends): a checked update installs now, silently,
    /// starting nothing after it, and a Scoop copy hands its update to Scoop. Only when updates install by
    /// themselves, never while Windows signs out or shuts down, and never while another Glint process runs this
    /// exe. True when it started, false when there was nothing to start.
    ///
    /// # Errors
    ///
    /// When the installing mark can't be saved, so nothing starts, or the setup program or Scoop's helper didn't start.
    pub(super) fn install_on_quit(&mut self) -> Result<bool, InstallError> {
        if crate::platform::secondary::is_secondary()
            || !self.auto
            || self.launcher.session_ending()
            || self.launcher.others_running()
        {
            return Ok(false);
        }
        if !self
            .available()
            .is_some_and(|available| self.unattended(&available.version))
        {
            return Ok(false);
        }
        let Some(Starter { version, start, file }) = self.starter(Relaunch::No) else {
            return Ok(false);
        };
        let before = self.mark_installing(&version)?;
        self.set_stage(Stage::Launching { file });
        // Checked and started right here, as the app is going. The process ends once this returns, and a check left
        // to another thread could be cut off after the installing mark is saved, which leaves the update waiting for
        // the person at the next start.
        start(&*self.launcher)
            .map(|()| true)
            .inspect_err(|error| self.not_started(error, before))
    }

    /// After a start in the tray, while nobody has opened the window: a ready update installs now, silently, and
    /// Glint starts again in the tray (a Scoop copy's goes to Scoop), unless something is going on or another Glint
    /// process runs. Start-up settles first ([`SETTLE`]), and an update that can't install by then is told about.
    /// True when it is installing, or will be shortly, so the caller says nothing.
    fn install_if_untouched(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.tray.untouched || !self.auto || crate::platform::secondary::is_secondary() {
            return false;
        }
        let ready = self.offer.as_ref().is_some_and(|offer| {
            self.unattended(&offer.available.version)
                && match (self.config.policy, &offer.stage) {
                    (Policy::SelfUpdating, Stage::Ready(_)) => true,
                    (Policy::Scoop, Stage::Idle) => self.config.scoop.is_some(),
                    _ => false,
                }
        });
        if !ready || (self.hooks.busy)(cx) || self.launcher.others_running() {
            return false;
        }
        let since_start = self.now().duration_since(self.started_at).unwrap_or_default();
        if since_start < SETTLE {
            if !self.tray.install_later {
                self.tray.install_later = true;
                let wait = SETTLE.saturating_sub(since_start);
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    this.update(cx, |this, cx| {
                        this.tray.install_later = false;
                        if !this.install_if_untouched(cx) {
                            this.announce(cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            return true;
        }
        match self.launch(Relaunch::Tray, cx) {
            Ok(()) => true,
            Err(error) => {
                // About says why it waits, and the crash log keeps it.
                glint_core::crash::note(format_args!("{error}"));
                self.install_error = Some(Arc::new(error));
                false
            }
        }
    }

    /// Tells once about the offer whose notice was held back while its install after a start in the tray waited for
    /// start-up to settle: the update that is in and checked, or Scoop's.
    fn announce(&mut self, cx: &mut Context<Self>) {
        let Some(offer) = &self.offer else {
            return;
        };
        let version = offer.available.version.clone();
        let event = match &offer.stage {
            Stage::Ready(_) => UpdaterEvent::Ready {
                version: version.clone(),
                waits: self.waits(),
            },
            Stage::Idle if self.config.policy == Policy::Scoop => UpdaterEvent::Found {
                version: version.clone(),
                offer: Offer::Scoop,
            },
            _ => return,
        };
        if self.first_notice(&version, cx) {
            cx.emit(event);
        }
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
fn note_left(error: &RemoveError) {
    glint_core::crash::note(format_args!("{error}"));
}

/// Writes the marks' `text` to `path`.
///
/// # Errors
///
/// When the file can't be written.
fn write_marks(path: &Path, text: &str) -> Result<(), MarkError> {
    persistence::write_atomic(path, text.as_bytes()).map_err(|error| MarkError::Write(error.into()))
}

/// A save of the marks that failed, kept in the crash log, as nothing else shows it.
fn note_unsaved(error: &MarkError) {
    glint_core::crash::note(format_args!("{error}"));
}

/// Whether version `a` is newer than `b` (both readable).
fn is_newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
}

/// Whether versions `a` and `b` are the same (both readable).
fn is_same(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a == b)
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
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
