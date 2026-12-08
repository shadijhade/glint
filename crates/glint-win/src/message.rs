//! Messages: hidden windows of this process's own, which get the messages an app defines, posting those to them, and
//! handling a thread's messages.

use crate::error::{CallError, Named};
use crate::window::{Hwnd, register_class};
use std::marker::PhantomData;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PM_REMOVE, PeekMessageW,
    PostMessageW, PostQuitMessage, RegisterWindowMessageW, SendMessageW, TranslateMessage, WINDOW_EX_STYLE, WM_APP,
    WS_POPUP,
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

/// What a [`Window`] does with the app messages it gets.
pub trait Procedure {
    /// What `window` answers `message`, sent or posted with `wparam` and `lparam`, or `None` to leave the message to
    /// Windows, which answers 0. A panic here ends the process, as it can't unwind through Windows.
    fn handle(window: Hwnd, message: AppMessage, wparam: usize, lparam: isize) -> Option<isize>;
}

/// The procedure of a window class registered for `P`: app messages go to `P`, and the rest to Windows.
///
/// # Safety
///
/// For Windows to call, with a message for a window of such a class.
unsafe extern "system" fn procedure<P: Procedure>(window: HWND, id: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if (WM_APP..=LAST_MESSAGE).contains(&id)
        && let Some(answer) = P::handle(window.into(), AppMessage(id), wparam.0, lparam.0)
    {
        return LRESULT(answer);
    }
    // SAFETY: the message as Windows passed it in.
    unsafe { DefWindowProcW(window, id, wparam, lparam) }
}

/// A hidden window of this process's own, whose app messages go to a [`Procedure`]. It is destroyed when dropped.
///
/// It is a top-level window that is never shown rather than a message-only one, as only top-level windows get the
/// messages sent to every window, such as Explorer's `TaskbarCreated`. Only the thread that made a window can destroy
/// it, so this stays on that thread: it isn't `Send`.
#[derive(Debug)]
pub struct Window {
    handle: Hwnd,
    _thread: PhantomData<*const ()>,
}

impl Window {
    /// Makes the window, with window class `class`, which is registered for `P` the first time. Give each procedure a
    /// class of its own: a class keeps the procedure it was registered with.
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window.
    pub fn hidden<P: Procedure>(class: &str, title: &str) -> Result<Self, CallError> {
        let class = HSTRING::from(class);
        // SAFETY: `procedure::<P>` gives app messages to safe code and the rest to Windows.
        let module = unsafe { register_class(&class, Some(procedure::<P>)) }?;
        // SAFETY: a registered class, strings that live until the call returns, and no creation data.
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &class,
                &HSTRING::from(title),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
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
pub(crate) fn run() {
    let mut message = MSG::default();
    // SAFETY: `message` is a local the calls write and read, for the calling thread's own queue.
    unsafe {
        // GetMessageW gives 0 for WM_QUIT, and -1 for an error.
        while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}

/// Makes the calling thread's [`run`] return, once it has handled the messages posted before.
pub(crate) fn quit() {
    // SAFETY: a number only.
    unsafe { PostQuitMessage(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use windows::Win32::UI::WindowsAndMessaging::{GA_PARENT, GetAncestor, GetDesktopWindow};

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
    fn the_loop_handles_what_was_posted_before_it_quits() {
        let window = Window::hidden::<Echo>("GlintWinTestEcho", "loop").expect("a hidden window");
        window.poster().post(ECHO, 3, 4).expect("the message is posted");
        quit();
        run();
        assert!(heard().contains(&(ECHO.id(), 3, 4)));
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
