//! Pop-ups: windows of our own that float over another window, such as GPUI's, and never take the activation. Another
//! program may draw in one.

use crate::error::{CallError, Named};
use crate::subclass::{self, Message, Next, Refused, Subclass};
use crate::window::{Hwnd, OwnedWindow, Point, Rect, register_class};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, CreateSolidBrush, FillRect, HDC, HRGN, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW, MA_NOACTIVATE,
    PA_NOACTIVATE, SetWindowLongPtrW, WM_ERASEBKGND, WM_MOUSEACTIVATE, WM_POINTERACTIVATE, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{HSTRING, Owned, PCWSTR};

/// The window class of every pop-up.
const CLASS: &str = "GlintPopup";

/// A pop-up of the calling thread's, without a taskbar button, which a click leaves the activation where it was.
///
/// It fills itself with its background color until something draws in it. It is destroyed when dropped, and stays on
/// the thread that made it, as only that thread can destroy it. One that a program that hangs draws in is left behind
/// then, hidden, as Windows would wait for that program.
#[derive(Debug)]
pub struct Popup {
    window: OwnedWindow,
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
        // SAFETY: this thread just made the window, and only the pop-up destroys it.
        let window = unsafe { OwnedWindow::new(handle) };
        Ok(Self { window })
    }

    /// The pop-up's handle.
    #[must_use]
    pub fn handle(&self) -> Hwnd {
        self.window.handle()
    }
}

/// A window of another library's that leaves the activation where it was, whatever is pressed in it.
struct Passive;

impl Subclass for Passive {
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        match message.id() {
            WM_MOUSEACTIVATE => MA_NOACTIVATE.cast_signed() as isize,
            // A finger or a pen.
            WM_POINTERACTIVATE => PA_NOACTIVATE.cast_signed() as isize,
            _ => next.pass(),
        }
    }

    fn destroyed(_: Hwnd) {}
}

/// Has `window`, one of the calling thread's that isn't shown yet, be as a pop-up is: without a taskbar button, and the
/// activation stays where it was when it is shown, pressed or uncovered.
///
/// # Errors
///
/// When the window isn't one of the calling thread's, or is gone.
pub fn keep_passive(window: Hwnd) -> Result<(), Refused> {
    subclass::add::<Passive>(window)?;
    window.leave_taskbar();
    window.set_tool(true);
    let passive = isize::try_from(WS_EX_NOACTIVATE.0).unwrap_or_default();
    // SAFETY: a window of this thread, and the index is a number.
    let style = unsafe { GetWindowLongPtrW(window.get(), GWL_EXSTYLE) };
    // SAFETY: as above.
    unsafe { SetWindowLongPtrW(window.get(), GWL_EXSTYLE, style | passive) };
    Ok(())
}

/// Has nothing be there of `window` but its `parts`, counted from the corner of its client area: the rest isn't drawn, and the
/// mouse goes to what is under it, another program's window too. Without parts nothing of it is there. It sends the window
/// messages.
///
/// # Errors
///
/// When Windows can't make the region, or the window is gone.
pub fn keep_only(window: Hwnd, parts: &[Rect]) -> Result<(), CallError> {
    // Windows counts from the corner of the whole window, which can have a frame that isn't seen.
    let (corner, frame) = (window.client_to_screen(Point::default())?, window.rect()?);
    let (x, y) = (corner.x - frame.left, corner.y - frame.top);
    let region = |part: Rect| {
        // SAFETY: four numbers. The region is this function's own until Windows takes it below, and is freed when dropped.
        let made = unsafe {
            Owned::new(CreateRectRgn(
                part.left + x,
                part.top + y,
                part.right + x,
                part.bottom + y,
            ))
        };
        if made.is_invalid() {
            Err(CallError::last("CreateRectRgn"))
        } else {
            Ok(made)
        }
    };
    let whole = region(Rect::default())?;
    for part in parts {
        let part = region(*part)?;
        // SAFETY: regions that are alive, and the first may be the one that is written.
        unsafe { CombineRgn(Some(*whole), Some(*whole), Some(*part), RGN_OR) };
    }
    // SAFETY: Windows checks the window handle, and the region is whole.
    if unsafe { SetWindowRgn(window.get(), Some(*whole), true) } == 0 {
        return Err(CallError::last("SetWindowRgn"));
    }
    // It is Windows' own now.
    let _: HRGN = Owned::into_raw(whole);
    Ok(())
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
    fn a_window_is_only_where_its_parts_are() {
        use windows::Win32::Graphics::Gdi::{GetWindowRgn, PtInRegion};
        let popup = Popup::new(None, off_screen(), 0).expect("a pop-up");
        let part = |left, right| Rect {
            left,
            top: 10,
            right,
            bottom: 60,
        };
        let there = |x| {
            // SAFETY: a region of the test's own, which `GetWindowRgn` writes, and the pop-up's window.
            unsafe {
                let region = Owned::new(CreateRectRgn(0, 0, 0, 0));
                GetWindowRgn(popup.handle().get(), *region);
                PtInRegion(*region, x, 30).as_bool()
            }
        };
        keep_only(popup.handle(), &[part(0, 50), part(100, 150)]).expect("two parts");
        assert_eq!([20, 70, 120, 200].map(there), [true, false, true, false]);
        keep_only(popup.handle(), &[]).expect("nothing");
        assert!(!there(20));
        let gone = popup.handle();
        drop(popup);
        assert!(keep_only(gone, &[]).is_err());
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
