#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
use super::*;
use crate::testing;
use crate::updater::feed::InstallerRef;
use crate::updater::model::{InstallError, UpdaterEvent};
use crate::updater::source::{DownloadError, FetchError, Fut, Piece, Sink};
use glint_core::fsx::{Unreported, unreported};
use reqwest::StatusCode;
use semver::Version;
use std::ops::Deref;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

// Fixtures made with a throwaway key (node's crypto, minisign's format): PUBKEY is its public key; the
// signatures are of INSTALLER below, in the forms the tests need. Nothing here is Glint's real key.
pub(super) const PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDQ4MjMyODlEM0U0QzcxQTMKUldSSUl5aWRQa3h4bytUbHpJb1FOZlBkSkZDMjg5ZDM5RmpzYlk1amJwWVZHQ1UyUnByeUhrbm4K";
pub(super) const OTHER_PUBKEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEVFNTEwNEMxQjE0OUFGMEEKUldUdVVRVEJzVW12Q2doY2V1RjNxSkR0bk4ybDdQY3pIcWF3MENqTjdEckd2WWtKVnZQWnh0eDEK";
pub(crate) const SIG_GOOD: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRlc3Qgc2VjcmV0IGtleQpSVVJJSXlpZFBreHhvMTNvL1k3dEIxQWEzd0JXLzR3Sk1aeFB3eEE0bUs5QmlLVmRqR2t5a3FLci9BMCt6YlhCUU5pN3p6cjI1MDdEWm9rNUd4VW9XN1E1ZVMwTXp4dFhSd1U9CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjEJZmlsZTpHbGludF8wLjk5LjBfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOTkuMApDNzU5ZW0waXdPN1hNa1Q2WUQ1TDNPeWlKZmlpNWJCM2ZtSDNmbWQ5MXlHc1lDcUpQaU95dFdwZVpZSDVDZXZhUWZTcGhBT0NFZGdhaDVPRGF0eVlBdz09Cg==";
pub(super) const SIG_NO_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRlc3Qgc2VjcmV0IGtleQpSVVJJSXlpZFBreHhvMTNvL1k3dEIxQWEzd0JXLzR3Sk1aeFB3eEE0bUs5QmlLVmRqR2t5a3FLci9BMCt6YlhCUU5pN3p6cjI1MDdEWm9rNUd4VW9XN1E1ZVMwTXp4dFhSd1U9CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjEJZmlsZTpHbGludF8wLjk5LjBfeDY0LXNldHVwLmV4ZQpxMWFFZVB3UUYyKzBFMVZHL1BzMzhXcnpyUXgvaGhNNGc0MStMNWIvZmNJN00zNE1STWdFUWJXUUROK3FNNkZpTWRGZmV0UHJWL3RTNU4wVlBJZytDUT09Cg==";
pub(super) const SIG_OLD_VERSION: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRlc3Qgc2VjcmV0IGtleQpSVVJJSXlpZFBreHhvMTNvL1k3dEIxQWEzd0JXLzR3Sk1aeFB3eEE0bUs5QmlLVmRqR2t5a3FLci9BMCt6YlhCUU5pN3p6cjI1MDdEWm9rNUd4VW9XN1E1ZVMwTXp4dFhSd1U9CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjEJZmlsZTpHbGludF8wLjk4LjBfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOTguMApOWGY1clpxTEZlM1ZJTlAzaFp2ODNCN0Y5VXI1b01JUHZoa2VkZ2c4QnlYN2pzb3A0RGVPaDBMOVpaalp4WVpBeXBqMnMxY3gxWVRzc3VmbVpnUUdBUT09Cg==";
pub(super) const SIG_LEGACY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRlc3Qgc2VjcmV0IGtleQpSV1JJSXlpZFBreHhvemQ4ZVllYXh4WGUzKzgvdDNON29rWWMxSWJYVzFkdksvV1JvRjZsWDJlT0ZaM0tRRWMyUk5NeGwzOWp1WkJGMG5KR09zamZnSUczR24vOVRNQm94d289CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjEJZmlsZTpHbGludF8wLjk5LjBfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOTkuMApXNVl2bmxMSmFZZVhGWmJYdHNUTmtZTmxmTmpVSExjcmFnR0l2TnAzWm5CY281SW5SQ0FrQjJXTU1mL01FMmhiazRKUmlaS3Y3R1hnTWtMV0U5WnZEUT09Cg==";
pub(super) const SIG_OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRlc3Qgc2VjcmV0IGtleQpSVVR1VVFUQnNVbXZDbkFndUwrZ0tmNG5zTHBDNWRsc0pQUFovM0dyVkdkSTNXY3RsRXlZTW9nY3dkaTNNTkxvSWpXbml0QzB4dmx5enNPNG45V0M5ZTRIV2cwSFg4U1BLQWM9CnRydXN0ZWQgY29tbWVudDogdGltZXN0YW1wOjEJZmlsZTpHbGludF8wLjk5LjBfeDY0LXNldHVwLmV4ZQl2ZXJzaW9uOjAuOTkuMApYMEJyNE5MQWFFNlRYOFdCWHJUdHFyNm5lblFwZ1NzdGlpdGdUeDQvalJNdkx5ZUM1SDlZYnhHY0E4T3VQSmM0bWc4T0dxb2owQmkwWjV4RTUvU0tDUT09Cg==";

pub(super) const INSTALLER: &[u8] = b"MZ pretend installer for Glint 0.99.0";

pub(super) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs a future that is ready at once (the fakes' are) without a runtime.
pub(super) fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    for _ in 0..1000 {
        if let std::task::Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
    }
    panic!("the fake never answered");
}

pub(super) fn manifest_for(version: &str, signature: &str) -> String {
    format!(
        r#"{{"version":"{version}","notes":"{RELEASES}/tag/v{version}","pub_date":"2026-11-10T00:00:00Z",
            "platforms":{{"windows-x86_64":{{"signature":"{signature}","url":"{RELEASES}/download/v{version}/Glint_{version}_x64-setup.exe"}}}}}}"#
    )
}

/// What a check finds in [`manifest_for`]'s feed, for the setup program's copy.
pub(super) fn offered(version: &str, signature: &str) -> Available {
    Available {
        version: version.to_string(),
        url: Available::release_page(version),
        notes: None,
        installer: Some(InstallerRef {
            url: format!("{RELEASES}/download/v{version}/Glint_{version}_x64-setup.exe"),
            signature: signature.to_string(),
        }),
    }
}

/// How a fake request fails.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Failure {
    /// The request reaches no server, as offline ([`offline_error`]).
    Offline,
    /// The server answers with this status.
    Status(StatusCode),
}

impl Failure {
    /// The error a request fails with; `what` names the request, as [`FetchError::Status`] does.
    async fn error(self, what: &'static str) -> FetchError {
        match self {
            Failure::Offline => FetchError::Http(offline_error().await),
            Failure::Status(status) => FetchError::Status { what, status },
        }
    }
}

/// A real request error, as a PC without a network gets one. Nothing can listen on port 0, so the connection fails
/// at once without leaving the PC. It needs glint-core's runtime.
pub(super) async fn offline_error() -> reqwest::Error {
    glint_core::tools::install_tls_provider();
    let client = reqwest::Client::builder().no_proxy().build().expect("a client");
    client
        .get("http://127.0.0.1:0/")
        .send()
        .await
        .expect_err("nothing answers on port 0")
}

/// A source with canned answers that remembers what it was asked.
pub(crate) struct Fake {
    pub(super) manifest: Mutex<Result<Option<String>, Failure>>,
    pub(super) github: Mutex<Result<String, Failure>>,
    pub(super) payload: Mutex<Vec<u8>>,
    pub(super) download_error: Mutex<Option<Failure>>,
    /// Whether a download asked to start part way takes up from there (a server that knows ranges).
    pub(super) ranges: Mutex<bool>,
    /// Whether a download asked to start part way is answered with another part of the file (a proxy that gets
    /// ranges wrong).
    pub(super) wrong_part: Mutex<bool>,
    pub(super) metered: Mutex<bool>,
    asked: Mutex<Vec<String>>,
    /// Where each download was asked to start.
    pub(super) froms: Mutex<Vec<u64>>,
    /// Holds each download after its first bytes until the test lets it go ([`Fake::hold`]).
    held: Mutex<Option<async_channel::Receiver<()>>>,
    /// How many downloads have ended, however they ended.
    finished: Arc<AtomicUsize>,
}

impl Fake {
    pub(super) fn new() -> Arc<Fake> {
        Arc::new(Fake {
            manifest: Mutex::new(Ok(None)),
            github: Mutex::new(Err(Failure::Status(StatusCode::INTERNAL_SERVER_ERROR))),
            payload: Mutex::new(INSTALLER.to_vec()),
            download_error: Mutex::new(None),
            ranges: Mutex::new(true),
            wrong_part: Mutex::new(false),
            metered: Mutex::new(false),
            asked: Mutex::new(Vec::new()),
            froms: Mutex::new(Vec::new()),
            held: Mutex::new(None),
            finished: Arc::new(AtomicUsize::new(0)),
        })
    }

    pub(crate) fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }

    pub(super) fn downloads(&self) -> usize {
        self.asked().iter().filter(|a| a.starts_with("download")).count()
    }

    pub(super) fn finished(&self) -> usize {
        self.finished.load(AtomicOrdering::SeqCst)
    }

    /// Both the feed and GitHub fail as `failure` says.
    pub(crate) fn fail(&self, failure: Failure) {
        *lock(&self.manifest) = Err(failure);
        *lock(&self.github) = Err(failure);
    }

    pub(crate) fn serve(&self, version: &str, signature: &str) {
        *lock(&self.manifest) = Ok(Some(manifest_for(version, signature)));
    }

    /// Holds each download from now on after its first bytes, so that something can happen while it comes in, until
    /// what this gives is dropped.
    pub(super) fn hold(&self) -> async_channel::Sender<()> {
        let (release, held) = async_channel::bounded(1);
        *lock(&self.held) = Some(held);
        release
    }
}

impl Source for Fake {
    fn manifest(&self) -> Fut<Option<String>, FetchError> {
        lock(&self.asked).push("manifest".into());
        let answer = lock(&self.manifest).clone();
        Box::pin(async move {
            match answer {
                Ok(text) => Ok(text),
                Err(failure) => Err(failure.error("GitHub").await),
            }
        })
    }

    fn latest_release(&self) -> Fut<String, FetchError> {
        lock(&self.asked).push("github".into());
        let answer = lock(&self.github).clone();
        Box::pin(async move {
            match answer {
                Ok(text) => Ok(text),
                Err(failure) => Err(failure.error("GitHub").await),
            }
        })
    }

    fn download(&self, url: String, from: u64, mut sink: Sink) -> Fut<(), DownloadError> {
        lock(&self.asked).push(format!("download {url}"));
        lock(&self.froms).push(from);
        let payload = lock(&self.payload).clone();
        let failure = *lock(&self.download_error);
        let resume = glint_model::num::usize_from_u64(from);
        let start = if *lock(&self.ranges) && resume < payload.len() {
            resume
        } else {
            0
        };
        let finished = self.finished.clone();
        let wrong_part = from > 0 && *lock(&self.wrong_part);
        let held = lock(&self.held).clone();
        Box::pin(async move {
            let streamed = async {
                if wrong_part {
                    return Err(DownloadError::WrongPart);
                }
                sink(Piece::Start {
                    from: start as u64,
                    total: Some(payload.len() as u64),
                })?;
                // Four pieces, so progress has steps (and a download that breaks off has kept three of them).
                let rest = &payload[start..];
                let size = rest.len().div_ceil(4).max(1);
                for (i, piece) in rest.chunks(size).enumerate() {
                    if i == 3
                        && let Some(failure) = failure
                    {
                        return Err(failure.error("The download").await.into());
                    }
                    sink(Piece::Bytes(piece))?;
                    if i == 0
                        && let Some(held) = &held
                    {
                        // Goes on once the test drops the sender, which closes the channel.
                        while held.recv().await.is_ok() {}
                    }
                }
                Ok(())
            }
            .await;
            finished.fetch_add(1, AtomicOrdering::SeqCst);
            streamed
        })
    }

    fn metered(&self) -> bool {
        *lock(&self.metered)
    }
}

/// What the updater asked of Windows, recorded instead of done.
#[derive(Default)]
pub(super) struct Recorded {
    runs: Mutex<Vec<(PathBuf, String)>>,
    pub(super) spawned: Mutex<Vec<(PathBuf, Vec<String>, PathBuf)>>,
    pub(super) fail: Mutex<Option<LaunchError>>,
    pub(super) others: Mutex<bool>,
    pub(super) ending: Mutex<bool>,
}

impl Launcher for Recorded {
    fn launch(&self, installer: &Path, parameters: &[u16]) -> Result<(), LaunchError> {
        if let Some(error) = *lock(&self.fail) {
            return Err(error);
        }
        lock(&self.runs).push((installer.to_path_buf(), String::from_utf16_lossy(parameters)));
        Ok(())
    }

    fn spawn_hidden(&self, program: &Path, args: &[OsString], dir: &Path) -> io::Result<()> {
        let args = args.iter().map(|arg| arg.to_string_lossy().into_owned()).collect();
        lock(&self.spawned).push((program.to_path_buf(), args, dir.to_path_buf()));
        Ok(())
    }

    fn others_running(&self) -> bool {
        *lock(&self.others)
    }

    fn session_ending(&self) -> bool {
        *lock(&self.ending)
    }
}

/// The tests' wall clock (seconds since 1970), turned by hand. The tests that use it hold `testing::lock()`.
pub(super) static CLOCK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_800_000_000);

fn clock() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(CLOCK.load(AtomicOrdering::SeqCst))
}

pub(super) fn turn_clock(by: Duration) {
    CLOCK.fetch_add(by.as_secs(), AtomicOrdering::SeqCst);
}

/// A fresh folder for a test, removed with what's in it when it's dropped, so also when the test fails.
pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Scratch {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "glint-updater-test-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, AtomicOrdering::SeqCst)
        ));
        // Left by an earlier test process that had the same id.
        if dir.exists() {
            std::fs::remove_dir_all(&dir).expect("an old folder of the same name to go");
        }
        std::fs::create_dir_all(&dir).expect("a temporary folder for the test");
        Scratch(dir)
    }
}

impl Deref for Scratch {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        unreported(std::fs::remove_dir_all(&self.0), Unreported::Scratch);
    }
}

pub(super) fn version(text: &str) -> Version {
    parse_version(text).expect("a version")
}

/// What a question before quitting goes on with on yes.
type OnYes = Box<dyn FnOnce(&mut App)>;

/// A model over fakes, with what it was asked kept for the tests to read.
pub(crate) struct Rig {
    pub(crate) fake: Arc<Fake>,
    pub(super) recorded: Arc<Recorded>,
    pub(super) asked: Rc<std::cell::RefCell<usize>>,
    pub(crate) quit: Rc<std::cell::RefCell<usize>>,
    pub(super) say_yes: Rc<std::cell::Cell<bool>>,
    /// While set, the questions before quitting wait for [`answer`] instead of `say_yes`.
    pub(super) answer_later: Rc<std::cell::Cell<bool>>,
    questions: Rc<std::cell::RefCell<Vec<OnYes>>>,
    pub(super) busy: Rc<std::cell::Cell<bool>>,
    pub(crate) updater: Entity<Updater>,
    pub(super) events: Rc<std::cell::RefCell<Vec<UpdaterEvent>>>,
    /// The rig's folder, which goes with the last rig that uses it.
    pub(super) dir: Rc<Scratch>,
}

/// How a rig's copy is set up.
#[derive(Clone)]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub(super) struct Setup {
    pub(super) policy: Policy,
    pub(super) current: String,
    pub(super) returning: bool,
    pub(super) in_tray: bool,
    pub(super) auto: bool,
    pub(super) scoop: Option<scoop::Copy>,
    pub(super) sibling: Option<scoop::Copy>,
    pub(super) portable: Option<PathBuf>,
    pub(super) waits_for_restart: bool,
    /// The folder to use (another rig's, to start again over what it left); a fresh one when none.
    pub(super) dir: Option<Rc<Scratch>>,
}

impl Setup {
    pub(super) fn new(policy: Policy, current: &str) -> Setup {
        Setup {
            policy,
            current: current.to_string(),
            returning: false,
            in_tray: false,
            auto: false,
            scoop: None,
            sibling: None,
            portable: None,
            waits_for_restart: false,
            dir: None,
        }
    }

    pub(super) fn auto(mut self) -> Setup {
        self.auto = true;
        self
    }
}

pub(super) fn rig(cx: &mut TestAppContext, policy: Policy, current: &str, returning: bool) -> Rig {
    rig_with(
        cx,
        Setup {
            returning,
            ..Setup::new(policy, current)
        },
    )
}

pub(super) fn rig_with(cx: &mut TestAppContext, setup: Setup) -> Rig {
    cx.executor().allow_parking();
    cx.update(testing::init);
    cx.update(|cx| build_rig_with(cx, setup))
}

/// The model of [`rig`] in an app that is already set up.
pub(crate) fn build_rig(cx: &mut App, policy: Policy, current: &str, returning: bool) -> Rig {
    build_rig_with(
        cx,
        Setup {
            returning,
            ..Setup::new(policy, current)
        },
    )
}

/// A rig whose updates install by themselves; a Scoop copy for [`Policy::Scoop`] (for Settings' tests).
pub(crate) fn build_auto_rig(cx: &mut App, policy: Policy, current: &str) -> Rig {
    let dir = Rc::new(Scratch::new("auto"));
    let scoop = (policy == Policy::Scoop).then(|| scoop_copy(&dir, current));
    build_rig_with(
        cx,
        Setup {
            scoop,
            dir: Some(dir),
            ..Setup::new(policy, current).auto()
        },
    )
}

/// A rig as [`build_auto_rig`]'s, of a copy whose updates wait for Restart now all the same.
pub(crate) fn build_waiting_rig(cx: &mut App, current: &str) -> Rig {
    build_rig_with(
        cx,
        Setup {
            waits_for_restart: true,
            ..Setup::new(Policy::SelfUpdating, current).auto()
        },
    )
}

pub(super) fn build_rig_with(cx: &mut App, setup: Setup) -> Rig {
    let fake = Fake::new();
    let recorded = Arc::new(Recorded::default());
    let asked = Rc::new(std::cell::RefCell::new(0));
    let quit = Rc::new(std::cell::RefCell::new(0));
    let say_yes = Rc::new(std::cell::Cell::new(true));
    let answer_later = Rc::new(std::cell::Cell::new(false));
    let questions = Rc::new(std::cell::RefCell::new(Vec::new()));
    let busy = Rc::new(std::cell::Cell::new(false));
    let dir = setup.dir.clone().unwrap_or_else(|| Rc::new(Scratch::new("model")));
    let hooks = Hooks {
        confirm_quit: {
            let (asked, say_yes) = (asked.clone(), say_yes.clone());
            let (answer_later, questions) = (answer_later.clone(), questions.clone());
            Rc::new(move |cx, go| {
                *asked.borrow_mut() += 1;
                if answer_later.get() {
                    questions.borrow_mut().push(go);
                } else if say_yes.get() {
                    go(cx);
                }
            })
        },
        quit: {
            let quit = quit.clone();
            Rc::new(move |_| *quit.borrow_mut() += 1)
        },
        busy: {
            let busy = busy.clone();
            Rc::new(move |_| busy.get())
        },
    };
    let config = Config {
        current: setup.current.clone(),
        policy: setup.policy,
        work_dir: dir.join("work"),
        legacy_dir: None,
        marks: Some(dir.join("updater.json")),
        returning: setup.returning,
        started_in_tray: setup.in_tray,
        public_key: PUBKEY.to_string(),
        scoop: setup.scoop,
        sibling: setup.sibling,
        portable: setup.portable,
        waits_for_restart: setup.waits_for_restart,
        pid: 4242,
        clock,
    };
    let events = Rc::new(std::cell::RefCell::new(Vec::new()));
    let updater = {
        let source: Arc<dyn Source> = fake.clone();
        let launcher: Arc<dyn Launcher> = recorded.clone();
        let events = events.clone();
        let updater = cx.new(|_| {
            let mut updater = Updater::new(source, launcher, hooks, config);
            updater.auto = setup.auto;
            updater
        });
        cx.subscribe(&updater, move |_, event: &UpdaterEvent, _| {
            events.borrow_mut().push(event.clone());
        })
        .detach();
        updater
    };
    Rig {
        fake,
        recorded,
        asked,
        quit,
        say_yes,
        answer_later,
        questions,
        busy,
        updater,
        events,
        dir,
    }
}

/// Answers the questions before quitting that wait ([`Rig::answer_later`]): yes goes on with what each was asked for,
/// and no drops it, as startup.rs's dialog does.
pub(super) fn answer(cx: &mut TestAppContext, rig: &Rig, yes: bool) {
    let questions = std::mem::take(&mut *rig.questions.borrow_mut());
    if yes {
        cx.update(|cx| questions.into_iter().for_each(|go| go(cx)));
    }
}

/// Runs the executor until `done`, as the headless windows' tests do for core's work.
#[track_caller]
pub(super) fn settle(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the updater never reached the state the test waits for");
}

/// Lets whatever is in flight finish, for tests that check that nothing happened.
pub(super) fn idle(cx: &mut TestAppContext) {
    for _ in 0..20 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn read<T>(cx: &mut TestAppContext, rig: &Rig, f: impl FnOnce(&Updater) -> T) -> T {
    cx.update(|cx| f(rig.updater.read(cx)))
}

pub(super) fn check(cx: &mut TestAppContext, rig: &Rig, manual: bool) {
    cx.update(|cx| rig.updater.update(cx, |u, cx| u.check(manual, cx)));
    settle(cx, |cx| read(cx, rig, |u| !matches!(u.status(), Status::Checking)));
}

pub(super) fn install(cx: &mut TestAppContext, rig: &Rig) {
    cx.update(|cx| rig.updater.update(cx, Updater::install));
}

pub(super) fn start(cx: &mut TestAppContext, rig: &Rig) {
    cx.update(|cx| rig.updater.update(cx, Updater::start));
}

/// Runs the executor until the download has its first bytes in.
pub(super) fn first_bytes(cx: &mut TestAppContext, rig: &Rig) {
    settle(cx, |cx| {
        read(
            cx,
            rig,
            |u| matches!(u.install_state(), Install::Downloading { received, .. } if received > 0),
        )
    });
}

pub(super) fn tick(cx: &mut TestAppContext, rig: &Rig) {
    cx.update(|cx| rig.updater.update(cx, Updater::tick));
    settle(cx, |cx| {
        read(cx, rig, |u| {
            !matches!(u.status(), Status::Checking)
                && !matches!(u.install_state(), Install::Downloading { .. } | Install::Verifying)
        })
    });
}

/// Glint quits ([`Updater::install_on_quit`]): whether a checked update started.
///
/// # Errors
///
/// Why a checked update didn't start.
pub(super) fn quitting(cx: &mut TestAppContext, rig: &Rig) -> Result<bool, InstallError> {
    cx.update(|cx| rig.updater.update(cx, |u, _| u.install_on_quit()))
}

pub(super) fn runs(rig: &Rig) -> Vec<(PathBuf, String)> {
    lock(&rig.recorded.runs).clone()
}

pub(super) fn manifests(rig: &Rig) -> usize {
    rig.fake.asked().iter().filter(|a| *a == "manifest").count()
}

pub(super) fn scoop_copy(dir: &Path, version: &str) -> scoop::Copy {
    scoop::Copy {
        name: "glint".into(),
        root: dir.join("scoop"),
        version: Some(version.into()),
        bucket: Some("shadijhade".into()),
        exe: "Glint.exe".into(),
    }
}
