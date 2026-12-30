//! Hearing of the windows that another thread makes, destroys, shows and hides.

use super::Hwnd;
use std::marker::PhantomData;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, OBJID_WINDOW, PostThreadMessageW, WINEVENT_OUTOFCONTEXT, WM_NULL,
};

/// Wakes the thread that made it from [`message::wait`](crate::message::wait) whenever the thread of another window makes,
/// destroys, shows or hides a window of any kind. Only the thread that made this can let it go, so it stays there: it
/// isn't `Send`.
#[derive(Debug)]
pub struct ChangeHook {
    hook: HWINEVENTHOOK,
    _thread: PhantomData<*const ()>,
}

impl ChangeHook {
    /// Hears of the windows of the thread that made `window`, until this is dropped. `None` when the window has gone, or
    /// Windows won't set the hook.
    #[must_use]
    pub fn of(window: Hwnd) -> Option<Self> {
        let (process, thread) = (window.process_id(), window.thread_id());
        if thread == 0 {
            return None;
        }
        // The four events have numbers in a row: made, destroyed, shown, hidden.
        // SAFETY: an out-of-context hook loads nothing into other processes. Windows calls `changed` on this thread, while
        // it waits for messages, until the hook is let go, on this thread too.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_HIDE,
                None,
                Some(changed),
                process,
                thread,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        (!hook.0.is_null()).then_some(Self {
            hook,
            _thread: PhantomData,
        })
    }
}

impl Drop for ChangeHook {
    fn drop(&mut self) {
        // SAFETY: the hook was set on this thread (the value isn't `Send`), and is let go once, here.
        let _ = unsafe { UnhookWinEvent(self.hook) };
    }
}

/// Posts a message to this thread, which ends its wait. Windows calls this on the thread that set the hook, while that
/// thread waits for messages, and goes on waiting afterwards.
///
/// # Safety
///
/// Nothing beyond the call's: it reads its arguments by value.
unsafe extern "system" fn changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object == OBJID_WINDOW.0 {
        // SAFETY: the message carries nothing. It fails only for a queue that is full, which ends the wait as well.
        let _ = unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_NULL, WPARAM(0), LPARAM(0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::wait;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE};
    use windows::core::w;

    /// A window that is never shown, which this thread destroys when it is dropped.
    struct Made(Hwnd);

    impl Made {
        fn new() -> Self {
            // SAFETY: a class Windows registers itself, and no pointers that outlive the call.
            let window = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("Static"),
                    None,
                    WINDOW_STYLE::default(),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                )
            };
            Made(window.expect("a window").into())
        }
    }

    impl Drop for Made {
        fn drop(&mut self) {
            // SAFETY: a window this thread made.
            let _ = unsafe { DestroyWindow(self.0.get()) };
        }
    }

    #[test]
    fn a_wait_ends_when_the_other_thread_makes_or_destroys_a_window() {
        let long = Duration::from_secs(20);
        let (tell, told) = mpsc::channel();
        let (go_on, goes_on) = mpsc::channel::<()>();
        let other = std::thread::spawn(move || {
            let first = Made::new();
            tell.send(first.0).expect("the test listens");
            goes_on.recv().expect("the test goes on");
            let second = Made::new();
            goes_on.recv().expect("the test goes on");
            drop(second);
            goes_on.recv().expect("the test goes on");
        });
        let window = told.recv().expect("a window");
        let hook = ChangeHook::of(window).expect("a hook");
        for what in ["made", "destroyed"] {
            // Messages that came with the last one.
            wait(Duration::from_millis(50)).expect("a timer");
            let since = Instant::now();
            go_on.send(()).expect("the other thread listens");
            wait(long).expect("a timer");
            assert!(since.elapsed() < long, "{what}");
        }
        drop(hook);
        go_on.send(()).expect("the other thread listens");
        other.join().expect("it ends");
        assert!(ChangeHook::of(Hwnd::from_raw(0)).is_none());
    }
}
