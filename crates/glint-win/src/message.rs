//! Messages: hidden windows of this process's own, which get the messages an app defines and the bytes other programs
//! copy to them, posting messages and jobs to such windows and sending to them, posting Enter to any window, a
//! thread's timers, and handling a thread's messages or waiting for one.

use crate::error::{CallError, Named};
use crate::window::{Hwnd, register_class};
use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowExW, GetMessageW, HWND_MESSAGE,
    KillTimer, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage, RegisterWindowMessageW, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, SendMessageW, SetTimer, TranslateMessage, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLOSE,
    WM_COPYDATA, WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_KEYUP, WM_TIMER, WS_POPUP,
};
use windows::core::HSTRING;

/// The last message number a program may use. Windows keeps the numbers above it.
const LAST_MESSAGE: u32 = 0xFFFF;

/// A message an app defines: one in `WM_APP`'s range, or one registered by name. Windows gives these no meaning of
/// its own, which is why a [`Procedure`] may answer them as it likes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AppMessage(u32);

impl AppMessage {
    /// Message `WM_APP + offset`.
    ///
    /// # Panics
    ///
    /// When `offset` is past the end of the range, 0x3FFF. In a constant, that stops the build instead.
    #[must_use]
    pub const fn app(offset: u16) -> Self {
        assert!(offset <= 0x3FFF, "WM_APP's range ends at 0xBFFF");
        Self(WM_APP + offset as u32)
    }

    /// The message registered as `name`. Every program that registers the same name gets the same message, as with
    /// Explorer's `TaskbarCreated`.
    ///
    /// # Errors
    ///
    /// When Windows won't register it.
    pub fn registered(name: &str) -> Result<Self, CallError> {
        // SAFETY: the name lives until the call returns.
        match unsafe { RegisterWindowMessageW(&HSTRING::from(name)) } {
            0 => Err(CallError::last("RegisterWindowMessageW")),
            id => Ok(Self(id)),
        }
    }

    /// The message's number.
    #[must_use]
    pub fn id(self) -> u32 {
        self.0
    }
}

/// What a [`Window`] does with the app messages it gets, with the bytes other programs copy to it, and as it ends.
pub trait Procedure: 'static {
    /// What `window` answers `message`, sent or posted with `wparam` and `lparam`, or `None` to leave the message to
    /// Windows, which answers 0. A panic here ends the process, as it can't unwind through Windows.
    fn handle(window: Hwnd, message: AppMessage, wparam: usize, lparam: isize) -> Option<isize>;

    /// Whether `window` takes `data`, which a program copied to it as `kind` with `WM_COPYDATA` ([`send_copied`]). The
    /// sender gets the answer. Unless a procedure says otherwise, a window takes nothing.
    #[must_use]
    fn copied(_window: Hwnd, _kind: usize, _data: &[u8]) -> bool {
        false
    }

    /// Whether a program that asks `window` to close (`WM_CLOSE`) gets its way. Unless a procedure says otherwise, it
    /// does, and Windows destroys the window.
    #[must_use]
    fn closes(_window: Hwnd) -> bool {
        true
    }

    /// Runs as `window` is being destroyed, by its [`Window`] being dropped or by a program closing it.
    fn destroyed(_window: Hwnd) {}
}

/// The procedure of a window class registered for `P`: app messages, copied bytes and the window's end go to `P`, and
/// the rest to Windows.
///
/// # Safety
///
/// For Windows to call, with a message for a window of such a class.
unsafe extern "system" fn procedure<P: Procedure>(window: HWND, id: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let answer = match id {
        WM_COPYDATA => {
            // SAFETY: for WM_COPYDATA, LPARAM is null or the address of a COPYDATASTRUCT that stays valid while the
            // message is handled.
            let copy = unsafe { (lparam.0 as *const COPYDATASTRUCT).as_ref() };
            let taken = copy.is_some_and(|copy| {
                let data = if copy.lpData.is_null() {
                    &[][..]
                } else {
                    // SAFETY: `lpData` points to `cbData` bytes that stay valid while the message is handled. Windows
                    // copies them into this process when the sender is another one.
                    unsafe { std::slice::from_raw_parts(copy.lpData.cast::<u8>(), copy.cbData as usize) }
                };
                P::copied(window.into(), copy.dwData, data)
            });
            Some(isize::from(taken))
        }
        WM_CLOSE if !P::closes(window.into()) => Some(0),
        WM_DESTROY => {
            P::destroyed(window.into());
            None
        }
        WM_APP..=LAST_MESSAGE => P::handle(window.into(), AppMessage(id), wparam.0, lparam.0),
        _ => None,
    };
    match answer {
        Some(answer) => LRESULT(answer),
        // SAFETY: the message as Windows passed it in.
        None => unsafe { DefWindowProcW(window, id, wparam, lparam) },
    }
}

/// A hidden window of this process's own, whose app messages go to a [`Procedure`]: a top-level window that is never
/// shown ([`Window::hidden`]), or a message-only one ([`Window::message_only`]). It is destroyed when dropped.
///
/// Only the thread that made a window can destroy it, so this stays on that thread: it isn't `Send`.
#[derive(Debug)]
pub struct Window {
    handle: Hwnd,
    _thread: PhantomData<*const ()>,
}

impl Window {
    /// Makes a top-level window that is never shown, with window class `class`, which is registered for `P` the first
    /// time. A class serves one procedure, so a class registered for another one is an error.
    ///
    /// Only top-level windows get the messages sent to every window, such as Explorer's `TaskbarCreated`.
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window.
    pub fn hidden<P: Procedure>(class: &str, title: &str) -> Result<Self, CallError> {
        Self::make::<P>(class, title, WS_POPUP, None)
    }

    /// Makes a message-only window, which gets only what is posted or sent to it, with window class `class`, which is
    /// registered for `P` the first time. Other programs find it by its class and title ([`find_message_only`]).
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window.
    pub fn message_only<P: Procedure>(class: &str, title: &str) -> Result<Self, CallError> {
        Self::make::<P>(class, title, WINDOW_STYLE(0), Some(HWND_MESSAGE))
    }

    /// Makes a window of class `class`, registered for `P` the first time, with `style` and under `parent`.
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window.
    fn make<P: Procedure>(
        class: &str,
        title: &str,
        style: WINDOW_STYLE,
        parent: Option<HWND>,
    ) -> Result<Self, CallError> {
        let class = HSTRING::from(class);
        // SAFETY: `procedure::<P>` is sound for any message: it gives safe code numbers and bytes it checked, and the
        // rest to Windows.
        let module = unsafe { register_class::<P>(&class, Some(procedure::<P>)) }?;
        // SAFETY: a registered class, strings that live until the call returns, and no creation data.
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &class,
                &HSTRING::from(title),
                style,
                0,
                0,
                0,
                0,
                parent,
                None,
                Some(module.into()),
                None,
            )
        }
        .named("CreateWindowExW")?;
        Ok(Self {
            handle: handle.into(),
            _thread: PhantomData,
        })
    }

    /// The window's handle.
    #[must_use]
    pub fn handle(&self) -> Hwnd {
        self.handle
    }

    /// What posts app messages to the window from any thread.
    #[must_use]
    pub fn poster(&self) -> Poster {
        Poster(self.handle)
    }

    /// Sends `message` to the window and returns its answer. The procedure runs at once, on this thread.
    #[must_use]
    pub fn send(&self, message: AppMessage, wparam: usize, lparam: isize) -> isize {
        // SAFETY: an app message, which the window's procedure gives to safe code or leaves to Windows.
        unsafe { SendMessageW(self.handle.get(), message.0, Some(WPARAM(wparam)), Some(LPARAM(lparam))) }.0
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: a window this made, destroyed once, on the thread that made it (the value isn't `Send`).
        let _ = unsafe { DestroyWindow(self.handle.get()) };
        // The jobs still waiting for the window can't run now. They are dropped after the lock is let go, as dropping a
        // job may post another.
        let waiting: Vec<_> = jobs().extract_if(.., |_, (to, _)| *to == self.handle).collect();
        drop(waiting);
    }
}

/// Posts app messages to a [`Window`], from any thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Poster(Hwnd);

impl Poster {
    /// Posts `message` to the window, whose procedure gets it on the window's thread.
    ///
    /// # Errors
    ///
    /// When the window has been destroyed, or its queue is full.
    pub fn post(self, message: AppMessage, wparam: usize, lparam: isize) -> Result<(), CallError> {
        // SAFETY: an app message, which the window's procedure gives to safe code or leaves to Windows. Windows checks
        // the handle.
        unsafe { PostMessageW(Some(self.0.get()), message.0, WPARAM(wparam), LPARAM(lparam)) }.named("PostMessageW")
    }

    /// Posts `job` to the window as `message`, with the job's number in `wparam`. The window's procedure gets it on the
    /// window's thread and takes the job with [`take_job`], and a job still waiting when the [`Window`] is dropped is
    /// dropped with it. The job itself stays in this process, so a message another program posts can't pass for one.
    ///
    /// # Errors
    ///
    /// When the window has been destroyed, or its queue is full. The job is dropped then, on this thread.
    pub fn post_job(self, message: AppMessage, job: Job) -> Result<(), CallError> {
        let number = NEXT_JOB.fetch_add(1, Ordering::Relaxed);
        jobs().insert(number, (self.0, job));
        let posted = self.post(message, number, 0);
        if posted.is_err() {
            // Dropped after the lock is let go, as dropping a job may post another.
            let job = jobs().remove(&number);
            drop(job);
        }
        posted
    }

    /// The window the messages go to.
    #[must_use]
    pub fn window(self) -> Hwnd {
        self.0
    }
}

/// A closure to run on a window's thread ([`Poster::post_job`]).
pub type Job = Box<dyn FnOnce() + Send>;

/// The jobs posted to windows and not taken yet, by number, with the window each went to. Process-wide, as any thread
/// may post a job to a window of any thread.
static JOBS: Mutex<BTreeMap<usize, (Hwnd, Job)>> = Mutex::new(BTreeMap::new());
/// The number of the next job posted.
static NEXT_JOB: AtomicUsize = AtomicUsize::new(0);

fn jobs() -> MutexGuard<'static, BTreeMap<usize, (Hwnd, Job)>> {
    JOBS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The job [`Poster::post_job`] posted to `window` as number `wparam`. `None` for a number no job posted to `window`
/// has, as in a message another program posted, and for a job taken already.
#[must_use]
pub fn take_job(window: Hwnd, wparam: usize) -> Option<Job> {
    let mut jobs = jobs();
    if jobs.get(&wparam).is_some_and(|(to, _)| *to == window) {
        jobs.remove(&wparam).map(|(_, job)| job)
    } else {
        None
    }
}

/// The message-only window with window class `class` and title `title`, made by this program or another. `None` when
/// there is none.
#[must_use]
pub fn find_message_only(class: &str, title: &str) -> Option<Hwnd> {
    // SAFETY: strings that live until the call returns.
    unsafe { FindWindowExW(Some(HWND_MESSAGE), None, &HSTRING::from(class), &HSTRING::from(title)) }
        .ok()
        .map(Hwnd::from)
}

/// Why bytes couldn't be copied to a window.
#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    /// More bytes than `WM_COPYDATA` carries, which is `u32::MAX`.
    #[error("too many bytes to copy to a window")]
    TooLong,
    /// The window is gone, didn't answer in time, or its thread is hung.
    #[error(transparent)]
    Call(#[from] CallError),
    /// The window is this process's, on another thread: it could take the message after the wait, and read
    /// bytes that are gone.
    #[error("a window of this process on another thread can't be copied to safely")]
    OtherThread,
}

/// Copies `data` to `window` as `kind` with `WM_COPYDATA`, and returns the window's answer. It waits up to `timeout`,
/// and not at all once the window's thread is hung. A window of the calling thread answers at once.
///
/// # Errors
///
/// [`CopyError::TooLong`] for more than `u32::MAX` bytes, [`CopyError::OtherThread`] for a window of this process on
/// another thread, and [`CopyError::Call`] when the window is gone, doesn't answer in time, or its thread is hung.
pub fn send_copied(window: Hwnd, kind: usize, data: &[u8], timeout: Duration) -> Result<isize, CopyError> {
    // The message would wait in that thread's queue, and be read after `copy` and `data` are gone.
    // SAFETY: the call takes nothing and gives the calling thread's id.
    if window.process_id() == std::process::id() && window.thread_id() != unsafe { GetCurrentThreadId() } {
        return Err(CopyError::OtherThread);
    }
    let copy = COPYDATASTRUCT {
        dwData: kind,
        cbData: u32::try_from(data.len()).map_err(|_| CopyError::TooLong)?,
        lpData: data.as_ptr().cast_mut().cast(),
    };
    let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
    let mut answer = 0;
    // SAFETY: Windows checks the handle. `copy` and the bytes it points to outlive the call, which only reads them, and
    // `answer` is a local the call writes.
    let sent = unsafe {
        SendMessageTimeoutW(
            window.get(),
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const copy as isize),
            SMTO_ABORTIFHUNG,
            milliseconds,
            Some(&raw mut answer),
        )
    };
    if sent.0 == 0 {
        return Err(CallError::last("SendMessageTimeoutW").into());
    }
    Ok(answer.cast_signed())
}

/// Handles the messages waiting for the calling thread, as its message loop would, and returns once there are none.
pub fn pump() {
    let mut message = MSG::default();
    // SAFETY: `message` is a local the calls write and read, for the calling thread's own queue.
    unsafe {
        while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Handles the calling thread's messages, as its message loop, until [`quit`] is called on the thread.
pub fn run() {
    while next() {}
}

/// Waits for the calling thread's next message and handles it, as one turn of its message loop. False, at once, when
/// [`quit`] was called on the thread.
#[must_use = "a loop of these ends once it is false"]
pub fn next() -> bool {
    let mut message = MSG::default();
    // SAFETY: `message` is a local the calls write and read, for the calling thread's own queue.
    unsafe {
        // GetMessageW gives 0 for WM_QUIT, and -1 for an error.
        let more = GetMessageW(&raw mut message, None, 0, 0).0 > 0;
        if more {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
        more
    }
}

/// Makes the calling thread's [`run`] or [`run_with`] return, once it has handled the messages posted before.
pub fn quit() {
    // SAFETY: a number only.
    unsafe { PostQuitMessage(0) };
}

/// A message posted to a thread itself rather than to one of its windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThreadMessage {
    /// A shortcut the thread registered, a [`Hotkey`](crate::hotkey::Hotkey), was pressed.
    Hotkey,
    /// A [`ThreadTimer`] of the thread's went off.
    Timer,
    /// Any other message.
    Other,
}

/// Handles the calling thread's messages, as its message loop, until one comes that was posted to the thread itself, or
/// `within` has passed. Windows calls the thread's hooks, such as a [`ChangeHook`](crate::window::ChangeHook)'s, while
/// this waits.
///
/// # Errors
///
/// When Windows has no timer for it.
pub fn wait(within: Duration) -> Result<(), CallError> {
    let _timer = ThreadTimer::start(within)?;
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a local the call writes, for the calling thread's own queue.
        let got = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
        // GetMessageW gives 0 for WM_QUIT, and -1 for an error.
        if got.0 <= 0 || message.hwnd.0.is_null() {
            return Ok(());
        }
        // SAFETY: `message` is the message GetMessageW wrote, for a window of this thread.
        unsafe {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Handles the calling thread's messages as [`run`] does, until [`quit`] is called on the thread, and calls `each` with
/// each message posted to the thread itself. Windows calls the thread's hooks, such as a
/// [`FrontHook`](crate::window::FrontHook)'s, while this waits.
pub fn run_with(mut each: impl FnMut(ThreadMessage)) {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a local the call writes, for the calling thread's own queue.
        let got = unsafe { GetMessageW(&raw mut message, None, 0, 0) };
        // GetMessageW gives 0 for WM_QUIT, and -1 for an error.
        if got.0 <= 0 {
            return;
        }
        if message.hwnd.0.is_null() {
            each(match message.message {
                WM_HOTKEY => ThreadMessage::Hotkey,
                WM_TIMER => ThreadMessage::Timer,
                _ => ThreadMessage::Other,
            });
        } else {
            // SAFETY: `message` is the message GetMessageW wrote, for a window of this thread.
            unsafe {
                let _ = TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            }
        }
    }
}

/// A timer of the calling thread's, which posts [`ThreadMessage::Timer`] to the thread every so often until it is
/// dropped. Only that thread can stop it, so this stays there: it isn't `Send`.
#[derive(Debug)]
pub struct ThreadTimer {
    id: usize,
    _thread: PhantomData<*const ()>,
}

impl ThreadTimer {
    /// Starts a timer that goes off every `every`, in whole milliseconds. Windows makes a shorter time 10 ms.
    ///
    /// # Errors
    ///
    /// When Windows has no timer for it.
    pub fn start(every: Duration) -> Result<Self, CallError> {
        let every = u32::try_from(every.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: no window and no callback, so Windows posts WM_TIMER to this thread until the timer is killed, on
        // this thread, when this is dropped.
        let id = unsafe { SetTimer(None, 0, every, None) };
        if id == 0 {
            return Err(CallError::last("SetTimer"));
        }
        Ok(Self {
            id,
            _thread: PhantomData,
        })
    }
}

impl Drop for ThreadTimer {
    fn drop(&mut self) {
        // SAFETY: the timer is this thread's (the value isn't `Send`), and is killed once, here.
        let _ = unsafe { KillTimer(None, self.id) };
    }
}

/// Posts to `window` the messages a press of Enter sends the window with the keyboard focus: a key-down and a key-up.
///
/// # Errors
///
/// When the handle has no window, or the window's queue is full.
pub fn post_enter(window: Hwnd) -> Result<(), CallError> {
    let enter = WPARAM(usize::from(VK_RETURN.0));
    // SAFETY: Windows checks the handle, and the message carries no pointers.
    unsafe { PostMessageW(Some(window.get()), WM_KEYDOWN, enter, LPARAM(0)) }.named("PostMessageW")?;
    // A key-up has a repeat count of 1, and its previous-state and transition bits set.
    // SAFETY: Windows checks the handle, and the message carries no pointers.
    unsafe { PostMessageW(Some(window.get()), WM_KEYUP, enter, LPARAM(0xC000_0001)) }.named("PostMessageW")
}

/// Posts to `window` what a press of its close button does.
///
/// # Errors
///
/// When the handle has no window, or the window's queue is full.
pub fn post_close(window: Hwnd) -> Result<(), CallError> {
    // SAFETY: Windows checks the handle, and the message carries no pointers.
    unsafe { PostMessageW(Some(window.get()), WM_CLOSE, WPARAM(0), LPARAM(0)) }.named("PostMessageW")
}

/// Sends `window` what a press of its close button does, and waits until it has handled that.
#[cfg(any(test, feature = "test-support"))]
pub fn send_close(window: Hwnd) {
    // SAFETY: Windows checks the handle, and the message carries no pointers.
    unsafe { SendMessageW(window.get(), WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0))) };
}

/// Sends `window` what Windows sends every window when something happens to a device, without saying which device it
/// is, and waits until it has handled that. `change` is what happened, such as `DBT_DEVICEARRIVAL`.
#[cfg(any(test, feature = "test-support"))]
pub fn send_device_change(window: Hwnd, change: u32) {
    use windows::Win32::UI::WindowsAndMessaging::WM_DEVICECHANGE;

    let change = WPARAM(change as usize);
    // SAFETY: Windows checks the handle, and the message carries no pointers.
    unsafe { SendMessageW(window.get(), WM_DEVICECHANGE, Some(change), Some(LPARAM(0))) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use windows::Win32::Foundation::ERROR_CLASS_ALREADY_EXISTS;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::WindowsAndMessaging::{GA_PARENT, GetAncestor, GetDesktopWindow, PostThreadMessageW};

    const ECHO: AppMessage = AppMessage::app(1);
    const IGNORED: AppMessage = AppMessage::app(2);

    thread_local! {
        /// The messages the test window got, on this thread.
        static HEARD: RefCell<Vec<(u32, usize, isize)>> = const { RefCell::new(Vec::new()) };
    }

    /// Answers `ECHO` with its parameters' sum and keeps what it heard. Leaves the rest to Windows.
    struct Echo;

    impl Procedure for Echo {
        fn handle(_: Hwnd, message: AppMessage, wparam: usize, lparam: isize) -> Option<isize> {
            HEARD.with(|heard| heard.borrow_mut().push((message.id(), wparam, lparam)));
            (message == ECHO).then(|| lparam.wrapping_add_unsigned(wparam))
        }
    }

    fn heard() -> Vec<(u32, usize, isize)> {
        HEARD.with(|heard| heard.borrow_mut().drain(..).collect())
    }

    #[test]
    fn app_messages_reach_the_procedure_and_the_rest_go_to_windows() {
        let window = Window::hidden::<Echo>("GlintWinTestEcho", "echo").expect("a hidden window");
        assert!(!window.handle().is_visible());
        // SAFETY: Windows checks the handle.
        let parent = unsafe { GetAncestor(window.handle().get(), GA_PARENT) };
        // SAFETY: no arguments.
        let desktop = unsafe { GetDesktopWindow() };
        assert_eq!(parent, desktop, "a top-level window, not a message-only one");
        // Creating it sent Windows' own messages, none of which reached the procedure.
        assert_eq!(heard(), Vec::new());

        assert_eq!(window.send(ECHO, 2, 40), 42);
        assert_eq!(
            window.send(IGNORED, 1, 1),
            0,
            "Windows answers what the procedure leaves"
        );
        assert_eq!(heard(), vec![(ECHO.id(), 2, 40), (IGNORED.id(), 1, 1)]);

        // A second window of the same class.
        let again = Window::hidden::<Echo>("GlintWinTestEcho", "echo again").expect("a second window");
        assert_eq!(again.send(ECHO, 1, -1), 0);
        assert_eq!(heard(), vec![(ECHO.id(), 1, -1)]);
    }

    #[test]
    fn a_class_serves_the_procedure_it_was_registered_for_alone() {
        let window = Window::hidden::<Echo>("GlintWinTestOneProcedure", "echo").expect("a hidden window");
        let again = Window::hidden::<Echo>("GlintWinTestOneProcedure", "again").expect("another window of the class");
        let refused =
            Window::message_only::<Mailbox>("GlintWinTestOneProcedure", "mailbox").expect_err("the class is Echo's");
        assert_eq!(
            (refused.call(), refused.code()),
            ("RegisterClassW", ERROR_CLASS_ALREADY_EXISTS.to_hresult())
        );
        assert_eq!(
            again.send(ECHO, 1, 2),
            3,
            "the windows of the class keep Echo's procedure"
        );
        drop(window);
    }

    #[test]
    fn a_posted_message_arrives_on_the_windows_thread() {
        let window = Window::hidden::<Echo>("GlintWinTestEcho", "posted").expect("a hidden window");
        let poster = window.poster();
        std::thread::spawn(move || poster.post(ECHO, 7, 8))
            .join()
            .expect("the other thread finishes")
            .expect("the message is posted");
        pump();
        assert!(heard().contains(&(ECHO.id(), 7, 8)));
        let gone = window.handle();
        drop(window);
        assert!(!gone.is_visible());
        assert!(
            Poster(gone).post(ECHO, 0, 0).is_err(),
            "a destroyed window gets nothing"
        );
    }

    #[test]
    fn a_thread_hears_its_timer_and_what_is_posted_to_it() {
        let timer = ThreadTimer::start(Duration::from_millis(10)).expect("a timer");
        // SAFETY: no arguments.
        let thread = unsafe { GetCurrentThreadId() };
        // SAFETY: the message carries numbers only.
        unsafe { PostThreadMessageW(thread, WM_HOTKEY, WPARAM(0), LPARAM(0)) }.expect("the message is posted");
        let mut heard = Vec::new();
        run_with(|message| {
            heard.push(message);
            if message == ThreadMessage::Timer {
                quit();
            }
        });
        drop(timer);
        assert!(heard.contains(&ThreadMessage::Hotkey));
        assert_eq!(heard.last(), Some(&ThreadMessage::Timer));
    }

    #[test]
    fn enter_is_posted_as_its_key_down_and_key_up() {
        let window = Window::hidden::<Echo>("GlintWinTestEcho", "enter").expect("a hidden window");
        post_enter(window.handle()).expect("the keys are posted");
        let mut message = MSG::default();
        let mut posted = Vec::new();
        // SAFETY: a local the call writes, with the messages of a window of this thread.
        while unsafe {
            PeekMessageW(
                &raw mut message,
                Some(window.handle().get()),
                WM_KEYDOWN,
                WM_KEYUP,
                PM_REMOVE,
            )
        }
        .as_bool()
        {
            posted.push((message.message, message.wParam.0, message.lParam.0));
        }
        let enter = usize::from(VK_RETURN.0);
        assert_eq!(posted, [(WM_KEYDOWN, enter, 0), (WM_KEYUP, enter, 0xC000_0001)]);
        assert!(
            post_enter(Hwnd::from_raw(0x7FFF_0000)).is_err(),
            "a handle without a window"
        );
    }

    #[test]
    fn the_loop_handles_what_was_posted_before_it_quits() {
        let window = Window::hidden::<Echo>("GlintWinTestEcho", "loop").expect("a hidden window");
        window.poster().post(ECHO, 3, 4).expect("the message is posted");
        quit();
        run();
        assert!(heard().contains(&(ECHO.id(), 3, 4)));
    }

    /// Takes the bytes "take" copied to it as `KIND`, and keeps whether it was destroyed.
    struct Mailbox;

    const KIND: usize = 7;

    thread_local! {
        /// Whether a mailbox on this thread was destroyed.
        static DESTROYED: Cell<bool> = const { Cell::new(false) };
    }

    impl Procedure for Mailbox {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }

        fn copied(_: Hwnd, kind: usize, data: &[u8]) -> bool {
            kind == KIND && data == b"take"
        }

        fn destroyed(_: Hwnd) {
            DESTROYED.with(|destroyed| destroyed.set(true));
        }
    }

    #[test]
    fn a_message_only_window_is_found_by_name_and_answers_what_is_copied_to_it() {
        let window = Window::message_only::<Mailbox>("GlintWinTestMailbox", "mailbox").expect("a message-only window");
        assert_eq!(
            find_message_only("GlintWinTestMailbox", "mailbox"),
            Some(window.handle())
        );
        assert_eq!(find_message_only("GlintWinTestMailbox", "nobody"), None);
        let send = |kind, data: &[u8]| send_copied(window.handle(), kind, data, Duration::from_secs(1)).ok();
        assert_eq!(send(KIND, b"take"), Some(1));
        assert_eq!(send(KIND, b"leave"), Some(0));
        assert_eq!(send(KIND + 1, b"take"), Some(0));
        assert_eq!(send(KIND, b""), Some(0));
        assert!(!DESTROYED.with(Cell::get));
        let gone = window.handle();
        drop(window);
        assert!(DESTROYED.with(Cell::get));
        assert!(
            send_copied(gone, KIND, b"take", Duration::from_secs(1)).is_err(),
            "a destroyed window answers nothing"
        );
    }

    #[test]
    fn a_copy_to_a_window_of_this_process_on_another_thread_is_refused() {
        // That thread would take the message after the wait, reading bytes of this frame that are gone.
        let (made, window) = std::sync::mpsc::channel();
        let (held, release) = std::sync::mpsc::channel::<()>();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let window = Window::hidden::<Mailbox>("GlintWinTestMailbox", "other").expect("a hidden window");
                made.send(window.handle()).unwrap();
                let _ = release.recv();
                drop(window);
            });
            let hwnd = window.recv().unwrap();
            let answer = send_copied(hwnd, KIND, b"take", Duration::from_millis(100));
            // The other thread is let go before the check, or a failed one would hang the scope.
            held.send(()).unwrap();
            assert!(matches!(answer, Err(CopyError::OtherThread)));
        });
    }

    /// Stays when a program asks it to close.
    struct Staying;

    impl Procedure for Staying {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }

        fn closes(_: Hwnd) -> bool {
            false
        }
    }

    #[test]
    fn a_window_asked_to_close_goes_unless_its_procedure_says_otherwise() {
        let goes = Window::message_only::<Mailbox>("GlintWinTestMailbox", "goes").expect("a message-only window");
        send_close(goes.handle());
        assert!(!goes.handle().is_window());
        let stays = Window::message_only::<Staying>("GlintWinTestStaying", "stays").expect("a message-only window");
        send_close(stays.handle());
        assert!(stays.handle().is_window());
        let gone = stays.handle();
        drop(stays);
        assert!(!gone.is_window(), "it goes with its value all the same");
    }

    /// Runs the jobs posted to it as `RUN`.
    struct Runner;

    const RUN: AppMessage = AppMessage::app(3);

    impl Procedure for Runner {
        fn handle(window: Hwnd, message: AppMessage, wparam: usize, _: isize) -> Option<isize> {
            if message != RUN {
                return None;
            }
            let job = take_job(window, wparam)?;
            job();
            Some(1)
        }
    }

    #[test]
    fn a_posted_job_runs_once_on_the_windows_thread_and_only_for_its_window() {
        let window = Window::hidden::<Runner>("GlintWinTestRunner", "runner").expect("a hidden window");
        let other = Window::hidden::<Runner>("GlintWinTestRunner", "other").expect("another window");
        let ran_on = Arc::new(Mutex::new(Vec::new()));
        let (poster, ran_in_job) = (window.poster(), ran_on.clone());
        std::thread::spawn(move || {
            poster.post_job(
                RUN,
                Box::new(move || {
                    ran_in_job.lock().expect("the list").push(std::thread::current().id());
                }),
            )
        })
        .join()
        .expect("the other thread finishes")
        .expect("the job is posted");
        let numbers: Vec<usize> = jobs()
            .iter()
            .filter(|(_, (to, _))| *to == window.handle())
            .map(|(number, _)| *number)
            .collect();
        assert_eq!(numbers.len(), 1);
        assert_eq!(other.send(RUN, numbers[0], 0), 0, "another window can't take it");
        assert_eq!(window.send(RUN, usize::MAX, 0), 0, "a made-up number runs nothing");
        assert!(
            ran_on.lock().expect("the list").is_empty(),
            "the job waits for the window's messages"
        );
        pump();
        assert_eq!(*ran_on.lock().expect("the list"), [std::thread::current().id()]);
        assert_eq!(window.send(RUN, numbers[0], 0), 0, "a job runs once");
    }

    #[test]
    fn a_job_still_waiting_is_dropped_with_its_window() {
        let window = Window::hidden::<Runner>("GlintWinTestRunner", "dropped").expect("a hidden window");
        let ran = Arc::new(AtomicBool::new(false));
        let in_job = ran.clone();
        window
            .poster()
            .post_job(RUN, Box::new(move || in_job.store(true, Ordering::Relaxed)))
            .expect("the job is posted");
        assert_eq!(Arc::strong_count(&ran), 2, "the job waits for the window's messages");
        drop(window);
        assert_eq!(Arc::strong_count(&ran), 1, "the job is dropped with its window");
        assert!(!ran.load(Ordering::Relaxed), "without running");
    }

    #[test]
    fn registered_messages_are_the_same_for_the_same_name() {
        let first = AppMessage::registered("GlintWinTestMessage").expect("a registered message");
        assert_eq!(AppMessage::registered("GlintWinTestMessage").ok(), Some(first));
        assert!(
            first.id() > AppMessage::app(0x3FFF).id(),
            "registered messages come after WM_APP's range"
        );
    }
}
