//! The engine's side of the app: one [`AppHandle`], which the window makes at start with its hooks: where
//! [`Event`]s go (the window subscribes to them), how to run something on the UI thread, and how to quit.
//! Long jobs report through [`ipc::Channel`]s, callbacks the caller passes in; `State` is what the app
//! registered with `manage`. Window-specific calls go through [`Window`], which the window registers for each
//! of its windows. Everything crosses as Rust values: nothing is encoded on the way.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// The app's identifier, the one it has had since before it was called Glint, so settings, caches and indexes stay
/// where users already have them.
pub const IDENTIFIER: &str = "com.shado.shadui-ripgrep";
/// The Microsoft Store copy's identifier, so its folders stay where the Store copy already has them and are never
/// shared with a copy the setup installed on the same PC.
pub const STORE_IDENTIFIER: &str = "com.shado.glint.store";

mod store_data;

/// The identifier this copy's folders are named after: the Store copy's when it runs from an MSIX package.
/// The first call in a Store copy also fills its folders from the shared ones once (`store_data`), so nothing
/// reads a data folder before it has what the copy had under the shared name.
pub fn identifier() -> &'static str {
    if crate::packaged() {
        static FILLED: std::sync::Once = std::sync::Once::new();
        FILLED.call_once(|| {
            if let (Some(roaming), Some(local)) = (std::env::var_os("APPDATA"), std::env::var_os("LOCALAPPDATA")) {
                store_data::fill(true, std::path::Path::new(&roaming), std::path::Path::new(&local));
            }
        });
        STORE_IDENTIFIER
    } else {
        IDENTIFIER
    }
}

/// What went wrong, as text: the engine's errors are only ever shown or logged.
#[derive(Debug, Clone)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl From<&str> for Error {
    fn from(text: &str) -> Self {
        Self(text.to_string())
    }
}

impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.0
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// What the engine tells the window as it happens, from any thread ([`AppHandle::emit`]). The window gets each,
/// in order, on its own thread.
#[derive(Debug)]
pub enum Event {
    /// A folder on screen changed on disk (`watch.rs`).
    DirChanged(String),
    /// What a search inside files found so far, or how it ended (`search_text`).
    Search(crate::SearchEvent),
    /// The copy queue's jobs as they are now (`queue.rs`).
    CopyQueue(Vec<crate::queue::JobView>),
    /// The Gallery read the dates of more of its pictures (`gallery.rs`).
    GalleryDated,
}

type EventSink = dyn Fn(Event) + Send + Sync;
type MainThread = dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync;

struct Inner {
    events: Box<EventSink>,
    main_thread: Box<MainThread>,
    states: RwLock<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>,
    windows: RwLock<HashMap<String, Window>>,
    exit: Box<dyn Fn(i32) + Send + Sync>,
}

/// The app, as the moved modules see it. Cheap to clone.
#[derive(Clone)]
pub struct AppHandle(Arc<Inner>);

impl AppHandle {
    /// `events` receives every `emit`; `main_thread` runs a closure on the UI thread; `exit` ends the app.
    pub fn new(
        events: impl Fn(Event) + Send + Sync + 'static,
        main_thread: impl Fn(Box<dyn FnOnce() + Send>) + Send + Sync + 'static,
        exit: impl Fn(i32) + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Inner {
            events: Box::new(events),
            main_thread: Box::new(main_thread),
            states: RwLock::default(),
            windows: RwLock::default(),
            exit: Box::new(exit),
        }))
    }

    /// Tells the window `event`. Never waits, from any thread.
    pub fn emit(&self, event: Event) {
        (self.0.events)(event);
    }

    /// Registers the window the UI opened under `label` ("main", "quick"…).
    pub fn register_window(&self, window: Window) {
        if let Ok(mut windows) = self.0.windows.write() {
            windows.insert(window.label.clone(), window);
        }
    }

    pub fn unregister_window(&self, label: &str) {
        if let Ok(mut windows) = self.0.windows.write() {
            windows.remove(label);
        }
    }
}

/// What a module registered with `manage`, borrowed for a call.
pub struct State<'a, T: Send + Sync + 'static>(Arc<T>, std::marker::PhantomData<&'a T>);

impl<T: Send + Sync + 'static> State<'_, T> {
    #[must_use]
    pub fn inner(&self) -> &T {
        &self.0
    }
}

impl<T: Send + Sync + 'static> Deref for State<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Send + Sync + 'static> Clone for State<'_, T> {
    fn clone(&self) -> Self {
        Self(self.0.clone(), std::marker::PhantomData)
    }
}

/// Where the app's folders are on Windows, named for [`identifier`] (`IDENTIFIER`, or the Store copy's), as
/// copies before 0.10 made them.
pub struct PathResolver;

impl PathResolver {
    /// Reads the environment variable `var` as a path.
    ///
    /// # Errors
    ///
    /// When `var` isn't set.
    fn known(var: &str) -> Result<PathBuf> {
        std::env::var_os(var)
            .map(PathBuf::from)
            .ok_or_else(|| Error(format!("{var} isn't set")))
    }
    /// %APPDATA%\com.shado.shadui-ripgrep
    ///
    /// # Errors
    ///
    /// When `APPDATA` isn't set.
    pub fn app_data_dir(&self) -> Result<PathBuf> {
        Ok(Self::known("APPDATA")?.join(identifier()))
    }
    /// %LOCALAPPDATA%\com.shado.shadui-ripgrep
    ///
    /// # Errors
    ///
    /// When `LOCALAPPDATA` isn't set.
    pub fn app_local_data_dir(&self) -> Result<PathBuf> {
        Ok(Self::known("LOCALAPPDATA")?.join(identifier()))
    }
    /// The folder for temporary files.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn temp_dir(&self) -> Result<PathBuf> {
        Ok(std::env::temp_dir())
    }
}

/// The app's name and version.
pub struct PackageInfo {
    pub name: String,
    pub version: String,
}

/// What modules ask of the app handle: its states, windows, folders and name.
pub trait Manager {
    fn app_handle(&self) -> &AppHandle;

    /// Registers `value` for `state::<T>()`; false if one was already there.
    fn manage<T: Send + Sync + 'static>(&self, value: T) -> bool {
        let Ok(mut states) = self.app_handle().0.states.write() else {
            return false;
        };
        if states.contains_key(&TypeId::of::<T>()) {
            return false;
        }
        states.insert(TypeId::of::<T>(), Arc::new(value));
        true
    }

    fn try_state<T: Send + Sync + 'static>(&self) -> Option<State<'_, T>> {
        let states = self.app_handle().0.states.read().ok()?;
        let value = states.get(&TypeId::of::<T>())?.clone();
        value
            .downcast::<T>()
            .ok()
            .map(|value| State(value, std::marker::PhantomData))
    }

    /// The registered `T`. A missing state is a programming error: register every state at start,
    /// as the app does.
    fn state<T: Send + Sync + 'static>(&self) -> State<'_, T> {
        self.try_state::<T>()
            .unwrap_or_else(|| panic!("state {} wasn't registered with manage()", std::any::type_name::<T>()))
    }

    /// The window the UI registered as `label` ("main", "quick"…).
    fn window(&self, label: &str) -> Option<Window> {
        self.app_handle().0.windows.read().ok()?.get(label).cloned()
    }

    fn windows(&self) -> HashMap<String, Window> {
        self.app_handle()
            .0
            .windows
            .read()
            .map(|w| w.clone())
            .unwrap_or_default()
    }

    fn path(&self) -> PathResolver {
        PathResolver
    }

    fn package_info(&self) -> PackageInfo {
        PackageInfo {
            name: "Glint".into(),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    /// Runs `run` on the main thread.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    fn run_on_main_thread(&self, run: impl FnOnce() + Send + 'static) -> Result<()> {
        (self.app_handle().0.main_thread)(Box::new(run));
        Ok(())
    }

    fn exit(&self, code: i32) {
        (self.app_handle().0.exit)(code);
    }
}

impl Manager for AppHandle {
    fn app_handle(&self) -> &AppHandle {
        self
    }
}

// On the handle itself too, so modules call them without importing a trait.
impl AppHandle {
    #[must_use]
    pub fn package_info(&self) -> PackageInfo {
        Manager::package_info(self)
    }

    pub fn exit(&self, code: i32) {
        Manager::exit(self, code);
    }

    /// Runs `run` on the main thread.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn run_on_main_thread(&self, run: impl FnOnce() + Send + 'static) -> Result<()> {
        Manager::run_on_main_thread(self, run)
    }

    #[must_use]
    pub fn path(&self) -> PathResolver {
        PathResolver
    }
}

type WindowCall = dyn Fn() -> bool + Send + Sync;

/// One of the UI's windows, as the modules see it: its label, its HWND (for shell dialogs' owner)
/// and a few things the UI does for it.
#[derive(Clone)]
pub struct Window {
    label: String,
    hwnd: isize,
    app: AppHandle,
    show: Arc<WindowCall>,
    focus: Arc<WindowCall>,
    scale: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl Window {
    /// Made by the UI for each window it opens; `show` and `focus` act for it.
    pub fn new(
        app: AppHandle,
        label: impl Into<String>,
        hwnd: isize,
        show: impl Fn() -> bool + Send + Sync + 'static,
        focus: impl Fn() -> bool + Send + Sync + 'static,
        scale: impl Fn() -> f64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            hwnd,
            app,
            show: Arc::new(show),
            focus: Arc::new(focus),
            scale: Arc::new(scale),
        }
    }

    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The window's HWND (the windows crate's type).
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn hwnd(&self) -> Result<windows::Win32::Foundation::HWND> {
        Ok(windows::Win32::Foundation::HWND(self.hwnd as *mut _))
    }

    /// Shows the window.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn show(&self) -> Result<()> {
        (self.show)();
        Ok(())
    }

    /// Gives the window the focus.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn set_focus(&self) -> Result<()> {
        (self.focus)();
        Ok(())
    }

    /// The window's scale factor.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn scale_factor(&self) -> Result<f64> {
        Ok((self.scale)())
    }

    /// Tells the window `event` (every window hears every event).
    pub fn emit(&self, event: Event) {
        self.app.emit(event);
    }

    #[must_use]
    pub fn app_handle(&self) -> &AppHandle {
        &self.app
    }

    /// Runs `run` on the main thread.
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn run_on_main_thread(&self, run: impl FnOnce() + Send + 'static) -> Result<()> {
        Manager::run_on_main_thread(&self.app, run)
    }
}

impl Manager for Window {
    fn app_handle(&self) -> &AppHandle {
        &self.app
    }
}

/// Windows preview handlers hold the files they show open; before a file is renamed, moved, recycled or replaced, the
/// UI releases them. The UI registers how.
pub mod previews {
    use std::sync::OnceLock;

    type Release = dyn Fn(&[String]) + Send + Sync;
    static RELEASE: OnceLock<Box<Release>> = OnceLock::new();

    /// Set once by the UI at start.
    pub fn set_release_hook(release: impl Fn(&[String]) + Send + Sync + 'static) {
        let _ = RELEASE.set(Box::new(release));
    }

    /// Lets go of `paths` if a preview holds any of them; nothing without a UI.
    pub fn release(paths: &[String]) {
        if let Some(release) = RELEASE.get() {
            release(paths);
        }
    }
}

/// Long jobs' channels.
pub mod ipc {
    use super::Result;
    use std::sync::Arc;

    /// A stream of `T` from a long job to whoever started it (progress, results as they come).
    pub struct Channel<T>(Arc<dyn Fn(T) -> Result<()> + Send + Sync>);

    impl<T> Channel<T> {
        pub fn new(on_message: impl Fn(T) -> Result<()> + Send + Sync + 'static) -> Self {
            Self(Arc::new(on_message))
        }

        /// A channel nobody listens to.
        #[must_use]
        pub fn ignored() -> Self {
            Self::new(|_| Ok(()))
        }

        /// Hands `message` to whoever listens.
        ///
        /// # Errors
        ///
        /// The error the listener gives back.
        pub fn send(&self, message: T) -> Result<()> {
            (self.0)(message)
        }
    }

    impl<T> Clone for Channel<T> {
        fn clone(&self) -> Self {
            Self(self.0.clone())
        }
    }
}

/// The async runtime: one tokio runtime for the core's async work, made on first use.
pub mod async_runtime {
    use std::fmt;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::LazyLock;
    use std::task::{Context, Poll};

    static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("glint-core")
            .enable_all()
            .build()
            .expect("the core's async runtime can't start")
    });

    /// tokio's channels, for the modules that send between tasks.
    pub use tokio::sync::mpsc::{Receiver, Sender, channel};

    /// Every task runs on tokio as one of two types, a boxed future or a boxed closure, and hands its answer
    /// back through a one-shot channel: tokio's task code is then compiled twice, not once for each of the
    /// ~400 call sites' future and closure types (4.7 MB of Glint 0.11's exe was those copies).
    type Job = Pin<Box<dyn Future<Output = ()> + Send>>;
    type BlockingJob = Box<dyn FnOnce() + Send>;

    /// A task's answer, awaited as tokio's `JoinHandle` is. Dropping it lets the task run on unwatched.
    pub struct JoinHandle<T> {
        /// `None` once it has said the task ended without an answer (a one-shot is never polled again).
        answer: Option<tokio::sync::oneshot::Receiver<T>>,
        task: tokio::task::JoinHandle<()>,
    }

    /// Why a task gave no answer: it panicked (tokio's words, with what the panic said) or was stopped.
    #[derive(Debug)]
    pub struct JoinError(String);

    impl fmt::Display for JoinError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl std::error::Error for JoinError {}

    impl<T> JoinHandle<T> {
        #[must_use]
        pub fn is_finished(&self) -> bool {
            self.task.is_finished()
        }
    }

    impl<T> Future for JoinHandle<T> {
        type Output = Result<T, JoinError>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            let this = self.get_mut();
            if let Some(answer) = &mut this.answer {
                match Pin::new(answer).poll(cx) {
                    Poll::Ready(Ok(value)) => return Poll::Ready(Ok(value)),
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Err(_)) => this.answer = None,
                }
            }
            // The answer's sender went unused: the task panicked or was stopped, and its own handle says which.
            match Pin::new(&mut this.task).poll(cx) {
                Poll::Ready(Err(error)) => Poll::Ready(Err(JoinError(error.to_string()))),
                Poll::Ready(Ok(())) => Poll::Ready(Err(JoinError("the task ended without an answer".into()))),
                Poll::Pending => Poll::Pending,
            }
        }
    }

    pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        let (sender, answer) = tokio::sync::oneshot::channel();
        let job: Job = Box::pin(async move {
            let _ = sender.send(future.await);
        });
        JoinHandle {
            answer: Some(answer),
            task: RUNTIME.spawn(job),
        }
    }

    pub fn spawn_blocking<F, R>(run: F) -> JoinHandle<R>
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        let (sender, answer) = tokio::sync::oneshot::channel();
        let job: BlockingJob = Box::new(move || {
            let _ = sender.send(run());
        });
        JoinHandle {
            answer: Some(answer),
            task: RUNTIME.spawn_blocking(job),
        }
    }

    /// Runs a future to its end on the calling thread (never call it from inside the runtime).
    pub fn block_on<F: Future>(future: F) -> F::Output {
        RUNTIME.block_on(future)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn tasks_answer_and_a_panic_comes_back_as_an_error() {
            assert_eq!(block_on(spawn(async { 6 * 7 })).ok(), Some(42));
            assert_eq!(block_on(spawn_blocking(|| "done")).ok(), Some("done"));
            let failed = block_on(spawn(async { panic!("boom") as u8 })).unwrap_err().to_string();
            assert!(failed.contains("panicked"), "{failed}");
            let failed = block_on(spawn_blocking(|| -> u8 { panic!("boom") }))
                .unwrap_err()
                .to_string();
            assert!(failed.contains("panicked"), "{failed}");
        }

        #[test]
        fn a_handle_knows_when_its_task_has_finished() {
            let (go, wait) = std::sync::mpsc::channel::<()>();
            let handle = spawn_blocking(move || wait.recv().is_ok());
            assert!(!handle.is_finished());
            go.send(()).unwrap();
            assert_eq!(block_on(handle).ok(), Some(true));
        }
    }
}
