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
        // Process-wide so that the folders are filled once, by whichever call comes first.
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

/// Why the app handle couldn't do what was asked, in words in the interface's language.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Error {
    /// The environment variable a folder of the app's comes from isn't set. Holds the variable's name.
    #[error("{}", crate::said(glint_model::english!("Windows didn't set the {name} environment variable"), &[("name", .0)]))]
    Unset(&'static str),
    /// The folder that the person chose for Glint's data couldn't be found when Glint started. Holds its path.
    #[error("{}", crate::said(glint_model::english!("Glint's data folder isn't there: {folder}"), &[("folder", .0)]))]
    NoDataFolder(String),
    /// Whoever listened on a channel has gone: the window that asked closed, or its search was left.
    #[error("{}", crate::said(glint_model::english!("The window that asked for this has closed"), &[]))]
    Gone,
}

/// A result with this module's [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

/// What the engine tells the window as it happens, from any thread ([`AppHandle::emit`]). The window gets each,
/// in order, on its own thread.
#[derive(Debug)]
pub enum Event {
    /// A folder on screen changed on disk (`watch.rs`).
    DirChanged(String),
    /// A folder on screen may have changed without a word since it was read, so it is to be read again (`watch.rs`).
    /// That doesn't make it one that is changing now.
    DirStale(String),
    /// What a search inside files found so far, or how it ended (`text_search.rs`).
    Search(crate::SearchEvent),
    /// The copy queue's jobs as they are now (`queue.rs`).
    CopyQueue(Vec<crate::queue::JobView>),
    /// What Windows' copy engine is at for longer than a moment, as it is now (`shell/progress.rs`).
    Operations(Vec<crate::shell::progress::Operation>),
    /// What Windows asks before other programs delete files, where Glint's window does instead: all the questions that wait
    /// for an answer now (`operation_window/question.rs`).
    DeleteQuestions(Vec<crate::operation_window::Question>),
    /// The Gallery read the dates of more of its pictures (`gallery.rs`).
    GalleryDated,
    /// A Glint that stood in for another program's file dialog has something to remember (`file_dialog.rs`).
    FileDialog {
        /// The program, as the settings name it.
        program: String,
        /// What it said.
        said: crate::file_dialog::Said,
    },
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

impl fmt::Debug for AppHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppHandle").finish_non_exhaustive()
    }
}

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

    /// Forgets the window registered as `label`. Does nothing when there is none.
    pub fn unregister_window(&self, label: &str) {
        if let Ok(mut windows) = self.0.windows.write() {
            windows.remove(label);
        }
    }
}

/// What a module registered with `manage`, borrowed for a call.
pub struct State<'a, T: Send + Sync + 'static>(Arc<T>, std::marker::PhantomData<&'a T>);

impl<T: Send + Sync + 'static> fmt::Debug for State<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("State").finish_non_exhaustive()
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
/// copies before 0.10 made them. A portable copy has one folder, beside its program, in place of the two
/// ([`crate::portable`]): no file has the same name in both.
#[derive(Debug)]
pub struct PathResolver;

impl PathResolver {
    /// Reads the environment variable `var` as a path.
    ///
    /// # Errors
    ///
    /// When `var` isn't set.
    fn known(var: &'static str) -> Result<PathBuf> {
        std::env::var_os(var).map(PathBuf::from).ok_or(Error::Unset(var))
    }
    /// %APPDATA%\com.shado.shadui-ripgrep, or the folder that a portable copy or the person has for all of Glint's
    /// data. What is new here is named in `data_folder::home`, too.
    ///
    /// # Errors
    ///
    /// When `APPDATA` isn't set, or the person's folder isn't there.
    pub fn app_data_dir(&self) -> Result<PathBuf> {
        Self::one_for_all_or("APPDATA")
    }
    /// %LOCALAPPDATA%\com.shado.shadui-ripgrep, or the folder that a portable copy or the person has for all of Glint's
    /// data.
    ///
    /// # Errors
    ///
    /// When `LOCALAPPDATA` isn't set, or the person's folder isn't there.
    pub fn app_local_data_dir(&self) -> Result<PathBuf> {
        Self::one_for_all_or("LOCALAPPDATA")
    }
    /// The one folder of a portable copy or of the person's choice, or the one named for the app in the folder that
    /// `var` names.
    ///
    /// # Errors
    ///
    /// When `var` is needed and isn't set, or the person's folder isn't there.
    fn one_for_all_or(var: &'static str) -> Result<PathBuf> {
        if let Some(data) = crate::portable::data() {
            return Ok(data.to_path_buf());
        }
        match crate::data_folder::chosen() {
            Some(folder) if crate::data_folder::is_missing() => {
                Err(Error::NoDataFolder(glint_model::paths::into_text(folder)))
            }
            Some(folder) => Ok(folder.to_path_buf()),
            None => Ok(Self::known(var)?.join(identifier())),
        }
    }
    /// %TEMP%\Glint, for what is unpacked, converted or drawn to be looked at. A portable copy's is one of its own, so
    /// that it can go with the copy ([`crate::portable::clear_temp`]), and so that neither Glint clears away what the
    /// other has handed to a program.
    #[must_use]
    pub fn temp_dir(&self) -> PathBuf {
        std::env::temp_dir().join(match crate::portable::name() {
            Some(name) => format!("Glint {name}"),
            None => "Glint".to_owned(),
        })
    }
}

/// The app's name and version.
#[derive(Debug)]
pub struct PackageInfo {
    /// The app's name, "Glint".
    pub name: String,
    /// The app's version, from the crate's `Cargo.toml`.
    pub version: String,
}

/// What modules ask of the app handle: its states, windows, folders and name.
pub trait Manager {
    /// The handle the other methods read from.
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

    /// The registered `T`, or None when none was registered with `manage`.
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

    /// A copy of every registered window, by label.
    fn windows(&self) -> HashMap<String, Window> {
        self.app_handle()
            .0
            .windows
            .read()
            .map(|w| w.clone())
            .unwrap_or_default()
    }

    /// The app's folders.
    fn path(&self) -> PathResolver {
        PathResolver
    }

    /// The app's name and version.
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

    /// Ends the app with exit code `code`, through the hook given to [`AppHandle::new`].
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
    /// The app's name and version.
    #[must_use]
    pub fn package_info(&self) -> PackageInfo {
        Manager::package_info(self)
    }

    /// Ends the app with exit code `code`.
    pub fn exit(&self, code: i32) {
        Manager::exit(self, code);
    }

    /// The app's folders.
    #[must_use]
    pub fn path(&self) -> PathResolver {
        PathResolver
    }
}

/// One of the UI's windows, as the modules see it: its label, its HWND (for shell dialogs' owner) and its scale
/// factor.
#[derive(Clone)]
pub struct Window {
    label: String,
    hwnd: isize,
    app: AppHandle,
    scale: Arc<dyn Fn() -> f64 + Send + Sync>,
}

impl fmt::Debug for Window {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Window")
            .field("label", &self.label)
            .field("hwnd", &self.hwnd)
            .finish_non_exhaustive()
    }
}

impl Window {
    /// Made by the UI for each window it opens; `scale` reads its scale factor.
    pub fn new(
        app: AppHandle,
        label: impl Into<String>,
        hwnd: isize,
        scale: impl Fn() -> f64 + Send + Sync + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            hwnd,
            app,
            scale: Arc::new(scale),
        }
    }

    /// The window's HWND (the windows crate's type).
    ///
    /// # Errors
    ///
    /// Never: it always returns `Ok`.
    pub fn hwnd(&self) -> Result<windows::Win32::Foundation::HWND> {
        Ok(windows::Win32::Foundation::HWND(self.hwnd as *mut _))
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

/// Windows' preview handlers and its PDF reader hold the files they show open; before a file is renamed, moved, recycled
/// or replaced, the UI releases them. The UI registers how.
pub mod previews {
    use std::any::Any;
    use std::sync::{Arc, PoisonError, RwLock};

    type Release = dyn Fn(&[String]) -> Freed + Send + Sync;
    /// How the UI releases the files its previews hold, for each kind of preview that does. Process-wide, as the UI adds
    /// each once and any file operation may need them.
    static RELEASE: RwLock<Vec<Arc<Release>>> = RwLock::new(Vec::new());

    /// Files that the previews keep away from until this is dropped.
    #[derive(Debug, Default)]
    #[must_use = "the previews may open the files again as soon as this is dropped"]
    pub struct Freed {
        until: Vec<Box<dyn Any + Send>>,
    }

    impl Freed {
        /// Files that the previews keep away from until `guard` is dropped, which tells them.
        pub fn until(guard: impl Any + Send) -> Self {
            Self {
                until: vec![Box::new(guard)],
            }
        }
    }

    /// Called once by the UI for each kind of preview that holds files.
    pub fn add_release_hook(release: impl Fn(&[String]) -> Freed + Send + Sync + 'static) {
        let mut hooks = RELEASE.write().unwrap_or_else(PoisonError::into_inner);
        hooks.push(Arc::new(release));
    }

    /// Lets go of the files at `paths`, and of those in folders there, that a preview holds; nothing without a UI. Keep
    /// what it returns until the work on the files is over.
    pub fn release(paths: &[String]) -> Freed {
        // Not locked while they run, as each may wait for a preview.
        let hooks = RELEASE.read().unwrap_or_else(PoisonError::into_inner).clone();
        Freed {
            until: hooks.iter().flat_map(|release| release(paths).until).collect(),
        }
    }
}

/// Long jobs' channels.
pub mod ipc {
    use super::Result;
    use std::sync::Arc;

    /// A stream of `T` from a long job to whoever started it (progress, results as they come).
    pub struct Channel<T>(Arc<dyn Fn(T) -> Result<()> + Send + Sync>);

    impl<T> std::fmt::Debug for Channel<T> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Channel").finish_non_exhaustive()
        }
    }

    impl<T> Channel<T> {
        /// A channel that gives each message to `on_message`, on the thread that sends it.
        pub fn new(on_message: impl Fn(T) -> Result<()> + Send + Sync + 'static) -> Self {
            Self(Arc::new(on_message))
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
    use glint_model::english;
    use std::fmt;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::LazyLock;
    use std::task::{Context, Poll};

    /// The one runtime. Process-wide, as its threads run every task the core starts.
    static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("glint-core")
            .enable_all()
            .build()
            .expect("Windows starts the four threads of the core's runtime")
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

    impl<T> fmt::Debug for JoinHandle<T> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("JoinHandle").finish_non_exhaustive()
        }
    }

    /// Why a task gave no answer, in words in the interface's language. What a panic said is in the crash log,
    /// where the panic hook wrote it.
    #[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
    pub enum JoinError {
        /// The task panicked. Holds what the panic said, empty when it said nothing that is text.
        #[error("{}", crate::said(english!("The operation failed unexpectedly"), &[]))]
        Panicked(String),
        /// The runtime stopped the task before it answered, as it does when Glint quits.
        #[error("{}", crate::said(english!("Stopped before it finished"), &[]))]
        Stopped,
    }

    impl From<tokio::task::JoinError> for JoinError {
        fn from(error: tokio::task::JoinError) -> Self {
            match error.try_into_panic() {
                Ok(panic) => Self::Panicked(said_in_panic(&*panic)),
                Err(_) => Self::Stopped,
            }
        }
    }

    /// The text a panic was given, as `panic!` passes it: a `&str` for a literal, a `String` for a formatted one.
    fn said_in_panic(panic: &(dyn std::any::Any + Send)) -> String {
        panic
            .downcast_ref::<&str>()
            .map(|said| (*said).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_default()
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
                Poll::Ready(Err(error)) => Poll::Ready(Err(error.into())),
                Poll::Ready(Ok(())) => Poll::Ready(Err(JoinError::Stopped)),
                Poll::Pending => Poll::Pending,
            }
        }
    }

    /// Runs `round` every `every` from now on, for as long as it says there is more to do. What is read and kept in
    /// memory rests by it: each round lets go of what nothing asked for since the round before.
    pub(crate) fn rounds(every: std::time::Duration, mut round: impl FnMut() -> bool + Send + 'static) {
        spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if !round() {
                    break;
                }
            }
        });
    }

    /// Runs `future` on the engine's runtime. The handle gives its output, or a [`JoinError`] when the task panicked.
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

    /// The answer of a task that is of no use without one: with this, it ends where it waits next.
    #[derive(Debug)]
    pub struct Wanted<T>(JoinHandle<T>);

    impl<T> Wanted<T> {
        /// Whether the task has ended, whoever has heard its answer.
        #[must_use]
        pub fn is_over(&self) -> bool {
            self.0.task.is_finished()
        }
    }

    impl<T> Future for Wanted<T> {
        type Output = Result<T, JoinError>;

        fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
            Pin::new(&mut self.get_mut().0).poll(cx)
        }
    }

    impl<T> Drop for Wanted<T> {
        fn drop(&mut self) {
            self.0.task.abort();
        }
    }

    /// As [`spawn`], for as long as somebody waits for the answer.
    pub fn spawn_while_wanted<F>(future: F) -> Wanted<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        Wanted(spawn(future))
    }

    /// Runs `run` on a thread of the engine's runtime that may block. The handle gives its output, or a [`JoinError`]
    /// when `run` panicked.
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
            let failed = block_on(spawn(async { panic!("boom") })).unwrap_err();
            assert_eq!(failed, JoinError::Panicked("boom".into()));
            let reason = 7;
            let failed = block_on(spawn_blocking(move || -> u8 { panic!("boom {reason}") })).unwrap_err();
            assert_eq!(failed, JoinError::Panicked("boom 7".into()));
        }

        #[test]
        fn a_task_that_nobody_waits_for_ends_where_it_waits() {
            assert_eq!(block_on(spawn_while_wanted(async { 6 * 7 })).ok(), Some(42));
            let (holds, held) = tokio::sync::oneshot::channel::<()>();
            let waits = spawn_while_wanted(async move {
                let _holds = holds;
                std::future::pending::<()>().await;
            });
            drop(waits);
            assert!(block_on(held).is_err(), "what the task held is dropped with it");
        }

        /// tokio's words for a panic ("task 12 panicked with message …") are not shown: the interface's are.
        #[test]
        fn a_task_that_gave_no_answer_says_so_in_the_interfaces_language() {
            use glint_model::i18n::{Language, speaking};
            let panicked = block_on(spawn(async { panic!("boom") })).unwrap_err();
            for error in [panicked, JoinError::Stopped] {
                let said = speaking(Language::Pseudo, || error.to_string());
                assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
                assert!(!said.contains("boom"), "{said}");
            }
            assert_eq!(
                speaking(Language::En, || JoinError::Panicked("boom".into()).to_string()),
                "The operation failed unexpectedly"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listener that left and a folder Windows didn't give are said in the interface's language.
    #[test]
    fn why_the_app_handle_refused_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        for error in [Error::Gone, Error::Unset("APPDATA")] {
            let said = speaking(Language::Pseudo, || error.to_string());
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        }
        assert_eq!(
            speaking(Language::En, || Error::Unset("APPDATA").to_string()),
            "Windows didn't set the APPDATA environment variable"
        );
        let sent = ipc::Channel::new(|_: u8| Err(Error::Gone)).send(1);
        assert_eq!(sent, Err(Error::Gone));
    }
}
