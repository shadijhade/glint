//! Pop-ups: windows of our own that float over another window, such as GPUI's, and never take the activation.

use crate::error::{CallError, Named};
use crate::window::{Hwnd, Rect, register_class};
use std::marker::PhantomData;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, FillRect, HDC};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, MA_NOACTIVATE,
    SetWindowLongPtrW, WM_ERASEBKGND, WM_MOUSEACTIVATE, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{HSTRING, Owned, PCWSTR};

/// The window class of every pop-up.
const CLASS: &str = "GlintPopup";

/// A pop-up of the calling thread's, without a taskbar button, which a click leaves the activation where it was.
///
/// It fills itself with its background color until something draws in it. It is destroyed when dropped, and stays on
/// the thread that made it, as only that thread can destroy it.
#[derive(Debug)]
pub struct Popup {
    handle: Hwnd,
    _thread: PhantomData<*const ()>,
}

impl Popup {
    /// A hidden pop-up at `at` on the screen, filled with `background` (`0x00BBGGRR`). An `owner` keeps it above
    /// itself, and hides it while minimized.
    ///
    /// # Errors
    ///
    /// When Windows won't register the class or make the window, as when `owner` has no window.
    pub fn new(owner: Option<Hwnd>, at: Rect, background: u32) -> Result<Self, CallError> {
        let class = HSTRING::from(CLASS);
        // SAFETY: `procedure` answers any message for a window of the class.
        let module = unsafe { register_class::<Self>(&class, Some(procedure)) }?;
        let size = |length: i64| i32::try_from(length.max(1)).unwrap_or(i32::MAX);
        // SAFETY: a registered class, a name that lives until the call returns, and no creation data. Windows checks
        // the owner's handle.
        let handle = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                &class,
                PCWSTR::null(),
                WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                at.left,
                at.top,
                size(at.width()),
                size(at.height()),
                owner.map(Hwnd::get),
                None,
                Some(module.into()),
                None,
            )
        }
        .named("CreateWindowExW")?;
        // SAFETY: a window this thread just made. Its procedure reads the color back as a number.
        unsafe { SetWindowLongPtrW(handle, GWLP_USERDATA, isize::try_from(background).unwrap_or_default()) };
        Ok(Self {
            handle: handle.into(),
            _thread: PhantomData,
        })
    }

    /// The pop-up's handle.
    #[must_use]
    pub fn handle(&self) -> Hwnd {
        self.handle
    }
}

impl Drop for Popup {
    fn drop(&mut self) {
        // SAFETY: a window this made, destroyed once, on the thread that made it (the value isn't `Send`). A pop-up whose
        // owner was destroyed first is gone already, and then the call fails.
        let _ = unsafe { DestroyWindow(self.handle.get()) };
    }
}

/// The procedure of every pop-up, which keeps the activation where it was and paints the background color.
///
/// # Safety
///
/// For Windows to call, with a message for a window of the pop-ups' class.
unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE.cast_signed() as isize),
        WM_ERASEBKGND => {
            fill(window, HDC(std::ptr::with_exposed_provenance_mut(wparam.0)));
            LRESULT(1)
        }
        // SAFETY: the message as Windows passed it in.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Fills `window`'s client area with its background color, through `dc`, the device context of a `WM_ERASEBKGND`.
fn fill(window: HWND, dc: HDC) {
    let mut client = RECT::default();
    // SAFETY: Windows checks the window handle, and `client` is a local the call writes.
    let _ = unsafe { GetClientRect(window, &raw mut client) };
    // SAFETY: Windows checks the window handle.
    let color = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) };
    // SAFETY: a number. The brush is deleted when `brush` is dropped, after its last use.
    let brush = unsafe { Owned::new(CreateSolidBrush(COLORREF(u32::try_from(color).unwrap_or_default()))) };
    // SAFETY: the device context Windows gave with the message, which is still being handled, and a local rectangle.
    let _ = unsafe { FillRect(dc, &raw const client, *brush) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{Point, Show};

    /// A rectangle to the right of and below every monitor, where a window shows nothing on the screen.
    fn off_screen() -> Rect {
        let monitors = crate::window::monitors();
        let left = monitors.iter().map(|m| m.right).max().unwrap_or(0).saturating_add(4000);
        let top = monitors
            .iter()
            .map(|m| m.bottom)
            .max()
            .unwrap_or(0)
            .saturating_add(4000);
        Rect {
            left,
            top,
            right: left + 300,
            bottom: top + 200,
        }
    }

    #[test]
    fn a_pop_up_starts_hidden_shows_where_it_is_put_and_goes_when_dropped() {
        let at = off_screen();
        let owner = Popup::new(None, at, 0).expect("a pop-up without an owner");
        let popup = Popup::new(Some(owner.handle()), at, 0x00FF_FFFF).expect("an owned pop-up");
        let handle = popup.handle();
        assert!(!handle.is_visible());
        assert_eq!(handle.rect().ok(), Some(at));

        let moved = Point {
            x: at.left + 10,
            y: at.top + 20,
        };
        handle.show_at(moved).expect("the pop-up moves");
        assert!(handle.is_visible());
        assert_eq!(
            handle
                .rect()
                .ok()
                .map(|rect| (rect.left, rect.top, rect.width(), rect.height())),
            Some((moved.x, moved.y, at.width(), at.height()))
        );
        handle.show(Show::Hidden);
        assert!(!handle.is_visible());

        drop(popup);
        assert!(!handle.is_window());
        assert!(
            Popup::new(Some(handle), at, 0).is_err(),
            "a handle without a window owns nothing"
        );
    }
}
