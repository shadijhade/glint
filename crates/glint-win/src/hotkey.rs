//! Keyboard input: system-wide shortcuts, and those another program holds ([`taken`]).

use crate::error::{CallError, Named};
use std::marker::PhantomData;
use std::sync::atomic::{AtomicI32, Ordering};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_HOTKEY, WM_QUIT, WM_USER,
};

pub mod taken;

/// The next shortcut's id. Ids are unique in the process, and a program may use those up to 0xBFFF.
static NEXT_ID: AtomicI32 = AtomicI32::new(1);

/// A system-wide shortcut, which Windows reports to the thread that registered it until this is dropped. Only that
/// thread can let the shortcut go, so this stays there: it isn't `Send`.
#[derive(Debug)]
pub struct Hotkey {
    id: i32,
    _thread: PhantomData<*const ()>,
}

impl Hotkey {
    /// Registers the shortcut for the calling thread: Windows' `MOD_` flags in `modifiers`, and a virtual key. A key
    /// held down counts as one press. It handles none of the thread's messages, so a hook's callback may call it.
    ///
    /// # Errors
    ///
    /// When another program has the shortcut, or Windows refuses it.
    pub fn register(modifiers: u32, key: u32) -> Result<Self, CallError> {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        // SAFETY: no window, so the shortcut is the calling thread's. The rest are numbers.
        unsafe { RegisterHotKey(None, id, HOT_KEY_MODIFIERS(modifiers) | MOD_NOREPEAT, key) }
            .named("RegisterHotKey")?;
        Ok(Self {
            id,
            _thread: PhantomData,
        })
    }

    /// What ends [`listen`](Self::listen), from any thread.
    #[must_use]
    pub fn stopper(&self) -> Stopper {
        let mut message = MSG::default();
        // SAFETY: a local the call writes. Peeking makes the thread's message queue, so a stop that comes before
        // `listen` waits isn't lost.
        let _ = unsafe { PeekMessageW(&raw mut message, None, WM_USER, WM_USER, PM_NOREMOVE) };
        // SAFETY: no arguments.
        Stopper(unsafe { GetCurrentThreadId() })
    }

    /// Calls `pressed` for each press of the shortcut, until a [`Stopper`] ends it or Windows can't read the
    /// thread's messages.
    pub fn listen(&self, mut pressed: impl FnMut()) {
        let mut message = MSG::default();
        // SAFETY: a local the call writes, with this thread's own messages. It returns 0 for WM_QUIT and -1 when it
        // fails.
        while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
            if message.message == WM_HOTKEY && i32::try_from(message.wParam.0) == Ok(self.id) {
                pressed();
            }
        }
    }
}

impl Drop for Hotkey {
    fn drop(&mut self) {
        // SAFETY: the shortcut this registered, let go on the thread that registered it (the value isn't `Send`).
        let _ = unsafe { UnregisterHotKey(None, self.id) };
    }
}

/// Ends a [`Hotkey::listen`], from any thread.
#[derive(Clone, Copy, Debug)]
pub struct Stopper(u32);

impl Stopper {
    /// Ends the listening. Call it while the listening thread lives, as Windows gives the id of a thread that has
    /// ended to new ones.
    ///
    /// # Errors
    ///
    /// When the thread has ended.
    pub fn stop(self) -> Result<(), CallError> {
        // SAFETY: WM_QUIT carries nothing.
        unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) }.named("PostThreadMessageW")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presses_of_this_shortcut_are_heard_until_the_listening_stops() {
        let (registered_in, registered) = std::sync::mpsc::channel();
        let listener = std::thread::Builder::new()
            .name("hotkey-listener".into())
            .spawn(move || {
                // Every modifier and F24, which no keyboard has.
                let hotkey = Hotkey::register(0xF, 0x87).expect("a shortcut no other program has");
                registered_in
                    .send((hotkey.stopper(), hotkey.id))
                    .expect("the test waits for it");
                let mut presses = 0;
                hotkey.listen(|| presses += 1);
                presses
            })
            .expect("the listening thread starts");
        let (stopper, id) = registered.recv().expect("the shortcut is registered");
        let this = usize::try_from(id).expect("ids are positive");
        for press in [this, this + 1000] {
            // SAFETY: numbers only, posted to the listening thread's queue.
            unsafe { PostThreadMessageW(stopper.0, WM_HOTKEY, WPARAM(press), LPARAM(0)) }.expect("a press is posted");
        }
        stopper.stop().expect("the listening thread is alive");
        assert_eq!(
            listener.join().expect("the listening thread finishes"),
            1,
            "another shortcut's press isn't this one's"
        );
    }
}
