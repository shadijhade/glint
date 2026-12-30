//! glint-core inside the UI: the one `host::AppHandle`, kept in the [`Core`] global, with its events, its main-thread
//! jobs and its windows.
//!
//! Core's events become GPUI events ([`subscribe`]), its main-thread jobs run from the UI thread's message pump
//! ([`post_to_ui`]), and each GPUI window registers as a `host::Window` ([`register_window`]). Core's `async fn`s run
//! on core's own runtime (`async_runtime::spawn`, or [`call`] for one that can fail) and are awaited from a GPUI task,
//! so the UI thread never waits.

use crate::interface_size;
use crate::unheard::{Unheard, unheard};
use glint_core::cancel::Cancellable;
use glint_core::host::async_runtime::JoinError;
use glint_core::host::{self, AppHandle, Manager as _};
use glint_win::message::{self, AppMessage, Poster, Procedure, Window as MessageWindow};
use glint_win::window::Hwnd;
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, EventEmitter, Global, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Mutex, PoisonError};

/// Message: run the job posted with it.
const JOB: AppMessage = AppMessage::app(1);
/// Message: quit the app, with the code in [`EXIT_CODE`].
const EXIT: AppMessage = AppMessage::app(2);

/// The label glint-core uses for the main window.
pub const MAIN: &str = "main";

/// Where jobs for the UI thread are posted: the message-only window, once [`init`] made it.
static MESSAGE_WINDOW: Mutex<Option<Poster>> = Mutex::new(None);
/// The code `host::AppHandle::exit` asked for; applied by glint-ui's `run` once the app has quit.
static EXIT_CODE: AtomicI32 = AtomicI32::new(0);

thread_local! {
    /// The app, for the message window's procedure to quit it (the procedure has no `cx`). UI thread only.
    static APP: RefCell<Option<AsyncApp>> = const { RefCell::new(None) };
    /// The message-only window made on this thread, kept while the thread lives: the jobs posted to it run only while
    /// it is there.
    static BRIDGE: RefCell<Option<MessageWindow>> = const { RefCell::new(None) };
}

/// The exit code core asked for (0 unless `AppHandle::exit(code)` ran).
pub fn exit_code() -> i32 {
    EXIT_CODE.load(Ordering::Relaxed)
}

/// Everything the UI needs of glint-core, in a GPUI `Global`: `cx.global::<Core>()`.
pub struct Core {
    /// The handle core's functions take (`State`s are registered on it; clone it to move into a job).
    pub app: AppHandle,
    /// Where core's events arrive as GPUI events: `cx.subscribe(&core.events, ...)`.
    pub events: Entity<CoreEvents>,
}

impl Global for Core {}

/// One event core emitted.
pub type CoreEvent = host::Event;

/// The entity core's events are emitted from. It holds nothing: it exists to be subscribed to.
pub struct CoreEvents;

impl EventEmitter<CoreEvent> for CoreEvents {}

/// Start-up step 5: makes the app handle, registers core's states, starts its background housekeeping and begins
/// draining its events.
pub fn init(cx: &mut App) {
    // A secondary window leaves the housekeeping (crash reports, sweeps of old temp folders) to the main one.
    init_with(cx, !crate::platform::secondary::is_secondary());
}

/// [`init`], with the background housekeeping (crash reports, sweeps of old temp folders…) optional, so tests
/// get the bridge without touching the PC.
pub fn init_with(cx: &mut App, housekeeping: bool) {
    let made = ensure_message_window();
    let (events_in, events_out) = async_channel::unbounded::<host::Event>();
    let app = AppHandle::new(
        move |event| {
            // Unbounded, so this never blocks the emitting thread; it only fails once the UI has gone.
            unheard(events_in.try_send(event), Unheard::Left);
        },
        post_to_ui,
        |code| {
            EXIT_CODE.store(code, Ordering::Relaxed);
            match message_window().map(|window| window.post(EXIT, 0, 0)) {
                Some(Ok(())) => {}
                Some(Err(error)) => glint_core::crash::note(format_args!("couldn't quit as core asked: {error}")),
                None => glint_core::crash::note(format_args!("couldn't quit as core asked: no message window")),
            }
        },
    );
    APP.with(|slot| *slot.borrow_mut() = Some(cx.to_async()));

    register_states(&app);
    if housekeeping {
        start_housekeeping(&app);
    }

    let events = cx.new(|_| CoreEvents);
    let sink = events.clone();
    cx.spawn(async move |cx| {
        while let Ok(first) = events_out.recv().await {
            // Everything that arrived while the last batch was handled goes out together.
            let mut batch = vec![first];
            while let Ok(more) = events_out.try_recv() {
                batch.push(more);
            }
            sink.update(cx, |_, cx| {
                for event in batch {
                    cx.emit(event);
                }
            });
        }
    })
    .detach();

    // At quit, the engine finishes its archive work, and a portable copy's temp folder goes, with what it had from File
    // Explorer.
    cx.on_app_quit(|_| async {
        let further = crate::platform::secondary::is_secondary();
        if !further {
            glint_core::verbs::leave();
        }
        glint_core::archive::finish();
        glint_core::portable::clear_temp(further);
    })
    .detach();

    if made.is_none() {
        glint_core::crash::note(format_args!(
            "couldn't create the message window; main-thread jobs from core won't run"
        ));
    }
    cx.set_global(Core { app, events });
}

/// Core's states, registered with `manage`: the work in flight, the thumbnail service and the tool
/// installs. Without them core's `State<T>` lookups would panic.
fn register_states(app: &AppHandle) {
    app.manage(glint_core::AppState::default());
    app.manage(glint_core::thumbs::Thumbs::default());
    app.manage(glint_core::tools::Installs::default());
}

/// What start-up sets up that is not a window: crash reports, the tools folder, secrets' app name, the thumbnail
/// workers and, in the main Glint, the sweeps of what earlier runs left behind.
fn start_housekeeping(app: &AppHandle) {
    // `glint_core::startup::begin` ran already, before GPUI (glint-ui's `run`).
    if let Ok(data) = app.path().app_local_data_dir() {
        glint_core::crash::install(&data);
        glint_core::tools::set_dir(data.join("tools"));
    }
    glint_core::remote::init("Glint");
    app.state::<glint_core::thumbs::Thumbs>().warm_up();
    // A second window starts while others run: its sweep would take the copies that they have just handed to a program.
    if crate::platform::secondary::is_secondary() {
        return;
    }
    // Entries that run an exe that's gone are repaired or removed, and a portable copy's are added (verbs.rs). Release
    // builds only: a build run from a target folder must not rewrite the registry entries of the installed copy.
    if !cfg!(debug_assertions) {
        let handle = app.clone();
        glint_core::named_thread("glint-verbs", move || glint_core::verbs::repair(&handle));
    }
    // What earlier runs extracted from archives goes, except what's still on the clipboard.
    glint_core::named_thread("glint-archive-sweep", || {
        glint_core::archive::sweep();
    });
}

/// The message-only window's procedure: the jobs core posts to the UI thread run here, and [`EXIT`] quits the app.
struct Bridge;

impl Procedure for Bridge {
    fn handle(window: Hwnd, message: AppMessage, wparam: usize, _: isize) -> Option<isize> {
        if message == JOB {
            // A panic must not unwind into Windows, which called this.
            if let Some(job) = message::take_job(window, wparam)
                && std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).is_err()
            {
                glint_core::crash::note(format_args!("a job core posted to the UI thread panicked"));
            }
            Some(0)
        } else if message == EXIT {
            APP.with(|app| {
                if let Some(app) = app.borrow().as_ref() {
                    app.update(|cx| cx.quit());
                }
            });
            Some(0)
        } else {
            None
        }
    }
}

/// Taken while the message window is looked at or replaced: the check "is there one" and the making of one are
/// one step, so two threads starting an app at once (tests do) can't each make one and leave the later one's
/// thread to receive the earlier one's jobs.
static MESSAGE_WINDOW_LOCK: Mutex<()> = Mutex::new(());

/// The message-only window jobs are posted to: the one that is there while its thread lives, else a new one made
/// on the calling (UI) thread. An app starts once, so for the app this makes the window; a test
/// process starts many (each test's own app, on its own thread), and none of them may take the window away from
/// the thread that is pumping it.
pub(crate) fn ensure_message_window() -> Option<Poster> {
    let _turn = MESSAGE_WINDOW_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(current) = message_window().filter(|current| current.window().is_window()) {
        return Some(current);
    }
    make_message_window()
}

/// Gives a test a message window on its own thread, for as long as it keeps what this returns. There is one per
/// process, so the tests that pump it take turns: otherwise one's window replaces the other's and its jobs land on a
/// thread that never pumps them. Every other test leaves a window that is there alone ([`ensure_message_window`]).
#[cfg(test)]
pub(crate) fn take_message_window() -> std::sync::MutexGuard<'static, ()> {
    static TURNS: Mutex<()> = Mutex::new(());
    let turn = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    let _look = MESSAGE_WINDOW_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    assert!(make_message_window().is_some(), "Windows makes the message window");
    turn
}

/// Pumps this thread's messages until `done`, as the app's message loop does. False when that takes too long.
#[cfg(test)]
pub(crate) fn pump_until(done: impl Fn() -> bool) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !done() && std::time::Instant::now() < deadline {
        message::pump();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    done()
}

/// Makes the hidden message-only window on the calling (UI) thread and keeps it, replacing any other. `None`
/// if Windows refuses; jobs are then dropped, each noted in the crash log.
fn make_message_window() -> Option<Poster> {
    let window = MessageWindow::message_only::<Bridge>("GlintCoreBridge", "Glint core bridge").ok()?;
    let poster = window.poster();
    *MESSAGE_WINDOW.lock().unwrap_or_else(PoisonError::into_inner) = Some(poster);
    // One made on this thread before is destroyed here, once nothing posts to it any more.
    let before = BRIDGE.with(|slot| slot.borrow_mut().replace(window));
    drop(before);
    Some(poster)
}

/// Where jobs for the UI thread go, once there is a message window.
fn message_window() -> Option<Poster> {
    *MESSAGE_WINDOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `job` on the UI thread, from its message pump and never inside a GPUI callback. Use it to start
/// anything that pumps messages itself (a shell context menu, drag-out): post a job, and let the job call
/// `TrackPopupMenuEx` or `SHDoDragDrop`. A modal loop inside a GPUI callback would re-enter GPUI while it is borrowed.
/// Callable from any thread.
pub fn post_to_ui(job: impl FnOnce() + Send + 'static) {
    let posted = message_window().map(|window| window.post_job(JOB, Box::new(job)));
    if !matches!(posted, Some(Ok(()))) {
        glint_core::crash::note(format_args!("a job for the UI thread was dropped (no message window)"));
    }
}

/// The Win32 handle of a GPUI window, once it has one.
#[must_use]
pub fn hwnd_of(window: &Window) -> Option<Hwnd> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(Hwnd::from_raw(handle.hwnd.get())),
        _ => None,
    }
}

/// The window shell dialogs take as their owner: the main window, or any other while it isn't there.
pub fn main_window(cx: &App) -> Option<host::Window> {
    main_window_of(&cx.try_global::<Core>()?.app)
}

/// [`main_window`] for code that holds the handle and no `App`.
pub(crate) fn main_window_of(app: &AppHandle) -> Option<host::Window> {
    app.window(MAIN).or_else(|| app.windows().into_values().next())
}

/// Registers `window` with core as `label` ("main", "quick"…), so `window(label)` finds it and
/// shell dialogs can use its HWND as their owner. Pair with [`unregister_window`] when it closes.
pub fn register_window(cx: &App, label: &str, window: &Window) {
    let (Some(window), Some(core)) = (hwnd_of(window), cx.try_global::<Core>()) else {
        return;
    };
    // This runs on whichever thread core calls from, and reading a window's DPI works from any thread.
    core.app
        .register_window(host::Window::new(core.app.clone(), label, window.raw(), move || {
            f64::from(interface_size::scale_at(window.dpi()))
        }));
}

/// Removes the window registered as `label`.
pub fn unregister_window(cx: &App, label: &str) {
    if let Some(core) = cx.try_global::<Core>() {
        core.app.unregister_window(label);
    }
}

/// A core call under way: its answer, or why it failed.
pub type Call<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Runs a core call on core's runtime. A call that panicked fails with its [`JoinError`], as `E`.
pub fn call<T: Send + 'static, E: From<JoinError> + Send + 'static>(
    future: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Call<T, E> {
    let joined = host::async_runtime::spawn(future);
    Box::pin(async move { joined.await? })
}

/// As [`call`], for as long as somebody waits for the answer: a call that is dropped ends where it waits next.
pub fn call_while_wanted<T: Send + 'static, E: From<JoinError> + Send + 'static>(
    future: impl Future<Output = Result<T, E>> + Send + 'static,
) -> Call<T, E> {
    let joined = host::async_runtime::spawn_while_wanted(future);
    Box::pin(async move { joined.await? })
}

/// Why a call into glint-core failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallError {
    /// The work was stopped, newer work replaced it, or Windows' prompt was declined. Nothing is shown.
    Cancelled,
    /// It failed, and this says why.
    Failed(String),
}

impl CallError {
    /// One of core's errors.
    pub fn new<E: Cancellable>(error: impl std::borrow::Borrow<E>) -> Self {
        let error: &E = std::borrow::Borrow::borrow(&error);
        if error.is_cancelled() {
            Self::Cancelled
        } else {
            Self::Failed(error.to_string())
        }
    }
}

/// A call that panicked or was stopped, with the reason as [`CallError::Failed`] says it.
impl From<JoinError> for CallError {
    fn from(error: JoinError) -> Self {
        Self::Failed(error.to_string())
    }
}

/// The [`JoinError`] of a task that panicked with `reason`, for tests' fakes. glint-core makes them no other way.
///
/// # Panics
///
/// When the task doesn't panic, or the thread that waits for it does.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
pub fn panicked(reason: &str) -> JoinError {
    let reason = reason.to_owned();
    // A thread of its own waits, so a caller already on core's runtime doesn't block it.
    let joined: Result<(), JoinError> = std::thread::spawn(move || {
        host::async_runtime::block_on(host::async_runtime::spawn(async move { panic!("{reason}") }))
    })
    .join()
    .expect("the waiting thread doesn't panic");
    joined.expect_err("the task panicked")
}

/// A decoded picture's size in pixels.
#[must_use]
pub fn pixels_of(image: &gpui_kit::RenderImage) -> (u32, u32) {
    let size = image.size(0);
    (
        u32::try_from(size.width.0).unwrap_or(0),
        u32::try_from(size.height.0).unwrap_or(0),
    )
}

/// A channel for core jobs that stream (progress, results as they come): hand the `Channel` to the core
/// function, and read the receiver in a GPUI task that updates the view at most once per frame. The channel never
/// blocks the sending core thread.
#[must_use]
pub fn stream<T: Send + 'static>() -> (host::ipc::Channel<T>, async_channel::Receiver<T>) {
    let (sender, receiver) = async_channel::unbounded();
    let channel = host::ipc::Channel::new(move |message| sender.try_send(message).map_err(|_| host::Error::Gone));
    (channel, receiver)
}

/// One of core's entries as a row: its path (its own, or joined to `folder`), lowercase name and extension made
/// beside it, the directory bit set as Windows sets it on folders, and where it came from (the Recycle Bin's).
#[must_use]
pub fn file_entry(
    entry: glint_core::fsx::Entry,
    folder: impl AsRef<std::path::Path>,
    origin: Option<std::path::PathBuf>,
) -> glint_model::entries::FileEntry {
    use glint_model::entries::{RawEntry, attr, with_details};
    let attrs = entry.attrs | if entry.dir { attr::DIRECTORY } else { 0 };
    with_details(
        RawEntry {
            name: entry.name,
            path: entry.path,
            dir: attrs & attr::DIRECTORY != 0,
            size: entry.size,
            modified: entry.modified,
            attrs,
            origin,
            on_disk: entry.on_disk,
        },
        folder,
    )
}

/// The item at `path` as a row, or `None` when nothing is there. The item itself isn't opened, so one kept online only
/// isn't downloaded. The disk or the share is asked, which isn't work for the UI thread.
#[must_use]
pub fn entry_at(path: &std::path::Path) -> Option<glint_model::entries::FileEntry> {
    let found = glint_core::fsx::stat(path)?;
    let named = glint_core::fsx::Entry {
        name: path.file_name()?.to_owned(),
        path: Some(path.to_path_buf()),
        ..found
    };
    Some(file_entry(named, "", None))
}

/// Pixels core read (straight-alpha BGRA rows, what GPUI draws) as a picture, copied once. `None` when they don't
/// fill the size they say.
#[must_use]
pub fn picture(pixels: &glint_core::thumbs::Pixels) -> Option<std::sync::Arc<gpui_kit::RenderImage>> {
    image::RgbaImage::from_raw(pixels.width, pixels.height, pixels.bgra.clone())
        .map(|buffer| std::sync::Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Lets a view emit a core event to itself in tests and tools: same path as core's own `emit`.
#[cfg(any(test, feature = "test-support"))]
pub fn emit(cx: &App, event: CoreEvent) {
    if let Some(core) = cx.try_global::<Core>() {
        core.app.emit(event);
    }
}

/// Subscribes `view` to core's events: `on_event` runs for each, on the UI thread, in order. Keep the
/// returned subscription in the view (dropping it unsubscribes). Events come far faster than frames, so a handler
/// records what it needs and calls `cx.notify()`, and GPUI redraws once per frame.
pub fn subscribe<V: 'static>(
    cx: &mut Context<V>,
    mut on_event: impl FnMut(&mut V, &CoreEvent, &mut Context<V>) + 'static,
) -> Option<gpui_kit::Subscription> {
    let events = cx.try_global::<Core>()?.events.clone();
    Some(cx.subscribe(&events, move |view, _, event: &CoreEvent, cx| on_event(view, event, cx)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_posted_from_any_thread_run_on_the_ui_thread_from_the_message_pump() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        let _window = take_message_window();
        let ui_thread = std::thread::current().id();
        let ran = Arc::new(AtomicBool::new(false));
        let ran_in_job = ran.clone();
        // From a worker thread, as core's threads post. The job must run on *this* thread, once pumped.
        std::thread::spawn(move || {
            post_to_ui(move || {
                assert_eq!(std::thread::current().id(), ui_thread);
                ran_in_job.store(true, Ordering::SeqCst);
            });
        })
        .join()
        .ok();
        assert!(
            !ran.load(Ordering::SeqCst),
            "a job must wait for the pump, not run inside the poster"
        );
        assert!(pump_until(|| ran.load(Ordering::SeqCst)));
    }

    #[test]
    fn a_panicking_job_does_not_take_the_ui_down() {
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        let _window = take_message_window();
        let after = Arc::new(AtomicBool::new(false));
        let after_in_job = after.clone();
        post_to_ui(|| panic!("a job that fails"));
        post_to_ui(move || after_in_job.store(true, Ordering::SeqCst));
        assert!(
            pump_until(|| after.load(Ordering::SeqCst)),
            "the job after the panicking one still runs"
        );
    }

    #[test]
    fn a_call_runs_off_the_calling_thread_and_answers() {
        let caller = std::thread::current().id();
        let answer: Result<bool, JoinError> =
            host::async_runtime::block_on(call(async move { Ok(std::thread::current().id() != caller) }));
        assert!(matches!(answer, Ok(true)), "{answer:?}");
    }

    #[test]
    fn streams_deliver_in_order_and_fail_once_the_reader_is_gone() {
        let (channel, receiver) = stream::<u32>();
        for n in 0..3 {
            assert!(channel.send(n).is_ok());
        }
        assert_eq!(receiver.try_recv().ok(), Some(0));
        assert_eq!(receiver.try_recv().ok(), Some(1));
        assert_eq!(receiver.try_recv().ok(), Some(2));
        drop(receiver);
        assert!(channel.send(9).is_err());
    }

    #[gpui_kit::test]
    fn core_events_reach_subscribers_as_gpui_events(cx: &mut gpui_kit::TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        let _guard = crate::testing::lock();
        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        cx.update(|cx| {
            crate::testing::init(cx);
            let events = cx.global::<Core>().events.clone();
            let seen = seen.clone();
            cx.subscribe(&events, move |_, event: &CoreEvent, _| {
                seen.borrow_mut().push(match event {
                    CoreEvent::DirChanged(path) => path.clone(),
                    CoreEvent::CopyQueue(jobs) => format!("{} jobs", jobs.len()),
                    _ => "something else".into(),
                });
            })
            .detach();
            // From another thread, as core's watchers emit.
            let app = cx.global::<Core>().app.clone();
            std::thread::spawn(move || {
                app.emit(CoreEvent::DirChanged("C:\\".into()));
                app.emit(CoreEvent::CopyQueue(Vec::new()));
            })
            .join()
            .ok();
        });
        for _ in 0..50 {
            cx.run_until_parked();
            if seen.borrow().len() == 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(*seen.borrow(), vec!["C:\\".to_string(), "0 jobs".to_string()]);
    }

    #[test]
    fn a_core_error_that_means_cancelled_is_cancelled() {
        use glint_core::{archive, fsx, sizes};
        assert_eq!(CallError::new(fsx::Error::Cancelled), CallError::Cancelled);
        assert_eq!(
            CallError::new(sizes::Error::Archive(archive::Failure::Cancelled)),
            CallError::Cancelled
        );
        assert_eq!(
            CallError::new(archive::Error::Fsx(fsx::Error::Cancelled)),
            CallError::Cancelled
        );
    }

    #[test]
    fn a_core_failure_keeps_its_text() {
        use glint_core::{archive, fsx, sizes};
        assert_eq!(
            CallError::new(sizes::Error::NotIndexed),
            CallError::Failed(sizes::Error::NotIndexed.to_string())
        );
        assert_eq!(
            CallError::new(archive::Error::Empty),
            CallError::Failed(archive::Error::Empty.to_string())
        );
        assert_eq!(
            CallError::new(fsx::Error::NoFolder),
            CallError::Failed(fsx::Error::NoFolder.to_string())
        );
    }

    /// What the panic said goes to the crash log; the failure says it in the interface's language.
    #[test]
    fn a_task_that_panicked_is_a_failure_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let joined: Result<u8, JoinError> =
            host::async_runtime::block_on(host::async_runtime::spawn(async { panic!("it broke") }));
        let error = joined.expect_err("the task panicked");
        assert_eq!(error, JoinError::Panicked("it broke".into()));
        let failed = speaking(Language::Pseudo, || CallError::from(error));
        let CallError::Failed(reason) = failed else {
            panic!("a panic is a failure, not {failed:?}");
        };
        assert!(reason.starts_with('[') && reason.ends_with(']'), "{reason}");
        assert!(!reason.contains("it broke"), "{reason}");
    }

    #[test]
    fn a_call_fails_with_its_own_error_or_with_the_join_error_of_a_panic() {
        #[derive(Debug)]
        enum Failure {
            Said,
            Task(JoinError),
        }
        impl From<JoinError> for Failure {
            fn from(error: JoinError) -> Self {
                Self::Task(error)
            }
        }
        let said: Result<u8, Failure> = host::async_runtime::block_on(call(async { Err(Failure::Said) }));
        assert!(matches!(said, Err(Failure::Said)));
        let panicked: Result<u8, Failure> = host::async_runtime::block_on(call(async { panic!("boom") }));
        let Err(Failure::Task(error)) = panicked else {
            panic!("a call that panicked fails with its join error, not {panicked:?}");
        };
        assert_eq!(error, JoinError::Panicked("boom".into()));
        let answered: Result<u8, Failure> = host::async_runtime::block_on(call(async { Ok(7) }));
        assert!(matches!(answered, Ok(7)));
    }
}
