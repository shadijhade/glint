use super::feed::{Available, InstallerRef, parse_version};
use super::files::{
    KeepError, PartError, ReadyRecord, STALE_AFTER, Target, file_name, forget_ready, keep_or_clear, keep_ready,
    read_marks, remove_download, sweep,
};
use super::installer::{LaunchError, Launcher, Relaunch, installer_parameters};
use super::signature::{Refusal, verify_file};
use super::source::{CheckError, DownloadError, Sink, Source, find};
use super::{CHECK_EVERY, LOOK_AGAIN_AFTER_AWAY, PUBLIC_KEY, RELEASES, RETRY_AFTER, TICK, scoop};
use crate::kit::prelude::*;
use crate::{core_bridge, persistence};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// After a start in the tray, an update waits this long before installing itself (start-up settles first).
const SETTLE: Duration = Duration::from_secs(20);

/// A Scoop copy beside this one that is still behind is tried again after this long (Scoop's bucket follows a
/// release by minutes, and Scoop skips an app that is running).
const SIBLING_AGAIN: Duration = Duration::from_hours(6);

// ---- The model --------------------------------------------------------------------------------------------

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

/// What the model tells the app. [`show`] words them.
#[derive(Clone, Debug)]
pub(crate) enum UpdaterEvent {
    /// A check nobody asked for found a version it hasn't told about yet, which isn't coming in by itself: "Update
    /// available".
    Found { version: String, offer: Offer },
    /// Downloaded and checked. `waiting`: it came in the background and waits ("Update ready", with Restart now);
    /// otherwise Glint restarts into it right away.
    Ready { version: String, waiting: bool },
    /// The first start after an update: "Updated to Glint X" with What's new.
    Updated { version: String },
    /// The download the person asked for goes on: `percent` when the size is known.
    Downloading { version: String, percent: Option<u8> },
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
}

/// The question before quitting: given what to do on yes.
pub(crate) type ConfirmQuit = Rc<dyn Fn(&mut App, Box<dyn FnOnce(&mut App)>)>;

/// How the model reaches the rest of the app. All run on the UI thread.
#[derive(Clone)]
pub(crate) struct Hooks {
    /// Asks what quitting asks (a copy still running) and runs the callback only on yes; runs it
    /// at once when nothing is in the way. startup.rs's `ask_before_quitting` is this, with its final step passed
    /// in instead of `quit_now`.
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
            .map_or_else(|| "Glint.exe".into(), |name| name.to_string_lossy().into_owned());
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
                .then(|| scoop::installed("glint", &exe_name))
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
    available: Option<Available>,
    status: Status,
    install: Install,
    /// Why the last install failed, shown in About.
    install_error: Option<Arc<InstallError>>,
    /// The downloaded, checked setup program.
    ready: Option<PathBuf>,
    marks: Marks,
    /// How many times the marks were saved, and the newest save on disk: writes land in order.
    marks_saved: u64,
    marks_written: Arc<Mutex<u64>>,
    /// Updates install by themselves (Settings → About): downloaded in the background, installed on quitting or
    /// after a start in the tray.
    pub(super) auto: bool,
    fetch: Fetch,
    /// A version whose download was refused (its signature): it isn't fetched again by itself.
    refused: Option<String>,
    /// A version whose install was started before and didn't take: it installs again only when asked.
    failed_before: Option<String>,
    /// When Glint last looked (by the wall clock), whether that failed, and when it last downloaded by itself.
    last_check: Option<SystemTime>,
    last_failed: bool,
    last_quiet_try: Option<SystemTime>,
    /// When this run started (by the wall clock).
    started_at: SystemTime,
    tray: Tray,
}

/// What the download going on is for.
#[derive(Default)]
struct Fetch {
    /// Glint started it itself: no progress notices, and it waits once it is in.
    quiet: bool,
    /// Glint restarts as soon as the download is in (Install, or Restart now while it was coming).
    restart_when_ready: bool,
}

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
            available: None,
            status,
            install: Install::None,
            install_error: None,
            ready: None,
            marks: Marks::default(),
            marks_saved: 0,
            marks_written: Arc::new(Mutex::new(0)),
            auto: false,
            fetch: Fetch::default(),
            refused: None,
            failed_before: None,
            last_check: None,
            last_failed: false,
            last_quiet_try: None,
            started_at,
            tray: Tray {
                untouched,
                install_later: false,
            },
        }
    }

    /// The newer version, once one is found.
    #[must_use]
    pub(crate) fn available(&self) -> Option<&Available> {
        self.available.as_ref()
    }

    /// How the last check went.
    #[must_use]
    pub(crate) fn status(&self) -> &Status {
        &self.status
    }

    /// How far installing has got.
    #[must_use]
    pub(crate) fn install_state(&self) -> &Install {
        &self.install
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
    #[must_use]
    pub(super) fn downloaded(&self) -> Option<&Path> {
        self.ready.as_deref()
    }

    /// When Glint last looked, by the wall clock.
    #[must_use]
    pub(crate) fn last_checked(&self) -> Option<SystemTime> {
        self.last_check
    }

    /// Whether the download going on is one Glint started by itself (nothing to do until it is in).
    #[must_use]
    pub(crate) fn fetching_quietly(&self) -> bool {
        self.fetch.quiet && self.install.working()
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
        if on && self.install == Install::None && self.ready.is_none() && self.can_fetch_quietly() {
            self.download(true, cx);
        }
        cx.notify();
    }

    /// At start: reads what was remembered, greets a first start after an update, takes back a setup program a run
    /// before downloaded, hears how an update through Scoop went, brings a Scoop copy beside this one along, looks, and
    /// keeps looking by the clock.
    pub(super) fn start(&mut self, cx: &mut Context<Self>) {
        // A secondary window leaves the updating (and the marks file) to the main process.
        if crate::platform::secondary::is_secondary() {
            return;
        }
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
                this.marks = marks;
                this.greet(returning, cx);
                if let Some((record, path)) = kept {
                    this.restore(record, path, cx);
                }
                if let Some(said) = scoop_said {
                    this.scoop_said(&said, cx);
                }
                this.bring_sibling_along(cx);
                this.check(false, cx);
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
        if self.install == Install::None
            && self.ready.is_none()
            && self.since(self.last_quiet_try).is_none_or(|since| since >= RETRY_AFTER)
            && self.can_fetch_quietly()
        {
            self.download(true, cx);
        }
        self.install_if_untouched(cx);
    }

    /// The window came to the front: nobody waits unseen any more, and after a long time away Glint looks again.
    pub(super) fn window_shown(&mut self, cx: &mut Context<Self>) {
        self.tray.untouched = false;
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
    /// without the network. It was told about then; the header's button and Settings say it waits.
    fn restore(&mut self, record: ReadyRecord, path: PathBuf, cx: &mut Context<Self>) {
        self.available = Some(Available {
            url: Available::release_page(&record.version),
            version: record.version,
            notes: None,
            installer: Some(InstallerRef {
                url: record.url,
                signature: record.signature,
            }),
        });
        self.ready = Some(path);
        self.install = Install::Ready;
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
                eprintln!("glint: couldn't bring Scoop's copy of Glint along: {error}");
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
    fn save_marks_now(&mut self) {
        let (Some(path), Ok(text)) = (self.config.marks.clone(), serde_json::to_string_pretty(&self.marks)) else {
            return;
        };
        self.marks_saved += 1;
        let mut newest = locked(&self.marks_written);
        let _ = persistence::write_atomic(&path, text.as_bytes());
        *newest = self.marks_saved;
    }

    /// Whether `version` may install without anyone asking: not one whose install didn't take before.
    fn unattended(&self, version: &str) -> bool {
        self.failed_before.as_deref() != Some(version)
    }

    /// Writes the marks on a background thread. The writes land in order: an earlier snapshot finishing late never
    /// replaces a later one (a greeting's and a notice's, saved a moment apart).
    fn save_marks(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.config.marks.clone() else {
            return;
        };
        let Ok(text) = serde_json::to_string_pretty(&self.marks) else {
            return;
        };
        self.marks_saved += 1;
        let (saved, written) = (self.marks_saved, self.marks_written.clone());
        cx.background_spawn(async move {
            let mut newest = locked(&written);
            if saved > *newest {
                let _ = persistence::write_atomic(&path, text.as_bytes());
                *newest = saved;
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
        if matches!(self.status, Status::Checking | Status::Store | Status::Off) || self.install.working() {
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
            let _ = this.update(cx, |this, cx| this.found(result, manual, cx));
        })
        .detach();
    }

    fn found(&mut self, result: Result<Option<Available>, CheckError>, manual: bool, cx: &mut Context<Self>) {
        match result {
            Ok(Some(found)) => {
                self.status = Status::Idle;
                self.last_failed = false;
                let newer = self
                    .available
                    .as_ref()
                    .is_none_or(|known| is_newer(&found.version, &known.version));
                if newer {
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

    /// A newer version than any offered so far: it takes the place of an older one (download and all), then comes
    /// in by itself when it can (and says so once it's in), installs at once after a start in the tray (Scoop), or
    /// is told about once.
    fn offer(&mut self, found: Available, manual: bool, cx: &mut Context<Self>) {
        if let Some(old) = self.ready.take() {
            remove_download(&old);
            forget_ready(&self.config.work_dir);
        }
        self.install = Install::None;
        self.install_error = None;
        self.fetch.restart_when_ready = false;
        let version = found.version.clone();
        self.available = Some(found);
        if self.can_fetch_quietly() {
            self.download(true, cx);
        } else if self.config.policy == Policy::Scoop && self.install_if_untouched(cx) {
            // Handed to Scoop before anyone looks.
        } else if !manual && self.first_notice(&version, cx) {
            cx.emit(UpdaterEvent::Found {
                version,
                offer: self.offer_kind(),
            });
        }
    }

    /// Whether the offered update can come in without asking: updates install by themselves, this is the setup
    /// program's copy, the feed names a setup program (not one refused before), and the connection isn't metered.
    fn can_fetch_quietly(&self) -> bool {
        self.auto
            && self.config.policy == Policy::SelfUpdating
            && self.available.as_ref().is_some_and(|available| {
                available.installer.is_some() && self.refused.as_deref() != Some(available.version.as_str())
            })
            && !self.source.metered()
    }

    fn offer_kind(&self) -> Offer {
        match self.config.policy {
            Policy::SelfUpdating if self.available.as_ref().is_some_and(|a| a.installer.is_some()) => Offer::Install,
            Policy::Scoop => Offer::Scoop,
            _ => Offer::Download,
        }
    }

    /// Install, Restart now, Update: a checked download restarts into it now (after the questions before quitting); one
    /// coming in the background restarts once it's in, with its progress showing; otherwise the setup program downloads
    /// with progress and then restarts. A Scoop copy hands over to Scoop, and a copy that can't install it opens the
    /// release page.
    pub(crate) fn install(&mut self, cx: &mut Context<Self>) {
        let Some(available) = self.available.clone() else {
            return;
        };
        match self.config.policy {
            Policy::Store | Policy::Off => return,
            Policy::Scoop if self.config.scoop.is_some() => return self.go_ahead(Relaunch::Window, cx),
            Policy::SelfUpdating if available.installer.is_some() => {}
            _ => return cx.open_url(&available.url),
        }
        match self.install {
            Install::Downloading { .. } | Install::Verifying if self.fetch.quiet => {
                self.fetch.restart_when_ready = true;
                self.fetch.quiet = false;
                cx.emit(UpdaterEvent::Downloading {
                    version: available.version,
                    percent: self.install.percent(),
                });
                cx.notify();
            }
            Install::Downloading { .. } | Install::Verifying | Install::Launching => {}
            Install::Ready if self.ready.is_some() => self.go_ahead(Relaunch::Window, cx),
            _ => {
                self.fetch.restart_when_ready = true;
                self.download(false, cx);
            }
        }
    }

    /// Downloads the offered setup program into the updates folder (`<name>.part`, picked up where an earlier try
    /// stopped), checks its signature on a background thread before anything else touches it, and keeps it there
    /// with `ready.json`. `quiet`: Glint started it, so no progress notices.
    fn download(&mut self, quiet: bool, cx: &mut Context<Self>) {
        let Some(available) = self.available.clone() else {
            return;
        };
        let Some(installer) = available.installer.clone() else {
            return;
        };
        let version = available.version.clone();
        self.fetch.quiet = quiet;
        if quiet {
            self.last_quiet_try = Some(self.now());
        }
        self.install = Install::Downloading {
            received: 0,
            total: None,
        };
        self.install_error = None;
        if !quiet {
            cx.emit(UpdaterEvent::Downloading {
                version: version.clone(),
                percent: Some(0),
            });
        }
        cx.notify();

        let key = self.config.public_key.clone();
        let work_dir = self.config.work_dir.clone();
        let name = file_name(&installer.url);
        let target = Arc::new(Mutex::new(Target::new(&work_dir, &name)));
        let from = locked(&target).kept();
        let (progress_in, progress_out) = async_channel::unbounded::<(u64, Option<u64>)>();
        let sink: Sink = {
            let target = target.clone();
            Box::new(move |piece| locked(&target).take(piece, &progress_in))
        };
        let download = core_bridge::call(self.source.download(installer.url.clone(), from, sink));
        cx.spawn(async move |this, cx| {
            while let Ok((received, total)) = progress_out.recv().await {
                if this.update(cx, |this, cx| this.progress(received, total, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let downloaded = download.await;
            let part = locked(&target).finish();
            if let Err(error) = downloaded {
                // What came is kept, to be picked up from there; a file over the size limit isn't.
                if matches!(error, DownloadError::Save(PartError::TooBig))
                    && let Some(part) = &part
                {
                    remove_download(part);
                }
                let _ = this.update(cx, |this, cx| this.failed(InstallError::Download(error), cx));
                return;
            }
            let Some(part) = part else {
                let _ = this.update(cx, |this, cx| this.failed(InstallError::Empty, cx));
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.install = Install::Verifying;
                cx.notify();
            });
            let record = ReadyRecord {
                version: version.clone(),
                file: name,
                url: installer.url.clone(),
                signature: installer.signature.clone(),
            };
            let kept = cx
                .background_spawn(async move {
                    if let Err(refused) = verify_file(&part, &record.signature, &key, &record.version) {
                        remove_download(&part);
                        return Err(InstallError::Refused(refused));
                    }
                    keep_ready(&work_dir, &part, &record).map_err(InstallError::Keep)
                })
                .await;
            let _ = this.update(cx, |this, cx| match kept {
                Ok(path) => this.now_ready(path, version, cx),
                Err(error) => {
                    if matches!(error, InstallError::Refused(_)) {
                        this.refused = Some(version);
                    }
                    this.failed(error, cx);
                }
            });
        })
        .detach();
    }

    /// Download progress, applied while the download is still the thing going on.
    fn progress(&mut self, received: u64, total: Option<u64>, cx: &mut Context<Self>) {
        if !matches!(self.install, Install::Downloading { .. }) {
            return;
        }
        let before = self.install.percent();
        self.install = Install::Downloading { received, total };
        if let (Some(available), false) = (&self.available, self.fetch.quiet) {
            let now = self.install.percent();
            if now != before || total.is_none() {
                cx.emit(UpdaterEvent::Downloading {
                    version: available.version.clone(),
                    percent: now,
                });
            }
        }
        cx.notify();
    }

    /// The download is in and checked: Glint restarts into it if that was asked; after a start in the tray that
    /// nobody has looked at, it installs unseen; otherwise it waits, and says so once.
    fn now_ready(&mut self, path: PathBuf, version: String, cx: &mut Context<Self>) {
        self.ready = Some(path);
        self.install = Install::Ready;
        self.fetch.quiet = false;
        if std::mem::take(&mut self.fetch.restart_when_ready) {
            cx.emit(UpdaterEvent::Ready {
                version,
                waiting: false,
            });
            cx.notify();
            return self.go_ahead(Relaunch::Window, cx);
        }
        cx.notify();
        if self.install_if_untouched(cx) {
            return;
        }
        if self.first_notice(&version, cx) {
            cx.emit(UpdaterEvent::Ready { version, waiting: true });
        }
    }

    /// Installing didn't work. A download Glint started by itself fails quietly: the update is offered as it would
    /// have been (once), and the clock tries the download again. One the person asked for says why.
    fn failed(&mut self, error: InstallError, cx: &mut Context<Self>) {
        let error = Arc::new(error);
        let quiet = std::mem::take(&mut self.fetch.quiet);
        self.install = Install::None;
        self.ready = None;
        self.fetch.restart_when_ready = false;
        self.install_error = Some(error.clone());
        match self.available.clone() {
            Some(available) if quiet => {
                if self.first_notice(&available.version, cx) {
                    cx.emit(UpdaterEvent::Found {
                        version: available.version,
                        offer: self.offer_kind(),
                    });
                }
            }
            available => cx.emit(UpdaterEvent::Failed {
                error,
                url: available.map_or_else(|| RELEASES.to_string(), |a| a.url),
            }),
        }
        cx.notify();
    }

    /// Asks what quitting asks, and on yes starts the setup program (or Scoop). On no it stays [`Install::Ready`]:
    /// Install asks again without downloading again.
    fn go_ahead(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) {
        let me = cx.weak_entity();
        let confirm = self.hooks.confirm_quit.clone();
        // After this update ends: a hook that has nothing to ask calls straight back into the model.
        cx.defer(move |cx| {
            confirm(
                cx,
                Box::new(move |cx| {
                    let _ = me.update(cx, |this, cx| this.launch(relaunch, cx));
                }),
            );
        });
    }

    /// Saves, stops the tools (the setup program replaces rg, fd and the sizing workers' Glint.exe, which it can't
    /// while they run), checks the file once more and runs it, or hands over to Scoop; then quits. Anything that
    /// goes wrong leaves Glint running.
    fn launch(&mut self, relaunch: Relaunch, cx: &mut Context<Self>) {
        type Start = Box<dyn FnOnce(&dyn Launcher) -> Result<(), (InstallError, Option<PathBuf>)> + Send>;
        if self.install == Install::Launching {
            return;
        }
        let Some(available) = self.available.clone() else {
            return;
        };
        let start: Start = match self.config.policy {
            Policy::SelfUpdating => {
                let (Some(path), Some(installer)) = (self.ready.clone(), available.installer.clone()) else {
                    return;
                };
                let (key, version) = (self.config.public_key.clone(), available.version.clone());
                let parameters = installer_parameters(relaunch);
                Box::new(move |launcher| {
                    // Checked again here, because the file has waited in a folder since it was first checked.
                    verify_file(&path, &installer.signature, &key, &version)
                        .map_err(|refused| (InstallError::Refused(refused), Some(path.clone())))?;
                    launcher
                        .launch(&path, &parameters)
                        .map_err(|error| (InstallError::Launch(error), None))
                })
            }
            Policy::Scoop => {
                let Some(job) = self.scoop_job(&available.version, relaunch) else {
                    return;
                };
                let dir = self.config.work_dir.clone();
                Box::new(move |launcher| {
                    scoop::start(&dir, scoop::JOB, &job, launcher).map_err(|error| (InstallError::Helper(error), None))
                })
            }
            _ => return,
        };
        self.install = Install::Launching;
        self.marks.installing = Some(available.version.clone());
        self.save_marks_now();
        cx.emit(UpdaterEvent::Installing {
            version: available.version.clone(),
        });
        cx.notify();
        // Settings, the history and the rest are written now, before anything can end the process.
        persistence::save_now(cx);
        let app = cx.try_global::<core_bridge::Core>().map(|core| core.app.clone());
        let stopping = core_bridge::run(async move {
            use glint_core::host::Manager;
            if let Some(state) = app.as_ref().and_then(Manager::try_state::<glint_core::AppState>) {
                let _ = glint_core::stop_tools(state).await;
            }
        });
        let launcher = self.launcher.clone();
        let quit = self.hooks.quit.clone();
        let work_dir = self.config.work_dir.clone();
        cx.spawn(async move |this, cx| {
            let _ = stopping.await;
            let started = cx.background_spawn(async move { start(&*launcher) }).await;
            match started {
                Ok(()) => {
                    cx.update(|cx| quit(cx));
                }
                Err((error, delete)) => {
                    if let Some(path) = delete {
                        remove_download(&path);
                        forget_ready(&work_dir);
                    }
                    let _ = this.update(cx, |this, cx| this.failed(error, cx));
                }
            }
        })
        .detach();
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
    /// exe. True when it started.
    pub(super) fn install_on_quit(&mut self) -> bool {
        if crate::platform::secondary::is_secondary()
            || !self.auto
            || self.install == Install::Launching
            || self.launcher.session_ending()
            || self.launcher.others_running()
        {
            return false;
        }
        let Some(available) = self.available.clone().filter(|a| self.unattended(&a.version)) else {
            return false;
        };
        self.marks.installing = Some(available.version.clone());
        let started = match self.config.policy {
            Policy::SelfUpdating => {
                let (Some(path), Some(installer)) = (self.ready.clone(), available.installer.clone()) else {
                    return false;
                };
                if self.install != Install::Ready {
                    return false;
                }
                // Checked once more, right here: the app is going.
                match verify_file(&path, &installer.signature, &self.config.public_key, &available.version) {
                    Ok(()) => self
                        .launcher
                        .launch(&path, &installer_parameters(Relaunch::No))
                        .map_err(InstallError::Launch),
                    Err(refused) => {
                        remove_download(&path);
                        forget_ready(&self.config.work_dir);
                        Err(InstallError::Refused(refused))
                    }
                }
            }
            Policy::Scoop => match self.scoop_job(&available.version, Relaunch::No) {
                Some(job) => {
                    scoop::start(&self.config.work_dir, scoop::JOB, &job, &*self.launcher).map_err(InstallError::Helper)
                }
                None => return false,
            },
            _ => return false,
        };
        match started {
            Ok(()) => {
                self.install = Install::Launching;
                self.save_marks_now();
                true
            }
            Err(error) => {
                eprintln!("glint: couldn't install the update on the way out: {error}");
                false
            }
        }
    }

    /// After a start in the tray, while nobody has opened the window: a ready update installs now, silently, and
    /// Glint starts again in the tray (a Scoop copy's goes to Scoop), unless something is going on or another Glint
    /// process runs. Start-up settles first ([`SETTLE`]). True when it is installing, or will be shortly.
    fn install_if_untouched(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.tray.untouched
            || !self.auto
            || self.install == Install::Launching
            || crate::platform::secondary::is_secondary()
        {
            return false;
        }
        let unattended = self.available.as_ref().is_some_and(|a| self.unattended(&a.version));
        let ready = unattended
            && match self.config.policy {
                Policy::SelfUpdating => self.install == Install::Ready && self.ready.is_some(),
                Policy::Scoop => self.available.is_some() && self.config.scoop.is_some(),
                _ => false,
            };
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
                    let _ = this.update(cx, |this, cx| {
                        this.tray.install_later = false;
                        this.install_if_untouched(cx);
                    });
                })
                .detach();
            }
            return true;
        }
        self.launch(Relaunch::Tray, cx);
        true
    }
}

/// Whether version `a` is newer than `b` (both readable).
fn is_newer(a: &str, b: &str) -> bool {
    matches!((parse_version(a), parse_version(b)), (Some(a), Some(b)) if a > b)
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
