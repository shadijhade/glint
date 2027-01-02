//! Windows: a handle to any window, its class, parent, owner, children, text, place, corners, marks and how it shows,
//! the window in front, a hook that hears which one comes there, and which processes may bring windows there, the
//! top-level windows in order, the monitors' work areas, and the classes of windows of our own and the files dropped on
//! them.

use crate::error::{CallError, Named};
use crate::text::wide;
use glint_num::size_u32;
use std::any::TypeId;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString, c_void};
use std::marker::PhantomData;
use std::ops::ControlFlow;
use std::os::windows::ffi::OsStringExt;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{COLORREF, HANDLE, HMODULE, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_CLOAKED, DWMWA_COLOR_DEFAULT, DWMWA_COLOR_NONE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
    DwmGetWindowAttribute, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE, RedrawWindow, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, IsWindowEnabled, ReleaseCapture, SetFocus, VK_LBUTTON,
};
#[cfg(any(test, feature = "test-support"))]
use windows::Win32::UI::WindowsAndMessaging::GetLayeredWindowAttributes;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyWindow, EVENT_SYSTEM_FOREGROUND, EnumChildWindows, EnumWindows, FindWindowExW,
    GA_PARENT, GW_HWNDNEXT, GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GWLP_HWNDPARENT, GetAncestor, GetClassNameW,
    GetClientRect, GetDlgCtrlID, GetDlgItem, GetForegroundWindow, GetLastActivePopup, GetPropW, GetShellWindow,
    GetWindow, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId,
    HTCAPTION, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
    LWA_ALPHA, LoadCursorW, MONITORINFOF_PRIMARY, OBJID_WINDOW, RegisterClassW, RemovePropW, SC_MOVE,
    SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SW_SHOWNA, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SendMessageTimeoutW, SendMessageW, SetForegroundWindow,
    SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow,
    ShowWindowAsync, WINDOW_EX_STYLE, WINDOWPLACEMENT, WINEVENT_OUTOFCONTEXT, WM_GETTEXT, WM_GETTEXTLENGTH, WM_NULL,
    WM_SETTEXT, WM_SYSCOMMAND, WNDCLASSW, WNDPROC, WPF_RESTORETOMAXIMIZED, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_VISIBLE,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

mod changes;
pub mod drop;
mod of_program;

pub use changes::ChangeHook;
pub use of_program::of_program;

/// The most units of a window's text read, more than any path has.
pub const LONGEST_TEXT: usize = 0x1_0000;

/// How long another thread's window has to answer before its thread is taken to hang.
const ANSWER: Duration = Duration::from_millis(500);

/// A handle to a window of this process or of another.
///
/// Windows looks the handle up on every call, so a handle whose window has closed, or a made-up one, makes the call
/// fail rather than reach freed memory. That is why the methods here are safe whatever the handle.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Hwnd(isize);

impl Hwnd {
    /// The handle that `raw` stands for, as other libraries pass handles.
    #[must_use]
    pub fn from_raw(raw: isize) -> Self {
        Self(raw)
    }

    /// The handle as windows-rs takes it.
    pub(crate) fn get(self) -> HWND {
        HWND(self.0 as *mut c_void)
    }

    /// The handle as a number, as other libraries take handles.
    #[must_use]
    pub fn raw(self) -> isize {
        self.0
    }

    /// Whether the handle has a window.
    #[must_use]
    pub fn is_window(self) -> bool {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { IsWindow(Some(self.get())) }.as_bool()
    }

    /// Whether the window and its parents have the `WS_VISIBLE` style. False for a handle with no window.
    #[must_use]
    pub fn is_visible(self) -> bool {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { IsWindowVisible(self.get()) }.as_bool()
    }

    /// Whether the window's program hasn't looked for a message for five seconds, which Windows calls "Not Responding".
    /// False for a handle with no window.
    #[must_use]
    pub fn is_hung(self) -> bool {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { IsHungAppWindow(self.get()) }.as_bool()
    }

    /// Whether the window takes the mouse and the keyboard, which one waiting for its dialog doesn't. False for a handle
    /// with no window.
    #[must_use]
    pub fn is_enabled(self) -> bool {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { IsWindowEnabled(self.get()) }.as_bool()
    }

    /// Has the window take the mouse and the keyboard again, while the dialog that it waits for is still open.
    pub fn enable(self) {
        // SAFETY: Windows checks the handle; the rest is a yes. The result says how the window was before.
        let _ = unsafe { EnableWindow(self.get(), true) };
    }

    /// Whether the window stays above every window that isn't topmost too, as a screenshot tool's layer over the screen
    /// does. False for a handle with no window.
    #[must_use]
    pub fn is_topmost(self) -> bool {
        let topmost = isize::try_from(WS_EX_TOPMOST.0).unwrap_or_default();
        // SAFETY: Windows checks the handle, and the index is a number. Zero is also what a handle with no window gives.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_EXSTYLE) };
        style & topmost != 0
    }

    /// Whether the window is minimized. False for a handle with no window.
    #[must_use]
    pub fn is_minimized(self) -> bool {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { IsIconic(self.get()) }.as_bool()
    }

    /// The window's dots per inch, 96 at a scale of 100 %. Zero for a handle with no window.
    #[must_use]
    pub fn dpi(self) -> u32 {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { GetDpiForWindow(self.get()) }
    }

    /// Whether the calling thread made the window. False for a handle with no window.
    pub(crate) fn is_on_this_thread(self) -> bool {
        // SAFETY: Windows checks the handle, and the process id isn't asked for.
        let thread = unsafe { GetWindowThreadProcessId(self.get(), None) };
        // SAFETY: no arguments.
        thread != 0 && thread == unsafe { GetCurrentThreadId() }
    }

    /// The window's rectangle on the screen, its frame included.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    pub fn rect(self) -> Result<Rect, CallError> {
        let mut rect = RECT::default();
        // SAFETY: Windows checks the handle, and `rect` is a local the call writes.
        unsafe { GetWindowRect(self.get(), &raw mut rect) }.named("GetWindowRect")?;
        Ok(rect.into())
    }

    /// The width and the height of the window's client area, which its frame isn't part of.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    pub fn client_size(self) -> Result<(i32, i32), CallError> {
        let mut rect = RECT::default();
        // SAFETY: Windows checks the handle, and `rect` is a local the call writes.
        unsafe { GetClientRect(self.get(), &raw mut rect) }.named("GetClientRect")?;
        // Its left and top are always 0.
        Ok((rect.right, rect.bottom))
    }

    /// Where `point` of the window's client area is on the screen.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    pub fn client_to_screen(self, point: Point) -> Result<Point, CallError> {
        let mut point = POINT::from(point);
        // SAFETY: Windows checks the handle, and `point` is a local the call reads and writes.
        unsafe { ClientToScreen(self.get(), &raw mut point) }
            .ok()
            .named("ClientToScreen")?;
        Ok(point.into())
    }

    /// Where `point` on the screen is from the corner of the window's client area.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    pub fn screen_to_client(self, point: Point) -> Result<Point, CallError> {
        let mut point = POINT::from(point);
        // SAFETY: Windows checks the handle, and `point` is a local the call reads and writes.
        unsafe { ScreenToClient(self.get(), &raw mut point) }
            .ok()
            .named("ScreenToClient")?;
        Ok(point.into())
    }

    /// Where the window goes when it is neither minimized nor maximized, and whether it is maximized.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    pub fn placement(self) -> Result<Placement, CallError> {
        let placement = self.raw_placement()?;
        let show = placement.showCmd;
        let restores_maximized = placement.flags.0 & WPF_RESTORETOMAXIMIZED.0 != 0;
        Ok(Placement {
            normal: placement.rcNormalPosition.into(),
            maximized: show == SW_SHOWMAXIMIZED.0.cast_unsigned()
                || (show == SW_SHOWMINIMIZED.0.cast_unsigned() && restores_maximized),
        })
    }

    /// Moves the window's normal place to `normal`, in workspace coordinates, and shows it as `show`. The rest of its
    /// placement stays as it is.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the placement.
    pub fn set_normal_place(self, normal: Rect, show: Show) -> Result<(), CallError> {
        let mut placement = self.raw_placement()?;
        placement.showCmd = show.command().0.cast_unsigned();
        placement.rcNormalPosition = normal.into();
        // SAFETY: Windows checks the handle, and `placement` is a whole WINDOWPLACEMENT with its length set.
        unsafe { SetWindowPlacement(self.get(), &raw const placement) }.named("SetWindowPlacement")
    }

    /// The window's placement as Windows keeps it.
    ///
    /// # Errors
    ///
    /// When the handle has no window.
    fn raw_placement(self) -> Result<WINDOWPLACEMENT, CallError> {
        let mut placement = WINDOWPLACEMENT {
            length: size_u32::<WINDOWPLACEMENT>(),
            ..Default::default()
        };
        // SAFETY: Windows checks the handle, and `placement` is a local with its length set, which the call writes.
        unsafe { GetWindowPlacement(self.get(), &raw mut placement) }.named("GetWindowPlacement")?;
        Ok(placement)
    }

    /// The work area of the monitor the window is on, or of the nearest one.
    ///
    /// # Errors
    ///
    /// When Windows can't describe the monitor.
    pub fn monitor_work_area(self) -> Result<Rect, CallError> {
        self.monitor().map(|info| info.rcWork.into())
    }

    /// The whole rectangle of the monitor the window is on, or of the nearest one, the taskbar's part included.
    ///
    /// # Errors
    ///
    /// When Windows can't describe the monitor.
    pub fn monitor_area(self) -> Result<Rect, CallError> {
        self.monitor().map(|info| info.rcMonitor.into())
    }

    /// The rectangle, work area and flags of the monitor the window is on, or of the nearest one.
    ///
    /// # Errors
    ///
    /// When Windows can't describe the monitor.
    fn monitor(self) -> Result<MONITORINFO, CallError> {
        // SAFETY: Windows checks the handle, the only pointer-like argument.
        let monitor = unsafe { MonitorFromWindow(self.get(), MONITOR_DEFAULTTONEAREST) };
        monitor_info(monitor)
    }

    /// Moves and sizes the window to `rect` on the screen, without activating it or changing its Z order.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    pub fn move_to(self, rect: Rect) -> Result<(), CallError> {
        self.set_pos(rect, SET_WINDOW_POS_FLAGS(0))
    }

    /// Moves and sizes the window to `rect` on the screen and shows it, without activating it or changing its Z order.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    pub fn show_in(self, rect: Rect) -> Result<(), CallError> {
        self.set_pos(rect, SWP_SHOWWINDOW)
    }

    /// Moves the window's top left corner to `corner` on the screen, without activating it or changing its size or Z
    /// order.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    pub fn move_corner_to(self, corner: Point) -> Result<(), CallError> {
        self.set_corner(corner, SET_WINDOW_POS_FLAGS(0))
    }

    /// Moves the window's top left corner to `corner` on the screen and shows it, without activating it or changing its
    /// size or Z order.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    pub fn show_at(self, corner: Point) -> Result<(), CallError> {
        self.set_corner(corner, SWP_SHOWWINDOW)
    }

    /// Moves the window's top left corner to `corner` on the screen, with `flags` added to keeping its size and Z order
    /// and not activating it.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    fn set_corner(self, corner: Point, flags: SET_WINDOW_POS_FLAGS) -> Result<(), CallError> {
        // With SWP_NOSIZE the rectangle's size is never read.
        let at = Rect {
            left: corner.x,
            top: corner.y,
            right: corner.x,
            bottom: corner.y,
        };
        self.set_pos(at, SWP_NOSIZE | flags)
    }

    /// Moves the window to `rect` on the screen, with `flags` added to keeping its Z order and not activating it.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses the move.
    fn set_pos(self, rect: Rect, flags: SET_WINDOW_POS_FLAGS) -> Result<(), CallError> {
        let (width, height) = (
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        );
        // SAFETY: Windows checks the handle; the rest are numbers.
        unsafe {
            SetWindowPos(
                self.get(),
                None,
                rect.left,
                rect.top,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE | flags,
            )
        }
        .named("SetWindowPos")
    }

    /// Has Windows move the window with the pointer, whose button is down on it, as if that were on its title bar: it goes to
    /// another monitor and to the screen's edges as with that. Comes back once the button is up, and at once when it is.
    /// Not from within a message of the window's.
    pub fn move_with_pointer(self) {
        // SAFETY: no pointers go in. The state is as of the last message this thread took.
        let is_down = unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) } < 0;
        if !is_down {
            return;
        }
        // It fails only when this thread doesn't have the pointer.
        // SAFETY: nothing goes in.
        let _ = unsafe { ReleaseCapture() };
        let by_its_title = WPARAM((SC_MOVE | HTCAPTION) as usize);
        // SAFETY: Windows checks the handle, and the message has numbers alone.
        unsafe { SendMessageW(self.get(), WM_SYSCOMMAND, Some(by_its_title), None) };
    }

    /// Shows or hides the window.
    pub fn show(self, show: Show) {
        // SAFETY: Windows checks the handle; the command is a number. The result says whether the window was visible
        // before, not whether the call worked.
        let _ = unsafe { ShowWindow(self.get(), show.command()) };
    }

    /// Asks the thread that made the window to show or hide it, and doesn't wait until it has. The window is then the active
    /// one, or no longer, as when that thread does it by itself.
    pub fn show_soon(self, show: Show) {
        // SAFETY: Windows checks the handle; the command is a number. It fails only for a window that has gone.
        let _ = unsafe { ShowWindowAsync(self.get(), show.command()) };
    }

    /// Gives the window the keyboard focus. A window of another thread, or a handle with no window, is left as it is.
    pub fn focus(self) {
        // SAFETY: Windows checks the handle, the only argument. The result is the window that had the focus, which may
        // be none, so it doesn't say whether the call worked.
        let _ = unsafe { SetFocus(Some(self.get())) };
    }

    /// Brings the window to the front. Windows may refuse, as when another program is in front, and then flashes the
    /// window's taskbar button instead.
    pub fn bring_to_front(self) {
        // SAFETY: Windows checks the handle, the only argument.
        let _ = unsafe { SetForegroundWindow(self.get()) };
    }

    /// Asks for `corners`. A window without a title bar has square ones until it does.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows doesn't round windows' corners, as Windows 10 doesn't.
    pub fn set_corners(self, corners: Corners) -> Result<(), CallError> {
        let preference = match corners {
            Corners::Square => DWMWCP_DONOTROUND,
            Corners::Slight => DWMWCP_ROUNDSMALL,
            Corners::Round => DWMWCP_ROUND,
        };
        // SAFETY: Windows checks the handle, and the value is a DWM_WINDOW_CORNER_PREFERENCE, passed with its
        // size, that lives until the call returns.
        unsafe {
            DwmSetWindowAttribute(
                self.get(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const preference).cast(),
                size_u32::<DWM_WINDOW_CORNER_PREFERENCE>(),
            )
        }
        .named("DwmSetWindowAttribute")
    }

    /// Draws the line round the window as `edge` says.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows doesn't let a window say it, as Windows 10 doesn't.
    pub fn set_edge(self, edge: Edge) -> Result<(), CallError> {
        let color = match edge {
            Edge::Usual => DWMWA_COLOR_DEFAULT,
            Edge::None => DWMWA_COLOR_NONE,
            Edge::Color([red, green, blue]) => u32::from_le_bytes([red, green, blue, 0]),
        };
        // SAFETY: Windows checks the handle, and the value is a COLORREF, passed with its size, that lives until the call
        // returns.
        unsafe {
            DwmSetWindowAttribute(
                self.get(),
                DWMWA_BORDER_COLOR,
                (&raw const color).cast(),
                size_u32::<u32>(),
            )
        }
        .named("DwmSetWindowAttribute")
    }

    /// Has Windows draw for a `dark` window what it draws for this one, the material behind it above all.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows knows of no dark ones, as the first versions of Windows 10 don't.
    pub fn set_dark(self, dark: bool) -> Result<(), CallError> {
        let dark = BOOL::from(dark);
        // SAFETY: Windows checks the handle, and the value is a BOOL, passed with its size, that lives until the call returns.
        unsafe {
            DwmSetWindowAttribute(
                self.get(),
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_u32::<BOOL>(),
            )
        }
        .named("DwmSetWindowAttribute")
    }

    /// The id of the process that made the window. Zero for a handle with no window.
    #[must_use]
    pub fn process_id(self) -> u32 {
        let mut process = 0;
        // SAFETY: Windows checks the handle, and `process` is a local the call writes.
        unsafe { GetWindowThreadProcessId(self.get(), Some(&raw mut process)) };
        process
    }

    /// The id of the thread that made the window. Zero for a handle with no window.
    #[must_use]
    pub fn thread_id(self) -> u32 {
        // SAFETY: Windows checks the handle, and nothing is written.
        unsafe { GetWindowThreadProcessId(self.get(), None) }
    }

    /// The name of the window's class, such as `#32770` for a dialog box. Empty for a handle with no window.
    #[must_use]
    pub fn class_name(self) -> OsString {
        // A class name has at most 256 units, and the call adds a zero.
        let mut name = [0u16; 257];
        // SAFETY: Windows checks the handle, and the buffer goes as a slice with its length.
        let length = unsafe { GetClassNameW(self.get(), &mut name) };
        OsString::from_wide(name.get(..usize::try_from(length).unwrap_or(0)).unwrap_or_default())
    }

    /// The window's parent, which is the desktop window for a top-level window. `None` for a handle with no window.
    #[must_use]
    pub fn parent(self) -> Option<Hwnd> {
        // SAFETY: Windows checks the handle, and the flag is a number.
        let parent = unsafe { GetAncestor(self.get(), GA_PARENT) };
        (!parent.0.is_null()).then(|| parent.into())
    }

    /// Whether the window, which is in another, is shown there. That one may be hidden itself. False for a handle with no
    /// window.
    #[must_use]
    pub fn is_shown_in_parent(self) -> bool {
        // SAFETY: Windows checks the handle, and the index is a number. Zero is what a handle with no window gives.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_STYLE) };
        style & isize::try_from(WS_VISIBLE.0).unwrap_or_default() != 0
    }

    /// The window that owns this one, as a program's window owns its dialog boxes. `None` for a window with no owner, and
    /// for a handle with no window.
    #[must_use]
    pub fn owner(self) -> Option<Hwnd> {
        // SAFETY: Windows checks the handle, and the relation is a number.
        unsafe { GetWindow(self.get(), GW_OWNER) }.ok().map(Hwnd::from)
    }

    /// The one of this window and those it owns that was in front last, such as the dialog box it waits for. The window
    /// itself when it owns none, and for a handle with no window.
    #[must_use]
    pub fn last_in_front(self) -> Hwnd {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { GetLastActivePopup(self.get()) }.into()
    }

    /// Whether the window has a button on the taskbar, by the rules Windows has for it: it is visible, on the virtual
    /// desktop that is shown, and neither a tool's nor owned by another window, unless it asks for a button. False for the
    /// desktop itself, which is a window of File Explorer's, and for a handle with no window.
    #[must_use]
    pub fn is_on_taskbar(self) -> bool {
        // SAFETY: no arguments.
        let desktop = unsafe { GetShellWindow() };
        if self.get() == desktop || !self.is_visible() || self.is_cloaked() {
            return false;
        }
        let has = |style: isize, flag: WINDOW_EX_STYLE| style & isize::try_from(flag.0).unwrap_or_default() != 0;
        // SAFETY: Windows checks the handle, and the index is a number. Zero is also what a handle with no window gives.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_EXSTYLE) };
        has(style, WS_EX_APPWINDOW)
            || !has(style, WS_EX_TOOLWINDOW) && !has(style, WS_EX_NOACTIVATE) && self.owner().is_none()
    }

    /// Whether Windows keeps the window from the screen though it has the `WS_VISIBLE` style, as it does with one on
    /// another virtual desktop and with a Store app that is suspended.
    fn is_cloaked(self) -> bool {
        let mut cloaked = 0_u32;
        // SAFETY: Windows checks the handle, and the value is a DWORD, passed with its size, that the call writes.
        let read =
            unsafe { DwmGetWindowAttribute(self.get(), DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_u32::<u32>()) };
        read.is_ok() && cloaked != 0
    }

    /// The number the control has in the dialog box it is in. Zero for one without, and for a handle with no window.
    #[must_use]
    pub fn control_id(self) -> i32 {
        // SAFETY: Windows checks the handle, the only argument.
        unsafe { GetDlgCtrlID(self.get()) }
    }

    /// Calls `each` with every child of the window, and the children of those, until it breaks.
    pub fn each_child<F: FnMut(Hwnd) -> ControlFlow<()>>(self, mut each: F) {
        // The call's result means nothing.
        // SAFETY: `visit::<F>` is given the address of `each`, which outlives the call, and nothing else uses it
        // meanwhile.
        let _ = unsafe { EnumChildWindows(Some(self.get()), Some(visit::<F>), LPARAM(&raw mut each as isize)) };
    }

    /// A window in this one that another thread than this one's made, such as the one that another program draws in.
    #[must_use]
    pub fn guest(self) -> Option<Hwnd> {
        let host = self.thread_id();
        let mut guest = None;
        self.each_child(|child| {
            if child.thread_id() == host {
                return ControlFlow::Continue(());
            }
            guest = Some(child);
            ControlFlow::Break(())
        });
        guest
    }

    /// Whether the window's thread takes a message within `timeout`. False for a handle with no window.
    #[must_use]
    pub fn answers_within(self, timeout: Duration) -> bool {
        // SAFETY: the message carries nothing.
        unsafe { self.send_within(WM_NULL, WPARAM(0), LPARAM(0), timeout) }.is_ok()
    }

    /// Has `owner` own the window, which is a top-level one, or nothing own it. Windows keeps a window above its owner,
    /// hides it with a minimized one, and destroys it with one that goes.
    ///
    /// The window then stands right above its owner, and is topmost when that one is, and only then. Windows sees to
    /// both for a window that is made with an owner, and when an owner comes to the front, becomes topmost or stops
    /// being it. A window that is given its owner later it leaves where it was: under the owner until that one next comes
    /// to the front (#75), and under a topmost one however often it is brought to the front itself (#85).
    pub fn set_owner(self, owner: Option<Hwnd>) {
        // SAFETY: Windows checks both handles. The result is the owner before, which may be none, so it doesn't say
        // whether the call worked.
        unsafe { SetWindowLongPtrW(self.get(), GWLP_HWNDPARENT, owner.map_or(0, Hwnd::raw)) };
        let topmost = owner.is_some_and(Hwnd::is_topmost);
        if topmost != self.is_topmost() {
            self.set_topmost(topmost);
        }
        if let Some(owner) = self.owner() {
            self.put_above(owner);
        }
    }

    /// Makes the window topmost, or no longer, without activating it. One that stops being topmost takes the windows
    /// that own it along, so it must have no topmost owner by then.
    fn set_topmost(self, topmost: bool) {
        let after = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // It fails only for a window that has gone.
        // SAFETY: Windows checks the handle; the rest are numbers, and with these flags the place and the size aren't
        // read.
        let _ = unsafe { SetWindowPos(self.get(), Some(after), 0, 0, 0, 0, keep) };
    }

    /// Puts the window above all that aren't topmost, also above that of the program in front, without activating it.
    pub fn raise(self) {
        // Windows moves a window of a program that isn't in front only so far as under the one that is. One that stops
        // being topmost stays above the rest.
        if !self.is_topmost() {
            self.set_topmost(true);
            self.set_topmost(false);
        }
    }

    /// Whether the window is right above `other` or right under it.
    #[must_use]
    pub fn is_next_to(self, other: Hwnd) -> bool {
        // SAFETY: Windows checks the handle, and the relation is a number.
        let is_there = |side| unsafe { GetWindow(other.get(), side) }.is_ok_and(|next| next == self.get());
        is_there(GW_HWNDPREV) || is_there(GW_HWNDNEXT)
    }

    /// Puts the window right above `other`, without activating it. What was above `other` stays above both.
    pub fn put_above(self, other: Hwnd) {
        // SAFETY: Windows checks the handle, and the relation is a number.
        let after = unsafe { GetWindow(other.get(), GW_HWNDPREV) }.unwrap_or(HWND_TOP);
        if after == self.get() {
            return;
        }
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // It fails only for a window that has gone.
        // SAFETY: Windows checks both handles; the rest are numbers, and with these flags the place and the size aren't
        // read.
        let _ = unsafe { SetWindowPos(self.get(), Some(after), 0, 0, 0, 0, keep) };
    }

    /// Puts the window right under `other`, without activating it.
    pub fn put_under(self, other: Hwnd) {
        let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        // It fails only for a window that has gone.
        // SAFETY: Windows checks both handles; the rest are numbers, and with these flags the place and the size aren't
        // read.
        let _ = unsafe { SetWindowPos(self.get(), Some(other.get()), 0, 0, 0, 0, keep) };
    }

    /// Takes away the button of its own that the window has in the taskbar when its style asks for one, also while
    /// another window owns it. For a window that isn't shown yet, as the taskbar looks at one when it comes.
    pub fn leave_taskbar(self) {
        // SAFETY: Windows checks the handle, and the index is a number. Zero is also what a window with no such style
        // has, and for a handle with no window neither call does anything.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_EXSTYLE) };
        let asks = isize::try_from(WS_EX_APPWINDOW.0).unwrap_or_default();
        // SAFETY: as above.
        unsafe { SetWindowLongPtrW(self.get(), GWL_EXSTYLE, style & !asks) };
    }

    /// Keeps the window off the taskbar and out of what Alt+Tab goes through, as a tool's window is, or no longer. For a
    /// window that isn't shown, as the taskbar looks at one when it comes.
    pub fn set_tool(self, tool: bool) {
        let flag = isize::try_from(WS_EX_TOOLWINDOW.0).unwrap_or_default();
        // SAFETY: Windows checks the handle, and the index is a number. Zero is also what a window with no such style
        // has, and for a handle with no window neither call does anything.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_EXSTYLE) };
        let wanted = if tool { style | flag } else { style & !flag };
        // SAFETY: as above.
        unsafe { SetWindowLongPtrW(self.get(), GWL_EXSTYLE, wanted) };
    }

    /// Shows nothing of the window, or all of it again. One that shows nothing keeps its place and works on, and what is
    /// under it gets the mouse. The window's thread hears of it, and this waits for that however long it takes.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses, as for a program that runs with more rights than this one.
    pub fn set_faded(self, faded: bool) -> Result<(), CallError> {
        // SAFETY: Windows checks the handle, and the index is a number. Zero is also what a window with no such style
        // has, and a handle with no window fails below.
        let style = unsafe { GetWindowLongPtrW(self.get(), GWL_EXSTYLE) };
        let layered = isize::try_from(WS_EX_LAYERED.0).unwrap_or_default();
        if faded {
            // SAFETY: Windows checks the handle; the rest are numbers. What it returns is the style before, which may be
            // zero, so it is the next call that says whether the window is layered.
            unsafe { SetWindowLongPtrW(self.get(), GWL_EXSTYLE, style | layered) };
            // SAFETY: as above.
            return unsafe { SetLayeredWindowAttributes(self.get(), COLORREF(0), 0, LWA_ALPHA) }
                .named("SetLayeredWindowAttributes");
        }
        // SAFETY: as above.
        unsafe { SetLayeredWindowAttributes(self.get(), COLORREF(0), u8::MAX, LWA_ALPHA) }
            .named("SetLayeredWindowAttributes")?;
        // SAFETY: as above.
        unsafe { SetWindowLongPtrW(self.get(), GWL_EXSTYLE, style & !layered) };
        // A window that stops being layered is drawn anew.
        let all = RDW_ERASE | RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN;
        // SAFETY: Windows checks the handle, and no rectangle or region is given.
        unsafe { RedrawWindow(Some(self.get()), None, None, all) }
            .ok()
            .named("RedrawWindow")
    }

    /// Whether nothing is shown of the window ([`set_faded`](Self::set_faded)).
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn is_faded(self) -> bool {
        let mut alpha = u8::MAX;
        // SAFETY: Windows checks the handle, and `alpha` is a local that the call writes.
        let read = unsafe { GetLayeredWindowAttributes(self.get(), None, Some(&raw mut alpha), None) };
        read.is_ok() && alpha == 0
    }

    /// The number kept with the window under `name`, by this program or another. `None` without one.
    #[must_use]
    pub fn mark(self, name: &str) -> Option<usize> {
        // SAFETY: Windows checks the handle, and the name is an `HSTRING` that lives until the call returns.
        let mark = unsafe { GetPropW(self.get(), &HSTRING::from(name)) };
        (!mark.0.is_null()).then(|| mark.0.addr())
    }

    /// Keeps `mark` with the window under `name`, for any program to read until the window goes. `None`, and zero, take
    /// it away.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows refuses, as for a program that runs with more rights than this one.
    pub fn set_mark(self, name: &str, mark: Option<usize>) -> Result<(), CallError> {
        let name = HSTRING::from(name);
        let Some(mark) = mark.filter(|&mark| mark != 0) else {
            // SAFETY: as below. It fails for a window without the mark, which is as it should be then.
            let _ = unsafe { RemovePropW(self.get(), &name) };
            return Ok(());
        };
        let mark = HANDLE(std::ptr::without_provenance_mut(mark));
        // SAFETY: Windows checks the handle, the name lives until the call returns, and the mark is only a number to
        // Windows.
        unsafe { SetPropW(self.get(), &name, Some(mark)) }.named("SetPropW")
    }

    /// The title of another program's window, as Windows keeps it, up to 511 units of it: this doesn't wait for the
    /// window's thread. Empty for a handle with no window.
    #[must_use]
    pub fn title(self) -> OsString {
        let mut title = [0u16; 512];
        // SAFETY: Windows checks the handle, and the buffer goes as a slice with its length.
        let length = unsafe { GetWindowTextW(self.get(), &mut title) };
        OsString::from_wide(title.get(..usize::try_from(length).unwrap_or(0)).unwrap_or_default())
    }

    /// The window's text, such as its title or what an edit field holds, up to [`LONGEST_TEXT`] units of it. Empty for
    /// a handle with no window.
    ///
    /// The window's thread answers, and this waits for it however long that takes.
    #[must_use]
    pub fn text(self) -> OsString {
        // SAFETY: Windows checks the handle, and the message carries no pointer.
        let length = unsafe { SendMessageW(self.get(), WM_GETTEXTLENGTH, None, None) }
            .0
            .max(0)
            .cast_unsigned()
            .min(LONGEST_TEXT);
        let mut text = vec![0u16; length + 1];
        // SAFETY: Windows checks the handle, and `text` has the units the message says and lives until the call
        // returns. Windows copies the text across for a window of another process.
        let copied = unsafe {
            SendMessageW(
                self.get(),
                WM_GETTEXT,
                Some(WPARAM(text.len())),
                Some(LPARAM(text.as_mut_ptr() as isize)),
            )
        };
        text.truncate(usize::try_from(copied.0).unwrap_or(0).min(length));
        OsString::from_wide(&text)
    }

    /// Sets the window's text, such as its title or what an edit field holds.
    ///
    /// The window's thread takes it, and this waits for it however long that takes.
    pub fn set_text(self, text: &OsStr) {
        let text = wide(text);
        // SAFETY: Windows checks the handle, and `text` ends in a zero and lives until the call returns. Windows copies
        // it across for a window of another process.
        unsafe { SendMessageW(self.get(), WM_SETTEXT, None, Some(LPARAM(text.as_ptr() as isize))) };
    }

    /// The window's text, up to `longest` units of it and never more than [`LONGEST_TEXT`], waiting up to `timeout`
    /// for the window to answer, and not at all once its thread is hung.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or the window's thread is hung or doesn't answer in time.
    pub fn text_within(self, longest: usize, timeout: Duration) -> Result<OsString, CallError> {
        let longest = longest.min(LONGEST_TEXT);
        let mut text = vec![0u16; longest + 1];
        let pointer = LPARAM(text.as_mut_ptr() as isize);
        // SAFETY: `text` has the units the message says, and is kept below while the window may still write to it.
        match unsafe { self.send_within(WM_GETTEXT, WPARAM(text.len()), pointer, timeout) } {
            Ok(copied) => {
                text.truncate(copied.min(longest));
                Ok(OsString::from_wide(&text))
            }
            Err(error) => {
                // A window of this process that answers late still writes to the buffer, so then it is never freed.
                if self.process_id() == std::process::id() {
                    std::mem::forget(text);
                }
                Err(error)
            }
        }
    }

    /// Sets the window's text, as [`set_text`](Self::set_text) does, waiting up to `timeout` for the window to take
    /// it, and not at all once its thread is hung.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or the window's thread is hung or doesn't answer in time.
    pub fn set_text_within(self, text: &OsStr, timeout: Duration) -> Result<(), CallError> {
        // SAFETY: the message takes a text that ends in a zero, and no other pointer.
        unsafe { self.send_text_within(WM_SETTEXT, WPARAM(0), text, timeout) }
    }

    /// Sends the window `message` with `text`, waiting up to `timeout` for the window to take it, and not at all once
    /// its thread is hung.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or the window's thread is hung or doesn't answer in time.
    ///
    /// # Safety
    ///
    /// The message's `LPARAM` must be a text that ends in a zero, which the window only reads, and `wparam` no pointer.
    pub(crate) unsafe fn send_text_within(
        self,
        message: u32,
        wparam: WPARAM,
        text: &OsStr,
        timeout: Duration,
    ) -> Result<(), CallError> {
        let text = wide(text);
        let pointer = LPARAM(text.as_ptr() as isize);
        // SAFETY: `text` ends in a zero, and is kept below while the window may still read it. The caller vouches for
        // the message.
        if let Err(error) = unsafe { self.send_within(message, wparam, pointer, timeout) } {
            // A window of this process that answers late still reads the text, so then it is never freed.
            if self.process_id() == std::process::id() {
                std::mem::forget(text);
            }
            return Err(error);
        }
        Ok(())
    }

    /// Sends the window `message`, waiting up to `timeout` for its answer, and not at all once its thread is hung.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or the window's thread is hung or doesn't answer in time.
    ///
    /// # Safety
    ///
    /// What `lparam` points to must be what the message takes, and must stay alive while the window may use it. A
    /// window of this process still handles the message after a timeout, so for one of those that is for good. Windows
    /// copies the data across for a window of another process, which can't use it once the call has returned.
    pub(crate) unsafe fn send_within(
        self,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        timeout: Duration,
    ) -> Result<usize, CallError> {
        let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        let mut answer = 0;
        // SAFETY: Windows checks the handle, and `answer` is a local the call writes. The caller vouches for `lparam`.
        let sent = unsafe {
            SendMessageTimeoutW(
                self.get(),
                message,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                milliseconds,
                Some(&raw mut answer),
            )
        };
        if sent.0 == 0 {
            return Err(CallError::last("SendMessageTimeoutW"));
        }
        Ok(answer)
    }

    /// The first window of the class `class` that isn't in another one, whichever program made it.
    #[must_use]
    pub fn of_class(class: &str) -> Option<Hwnd> {
        // SAFETY: the class is an `HSTRING` that lives until the call returns.
        let window = unsafe { FindWindowExW(None, None, &HSTRING::from(class), PCWSTR::null()) };
        window.ok().map(Hwnd::from)
    }

    /// The window's first child of the class `class`, such as `#32770` for the page of a wizard.
    #[must_use]
    pub fn first_child_of_class(self, class: &str) -> Option<Hwnd> {
        // SAFETY: Windows checks the handle, and the class is an `HSTRING` that lives until the call returns.
        let child = unsafe { FindWindowExW(Some(self.get()), None, &HSTRING::from(class), PCWSTR::null()) };
        child.ok().map(Hwnd::from)
    }

    /// The control with the id `id` in the dialog box this handle is to.
    #[must_use]
    pub fn dialog_item(self, id: i32) -> Option<Hwnd> {
        // SAFETY: Windows checks the handle, and the id is a number.
        unsafe { GetDlgItem(Some(self.get()), id) }.ok().map(Hwnd::from)
    }
}

impl From<HWND> for Hwnd {
    fn from(hwnd: HWND) -> Self {
        Self(hwnd.0 as isize)
    }
}

/// A rectangle in pixels: its left and top edges, and the right and bottom ones just past it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// The left edge.
    pub left: i32,
    /// The top edge.
    pub top: i32,
    /// The right edge, just past the last column.
    pub right: i32,
    /// The bottom edge, just past the last row.
    pub bottom: i32,
}

impl Rect {
    /// The width, negative when the edges are the wrong way round. An `i64`, so that no edges overflow it.
    #[must_use]
    pub fn width(&self) -> i64 {
        i64::from(self.right) - i64::from(self.left)
    }

    /// The height, negative when the edges are the wrong way round. An `i64`, so that no edges overflow it.
    #[must_use]
    pub fn height(&self) -> i64 {
        i64::from(self.bottom) - i64::from(self.top)
    }
}

impl From<RECT> for Rect {
    fn from(rect: RECT) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

impl From<Rect> for RECT {
    fn from(rect: Rect) -> Self {
        Self {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        }
    }
}

/// A point in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    /// Pixels from the left.
    pub x: i32,
    /// Pixels from the top.
    pub y: i32,
}

impl From<POINT> for Point {
    fn from(POINT { x, y }: POINT) -> Self {
        Self { x, y }
    }
}

impl From<Point> for POINT {
    fn from(Point { x, y }: Point) -> Self {
        Self { x, y }
    }
}

/// Where a window goes when it is neither minimized nor maximized, and whether it is maximized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The normal place, in workspace coordinates, which leave out the taskbar when it is at the top or the left.
    pub normal: Rect,
    /// The window is maximized, or minimized and comes back maximized.
    pub maximized: bool,
}

/// How round a window's corners are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
    /// Not at all.
    Square,
    /// As a tooltip's.
    Slight,
    /// As Windows 11 has its windows and its menus.
    Round,
}

/// The line that Windows 11 draws round a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The one every window has.
    Usual,
    /// None.
    None,
    /// One of this color: how much red, green and blue it has.
    Color([u8; 3]),
}

/// How a window is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// Hidden (`SW_HIDE`).
    Hidden,
    /// Shown as it was, maximized or not (`SW_SHOW`).
    AsItWas,
    /// Shown at its normal place, restored when minimized or maximized (`SW_SHOWNORMAL`).
    Normal,
    /// Shown maximized (`SW_SHOWMAXIMIZED`).
    Maximized,
    /// Shown as it was before it was minimized, maximized or not (`SW_RESTORE`).
    Restored,
    /// Shown as it was, behind the window in front, which keeps the keyboard (`SW_SHOWNA`).
    Behind,
    /// Shown as it was before it was minimized, behind the window in front, which keeps the keyboard
    /// (`SW_SHOWNOACTIVATE`).
    RestoredBehind,
}

impl Show {
    fn command(self) -> SHOW_WINDOW_CMD {
        match self {
            Self::Hidden => SW_HIDE,
            Self::AsItWas => SW_SHOW,
            Self::Normal => SW_SHOWNORMAL,
            Self::Maximized => SW_SHOWMAXIMIZED,
            Self::Restored => SW_RESTORE,
            Self::Behind => SW_SHOWNA,
            Self::RestoredBehind => SW_SHOWNOACTIVATE,
        }
    }
}

/// Lets process `process` bring a window to the front, as this process may while it is in front or was let. Windows
/// refuses otherwise, and nothing changes.
pub fn allow_to_front(process: u32) {
    // SAFETY: a number only.
    let _ = unsafe { AllowSetForegroundWindow(process) };
}

/// The window in front, which Windows sends the keyboard to. `None` while no window is, as for a moment while one is
/// being activated.
#[must_use]
pub fn foreground() -> Option<Hwnd> {
    // SAFETY: no arguments.
    let window = unsafe { GetForegroundWindow() };
    (!window.0.is_null()).then(|| window.into())
}

/// Hears which window comes to the front while it lives: Windows calls the function it was made with for each one, on
/// the thread that made it, while that thread waits for its messages. Only that thread can let the hook go, so this
/// stays there: it isn't `Send`.
#[derive(Debug)]
pub struct FrontHook {
    hook: HWINEVENTHOOK,
    _thread: PhantomData<*const ()>,
}

/// A front hook of this thread, and the function it calls.
struct FrontListener {
    /// The hook's handle, as an address.
    hook: usize,
    changed: fn(Hwnd),
}

thread_local! {
    /// The front hooks this thread has set.
    static FRONT_HOOKS: RefCell<Vec<FrontListener>> = const { RefCell::new(Vec::new()) };
}

impl FrontHook {
    /// Calls `changed` with each window that comes to the front, until this is dropped. `None` when Windows won't set
    /// the hook.
    #[must_use]
    pub fn new(changed: fn(Hwnd)) -> Option<Self> {
        // SAFETY: an out-of-context hook loads nothing into other processes. Windows calls `front_changed` on this
        // thread, while it waits for messages, until the hook is let go, on this thread too.
        let hook = unsafe {
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(front_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            )
        };
        if hook.0.is_null() {
            return None;
        }
        FRONT_HOOKS.with(|hooks| {
            hooks.borrow_mut().push(FrontListener {
                hook: hook.0.addr(),
                changed,
            });
        });
        Some(Self {
            hook,
            _thread: PhantomData,
        })
    }
}

impl Drop for FrontHook {
    fn drop(&mut self) {
        // SAFETY: the hook was set on this thread (the value isn't `Send`), and is let go once, here.
        let _ = unsafe { UnhookWinEvent(self.hook) };
        // On a thread that is ending, the list may be gone already.
        let _ = FRONT_HOOKS.try_with(|hooks| hooks.borrow_mut().retain(|each| each.hook != self.hook.0.addr()));
    }
}

/// Calls the function of `hook` with the window that came to the front. Windows calls this on the thread that set the
/// hook, while that thread waits for messages.
///
/// # Safety
///
/// Nothing beyond the call's: it reads its arguments by value.
unsafe extern "system" fn front_changed(
    hook: HWINEVENTHOOK,
    _event: u32,
    window: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    let changed = FRONT_HOOKS
        .try_with(|hooks| {
            let hooks = hooks.borrow();
            hooks
                .iter()
                .find(|each| each.hook == hook.0.addr())
                .map(|each| each.changed)
        })
        .ok()
        .flatten();
    // Called once the list is let go, as `changed` may make or drop a hook.
    if let Some(changed) = changed {
        changed(window.into());
    }
}

/// A window the calling thread made, destroyed when dropped. Only the thread that made a window can destroy it, so this
/// stays on that thread: it isn't `Send`.
///
/// One that another program's window is in, when that program hangs, is left behind instead, hidden and with no owner,
/// until this program ends. Windows waits for the thread of every window in it before it destroys one, with no limit, so
/// a hung program would take this thread with it.
#[derive(Debug)]
pub(crate) struct OwnedWindow {
    handle: Hwnd,
    _thread: PhantomData<*const ()>,
}

impl OwnedWindow {
    /// Owns `handle`, a window the calling thread made.
    ///
    /// # Safety
    ///
    /// The calling thread made the window at `handle`, and nothing else destroys it.
    pub(crate) unsafe fn new(handle: HWND) -> Self {
        Self {
            handle: handle.into(),
            _thread: PhantomData,
        }
    }

    /// The window's handle.
    pub(crate) fn handle(&self) -> Hwnd {
        self.handle
    }
}

impl Drop for OwnedWindow {
    fn drop(&mut self) {
        if self.handle.guest().is_some_and(|guest| !guest.answers_within(ANSWER)) {
            self.handle.show(Show::Hidden);
            self.handle.set_owner(None);
            return;
        }
        // SAFETY: a window the calling thread made and only this destroys (as `new` requires), destroyed on that
        // thread, as the value isn't `Send`. A window whose owner was destroyed first is gone already, and then the
        // call fails.
        let _ = unsafe { DestroyWindow(self.handle.get()) };
    }
}

/// Registers window class `class` in the program's module for the windows of `Owner`, with `procedure` and the arrow
/// cursor, and returns the module. A class registered for `Owner` before is left as it is.
///
/// # Errors
///
/// When Windows won't register the class, as `ERROR_CLASS_ALREADY_EXISTS` when the class was registered for another
/// type or by other code.
///
/// # Safety
///
/// `procedure` must be sound for Windows to call with any message for a window of the class.
pub(crate) unsafe fn register_class<Owner: 'static>(class: &HSTRING, procedure: WNDPROC) -> Result<HMODULE, CallError> {
    // Each class registered here, with the type it was registered for. Process-wide, as the module's classes are.
    static OWNERS: Mutex<BTreeMap<Vec<u16>, TypeId>> = Mutex::new(BTreeMap::new());
    // SAFETY: no arguments. The handle of the program's own module is never released.
    let module = unsafe { GetModuleHandleW(None) }.named("GetModuleHandleW")?;
    let mut owners = OWNERS.lock().unwrap_or_else(PoisonError::into_inner);
    // Windows ignores case in class names. Glint's are ASCII, so folding ASCII case is enough.
    let name: Vec<u16> = class
        .iter()
        .map(|&unit| u8::try_from(unit).map_or(unit, |byte| u16::from(byte.to_ascii_lowercase())))
        .collect();
    if owners.get(&name) == Some(&TypeId::of::<Owner>()) {
        return Ok(module);
    }
    // SAFETY: a cursor of the system's, which is never released. Without it the pointer keeps the shape it had.
    let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }.unwrap_or_default();
    let definition = WNDCLASSW {
        lpfnWndProc: procedure,
        hInstance: module.into(),
        hCursor: cursor,
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    };
    // SAFETY: a whole class definition, whose name lives until the call returns. The caller vouches for the procedure.
    if unsafe { RegisterClassW(&raw const definition) } == 0 {
        return Err(CallError::last("RegisterClassW"));
    }
    owners.insert(name, TypeId::of::<Owner>());
    Ok(module)
}

/// The monitors' work areas, which leave out the taskbar and docked bars, the primary monitor's first.
#[must_use]
pub fn monitors() -> Vec<Rect> {
    let mut found: Vec<(bool, Rect)> = Vec::new();
    // SAFETY: `collect` is given the address of `found`, which outlives the call, and nothing else uses it meanwhile.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(collect), LPARAM(&raw mut found as isize)) };
    found.sort_by_key(|&(primary, _)| !primary);
    found.into_iter().map(|(_, rect)| rect).collect()
}

/// Keeps a monitor's work area, and whether it is the primary one, in the `Vec<(bool, Rect)>` at `data`.
///
/// # Safety
///
/// `data` must be the address of a live `Vec<(bool, Rect)>` that nothing else uses while this runs.
unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    // SAFETY: the caller vouches for `data` (see above).
    let found = unsafe { &mut *(data.0 as *mut Vec<(bool, Rect)>) };
    if let Ok(info) = monitor_info(monitor) {
        found.push((info.dwFlags & MONITORINFOF_PRIMARY != 0, info.rcWork.into()));
    }
    true.into()
}

/// Calls `each` with every top-level window, the highest first, until it breaks.
pub fn each_top_level<F: FnMut(Hwnd) -> ControlFlow<()>>(mut each: F) {
    // The call also fails when `each` breaks, so its result isn't a failure to report.
    // SAFETY: `visit::<F>` is given the address of `each`, which outlives the call, and nothing else uses it meanwhile.
    let _ = unsafe { EnumWindows(Some(visit::<F>), LPARAM(&raw mut each as isize)) };
}

/// Calls the `F` at `each` with `window`, and goes on to the next window while it continues.
///
/// # Safety
///
/// `each` must be the address of a live `F` that nothing else uses while this runs.
unsafe extern "system" fn visit<F: FnMut(Hwnd) -> ControlFlow<()>>(window: HWND, each: LPARAM) -> BOOL {
    // SAFETY: the caller vouches for `each` (see above).
    let each = unsafe { &mut *(each.0 as *mut F) };
    each(window.into()).is_continue().into()
}

/// A monitor's rectangle, work area and flags.
///
/// # Errors
///
/// When the handle has no monitor.
fn monitor_info(monitor: HMONITOR) -> Result<MONITORINFO, CallError> {
    let mut info = MONITORINFO {
        cbSize: size_u32::<MONITORINFO>(),
        ..Default::default()
    };
    // SAFETY: Windows checks the monitor handle, and `info` is a local with its size set, which the call writes.
    unsafe { GetMonitorInfoW(monitor, &raw mut info) }
        .ok()
        .named("GetMonitorInfoW")?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GWL_ID, GetDesktopWindow, GetTopWindow, WS_CHILD, WS_POPUP,
    };
    use windows::core::w;

    /// A top-level window that is never shown, destroyed at the end of the test.
    struct Hidden(Hwnd);

    impl Hidden {
        fn new() -> Self {
            Self::made(WINDOW_EX_STYLE::default(), None)
        }

        /// One that stays above every window that isn't topmost too.
        fn topmost() -> Self {
            Self::made(WS_EX_TOPMOST, None)
        }

        /// A window that `owner` owns, as a program's window owns its dialog boxes.
        fn owned_by(owner: Hwnd) -> Self {
            Self::made(WINDOW_EX_STYLE::default(), Some(owner))
        }

        fn made(style: WINDOW_EX_STYLE, owner: Option<Hwnd>) -> Self {
            // SAFETY: a window of a system class, with static strings and no creation data. Windows checks the owner.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW | style,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    100,
                    100,
                    owner.map(Hwnd::get),
                    None,
                    None,
                    None,
                )
            }
            .expect("Windows makes a hidden window");
            Self(hwnd.into())
        }

        /// A child window of `parent`, of the same class.
        fn child_of(parent: Hwnd) -> Self {
            // SAFETY: a window of a system class, with static strings and no creation data, in a window of this
            // thread.
            let hwnd = unsafe {
                CreateWindowExW(
                    WINDOW_EX_STYLE::default(),
                    w!("STATIC"),
                    w!(""),
                    WS_CHILD,
                    0,
                    0,
                    10,
                    10,
                    Some(parent.get()),
                    None,
                    None,
                    None,
                )
            }
            .expect("Windows makes a child window");
            Self(hwnd.into())
        }
    }

    /// A thread that puts a window in `host` and then handles no message until the test is done with it.
    struct Hung {
        let_go: Option<std::sync::mpsc::Sender<()>>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl Hung {
        fn inside(host: Hwnd) -> Self {
            let (made, wait) = std::sync::mpsc::channel();
            let (let_go, held) = std::sync::mpsc::channel::<()>();
            let thread = std::thread::spawn(move || {
                let window = Hidden::child_of(host);
                made.send(()).expect("the test waits");
                // It ends when the test drops the sender.
                let _ = held.recv();
                drop(window);
            });
            // Making a window in another thread's sends that one messages, which it handles meanwhile.
            while wait.try_recv().is_err() {
                crate::message::pump();
                std::thread::sleep(Duration::from_millis(1));
            }
            Self {
                let_go: Some(let_go),
                thread: Some(thread),
            }
        }
    }

    impl Drop for Hung {
        fn drop(&mut self) {
            drop(self.let_go.take());
            let Some(thread) = self.thread.take() else { return };
            // Its window's going sends the host's thread messages too.
            while !thread.is_finished() {
                crate::message::pump();
                std::thread::sleep(Duration::from_millis(1));
            }
            thread.join().expect("the thread finishes");
        }
    }

    /// A window of this thread's, as [`Popup`](crate::popup::Popup) makes them.
    fn owned(owner: Option<Hwnd>) -> OwnedWindow {
        let hidden = std::mem::ManuallyDrop::new(Hidden::new());
        hidden.0.set_owner(owner);
        // SAFETY: a window this thread just made, which nothing else destroys.
        unsafe { OwnedWindow::new(hidden.0.get()) }
    }

    #[test]
    fn a_window_that_waits_for_its_dialog_takes_input_again() {
        let window = Hidden::new();
        assert!(window.0.is_enabled());
        // As a dialog does with its owner.
        // SAFETY: the window is this test's, and the rest is a no.
        let _ = unsafe { EnableWindow(window.0.get(), false) };
        assert!(!window.0.is_enabled());
        window.0.enable();
        assert!(window.0.is_enabled());
    }

    /// On the desktop that everyone shares, the windows of other tests and programs come in between.
    #[test]
    fn the_order_of_windows_on_a_desktop_of_their_own() {
        for test in [
            "a_window_is_next_to_the_one_that_it_is_put_above_or_under",
            "a_window_stands_right_above_the_owner_it_is_given",
        ] {
            crate::desktop::unseen(&format!("window::tests::{test}"));
        }
    }

    #[test]
    #[ignore = "a test above runs it in a process on a desktop that nobody sees"]
    fn a_window_is_next_to_the_one_that_it_is_put_above_or_under() {
        let (window, other) = (Hidden::new(), Hidden::new());
        // Windows puts nothing above all others for a program that isn't in front, so there is one that stays above both.
        let _first = Hidden::new();
        // Others have windows on this desktop too, such as the console of this process, and can come in between the two. They
        // say then that they aren't neighbors.
        let stand = |[high, low]: [Hwnd; 2]| {
            let all = every_window();
            let place = |window: Hwnd| all.iter().position(|one| *one == window).expect("it is there");
            let are_neighbors = place(high) + 1 == place(low);
            place(high) < place(low) && [high.is_next_to(low), low.is_next_to(high)] == [are_neighbors; 2]
        };
        // Another window can come just as one is put in its place, so it has a second to get there.
        let comes = |put: fn(Hwnd, Hwnd), order: [Hwnd; 2]| {
            let is_there = (0..100).any(|_| {
                put(window.0, other.0);
                stand(order) || {
                    std::thread::sleep(Duration::from_millis(10));
                    false
                }
            });
            let named = |one: Hwnd| {
                (
                    one.raw(),
                    one.class_name(),
                    one.owner().map(Hwnd::raw),
                    one.is_topmost(),
                )
            };
            let all: Vec<_> = every_window().into_iter().map(named).collect();
            assert!(is_there, "{order:?} isn't the order of {all:#?}");
        };
        for _ in 0..2 {
            comes(Hwnd::put_above, [window.0, other.0]);
            comes(Hwnd::put_under, [other.0, window.0]);
        }
        window.0.put_under(Hwnd::from_raw(0x7FFF_0000));
        assert!(stand([other.0, window.0]) && !window.0.is_next_to(Hwnd::from_raw(0x7FFF_0000)));
    }

    #[test]
    fn a_window_kept_passive_leaves_the_activation_where_it_was() {
        use windows::Win32::UI::WindowsAndMessaging::{HTCLIENT, MA_NOACTIVATE, WM_LBUTTONDOWN, WM_MOUSEACTIVATE};

        let hidden = Hidden::new();
        let window = hidden.0;
        let press = isize::try_from(HTCLIENT | (WM_LBUTTONDOWN << 16)).expect("two halves");
        let pressed = || {
            let (whose, press) = (WPARAM(window.raw().unsigned_abs()), LPARAM(press));
            // SAFETY: a window of this test's own, and the message carries the window, the place and the press as numbers.
            let answer = unsafe { SendMessageW(window.get(), WM_MOUSEACTIVATE, Some(whose), Some(press)) };
            u32::try_from(answer.0)
        };
        // SAFETY: a window of this test's, and a number.
        let style = || unsafe { GetWindowLongPtrW(window.get(), GWL_EXSTYLE) };
        let before = style();
        let flag = |flag: WINDOW_EX_STYLE| isize::try_from(flag.0).expect("a style");
        // As GPUI makes its windows.
        // SAFETY: as above.
        unsafe { SetWindowLongPtrW(window.get(), GWL_EXSTYLE, before | flag(WS_EX_APPWINDOW)) };
        assert_ne!(pressed(), Ok(MA_NOACTIVATE));
        crate::popup::keep_passive(window).expect("a window of this thread's");
        assert_eq!(pressed(), Ok(MA_NOACTIVATE));
        assert_eq!(style(), before | flag(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW));
        assert!(crate::popup::keep_passive(Hwnd::from_raw(0x7FFF_0000)).is_err());
    }

    #[test]
    fn a_window_is_destroyed_when_dropped() {
        let window = owned(None);
        let handle = window.handle();
        let _child = Hidden::child_of(handle);
        assert_eq!(handle.guest(), None, "a child of this thread's is no guest");
        drop(window);
        assert!(!handle.is_window());
    }

    #[test]
    fn a_window_that_holds_one_of_a_hung_thread_is_left_behind_rather_than_waited_for() {
        let owner = Hidden::new();
        let window = owned(Some(owner.0));
        let handle = window.handle();
        let hung = Hung::inside(handle);
        let guest = handle.guest().expect("the other thread's window is in it");
        assert!(!guest.answers_within(Duration::from_millis(20)));

        let started = std::time::Instant::now();
        drop(window);
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
        assert!(handle.is_window() && !handle.is_visible());
        // Nor does it go with its owner, whose end would then wait for the hung thread.
        drop(owner);
        assert!(handle.is_window());
        drop(hung);
        // SAFETY: a window this thread made, which nothing else destroys any more.
        unsafe { DestroyWindow(handle.get()) }.expect("the window goes once nothing hangs in it");
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            // SAFETY: the window was made on this thread by `new`.
            let _ = unsafe { DestroyWindow(self.0.get()) };
        }
    }

    #[test]
    fn the_primary_monitor_comes_first() {
        let monitors = monitors();
        // SAFETY: no pointers; MONITOR_DEFAULTTOPRIMARY always names a monitor.
        let primary = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
        let work = monitor_info(primary).expect("the primary monitor").rcWork;
        assert_eq!(monitors.first(), Some(&Rect::from(work)));
    }

    #[test]
    fn a_hidden_window_takes_a_normal_place_and_stays_hidden() {
        let window = Hidden::new();
        // Multiples of 4 stay whole at 125%, 150% and 175%, as this process isn't DPI aware.
        let normal = Rect {
            left: 40,
            top: 32,
            right: 340,
            bottom: 232,
        };
        window.0.set_normal_place(normal, Show::Hidden).expect("a placement");
        assert_eq!(
            window.0.placement().ok(),
            Some(Placement {
                normal,
                maximized: false
            })
        );
        assert!(!window.0.is_visible());
        let moved = Rect {
            left: 48,
            top: 60,
            right: 248,
            bottom: 160,
        };
        window.0.move_to(moved).expect("a move");
        assert_eq!(window.0.rect().ok(), Some(moved));
        assert_eq!(
            window.0.client_to_screen(Point { x: 4, y: 8 }).ok(),
            Some(Point { x: 52, y: 68 }),
            "a window without a frame has its client area at its corner"
        );
        assert_eq!(
            window.0.screen_to_client(Point { x: 52, y: 68 }).ok(),
            Some(Point { x: 4, y: 8 })
        );
        window.0.move_corner_to(Point { x: 80, y: 100 }).expect("a move");
        assert_eq!(
            window.0.rect().ok(),
            Some(Rect {
                left: 80,
                top: 100,
                right: 280,
                bottom: 200
            }),
            "the window keeps its size"
        );
        assert!(!window.0.is_visible());
        assert!(window.0.is_window());
        assert!(!window.0.is_minimized());
        let area = window.0.monitor_area().expect("the monitor's rectangle");
        let work = window.0.monitor_work_area().expect("the monitor's work area");
        assert!(
            area.left <= work.left && area.top <= work.top && work.right <= area.right && work.bottom <= area.bottom,
            "the work area lies inside the monitor"
        );
        assert_ne!(foreground(), Some(window.0), "a window never shown isn't in front");
    }

    #[test]
    fn a_windows_corners_and_edge_can_be_chosen_from_windows_11_on() {
        let window = Hidden::new();
        // 22000 is the first build of Windows 11.
        let windows_11 = crate::system_information::windows_build().is_ok_and(|build| build >= 22000);
        for corners in [Corners::Square, Corners::Slight, Corners::Round] {
            assert_eq!(window.0.set_corners(corners).is_ok(), windows_11, "{corners:?}");
        }
        for edge in [Edge::None, Edge::Color([255, 128, 0]), Edge::Usual] {
            assert_eq!(window.0.set_edge(edge).is_ok(), windows_11, "{edge:?}");
        }
        for dark in [true, false] {
            assert!(!windows_11 || window.0.set_dark(dark).is_ok());
        }
    }

    #[test]
    fn a_window_belongs_to_the_thread_that_made_it_and_has_a_scale() {
        let window = Hidden::new();
        assert!(window.0.is_on_this_thread());
        let handle = window.0;
        let elsewhere = std::thread::spawn(move || handle.is_on_this_thread())
            .join()
            .expect("the other thread");
        assert!(!elsewhere);
        assert!(window.0.dpi() >= 96);
        assert_eq!(window.0.process_id(), std::process::id());
    }

    #[test]
    fn top_level_windows_are_walked_until_the_walk_breaks() {
        let window = Hidden::new();
        let mut found = false;
        each_top_level(|each| {
            found |= each == window.0;
            ControlFlow::Continue(())
        });
        assert!(found, "a hidden window is a top-level window too");
        let mut seen = 0;
        each_top_level(|_| {
            seen += 1;
            ControlFlow::Break(())
        });
        assert_eq!(seen, 1);
    }

    #[test]
    fn a_handle_without_a_window_fails_each_call() {
        let nothing = Hwnd::from_raw(0x7FFF_0000);
        assert!(!nothing.is_window());
        assert!(!nothing.is_visible());
        assert!(!nothing.is_minimized());
        assert!(!nothing.is_on_this_thread());
        assert_eq!(nothing.dpi(), 0);
        assert_eq!(nothing.process_id(), 0);
        assert!(nothing.rect().is_err());
        assert!(nothing.client_size().is_err());
        assert!(nothing.client_to_screen(Point::default()).is_err());
        assert!(nothing.screen_to_client(Point::default()).is_err());
        assert!(nothing.placement().is_err());
        assert!(nothing.move_to(Rect::default()).is_err());
        assert!(nothing.show_in(Rect::default()).is_err());
        assert!(nothing.show_at(Point::default()).is_err());
        assert!(nothing.move_corner_to(Point::default()).is_err());
        assert!(nothing.set_corners(Corners::Round).is_err());
        assert!(nothing.set_edge(Edge::Usual).is_err());
        assert!(nothing.set_dark(true).is_err());
        nothing.show(Show::Hidden);
        nothing.focus();
        nothing.bring_to_front();
        assert_eq!(nothing.class_name(), "");
        assert_eq!(nothing.parent(), None);
        assert_eq!(nothing.text(), "");
        nothing.set_text(OsStr::new("nothing"));
    }

    #[test]
    fn a_window_has_its_class_its_parent_its_children_and_its_text() {
        let window = Hidden::new();
        assert!(window.0.class_name().eq_ignore_ascii_case("Static"));
        // SAFETY: no arguments.
        let desktop = Hwnd::from(unsafe { GetDesktopWindow() });
        assert_eq!(window.0.parent(), Some(desktop), "a top-level window");
        assert_eq!(window.0.text(), "");
        window.0.set_text(OsStr::new("held"));
        assert_eq!(window.0.text(), "held");

        let child = Hidden::child_of(window.0);
        assert_eq!(child.0.parent(), Some(window.0));
        let mut children = Vec::new();
        window.0.each_child(|each| {
            children.push(each);
            ControlFlow::Continue(())
        });
        assert_eq!(children, [child.0]);
        let mut seen = 0;
        desktop.each_child(|_| {
            seen += 1;
            ControlFlow::Break(())
        });
        assert_eq!(seen, 1, "the walk stops where it breaks");
    }

    #[test]
    fn a_window_keeps_marks_by_their_names_until_they_are_taken_away() {
        let window = Hidden::new();
        assert_eq!(window.0.mark("GlintTest"), None);
        window
            .0
            .set_mark("GlintTest", Some(7))
            .expect("a window of this test's");
        assert_eq!(window.0.mark("GlintTest"), Some(7));
        assert_eq!(window.0.mark("GlintOther"), None);
        for none in [Some(0), None] {
            window.0.set_mark("GlintTest", none).expect("taking it away");
            assert_eq!(window.0.mark("GlintTest"), None);
        }
    }

    #[test]
    fn a_window_is_topmost_with_the_owner_it_is_given() {
        let layer = Hidden::topmost();
        let dialog = Hidden::owned_by(layer.0);
        assert!(layer.0.is_topmost());
        assert!(dialog.0.is_topmost(), "it was made with its owner");
        let window = Hidden::new();
        assert!(!window.0.is_topmost());
        window.0.set_owner(Some(dialog.0));
        assert_eq!(window.0.owner(), Some(dialog.0));
        assert!(window.0.is_topmost(), "it was given its owner");
        let chain = [window.0, dialog.0, layer.0];
        assert_eq!(from_the_top(&chain), chain);
        // On its own again. What owned it stays as it was.
        window.0.set_owner(None);
        assert_eq!(window.0.owner(), None);
        assert!(!window.0.is_topmost());
        assert!(dialog.0.is_topmost());
        assert!(layer.0.is_topmost());
    }

    /// Every window of this desktop, from the highest to the lowest: also those that [`each_top_level`] doesn't hear of, as
    /// Windows leaves some of its own out there.
    fn every_window() -> Vec<Hwnd> {
        // SAFETY: no window is named, so it gives the desktop's highest.
        let first = unsafe { GetTopWindow(None) }.ok().map(Hwnd::from);
        // SAFETY: Windows checks the handle, and the relation is a number.
        let under = |window: &Hwnd| unsafe { GetWindow(window.get(), GW_HWNDNEXT) }.ok().map(Hwnd::from);
        std::iter::successors(first, under).collect()
    }

    /// `windows`, from the highest to the lowest.
    fn from_the_top(windows: &[Hwnd]) -> Vec<Hwnd> {
        let mut order = Vec::new();
        each_top_level(|window| {
            if windows.contains(&window) {
                order.push(window);
            }
            ControlFlow::Continue(())
        });
        order
    }

    #[test]
    #[ignore = "a test above runs it in a process on a desktop that nobody sees"]
    fn a_window_stands_right_above_the_owner_it_is_given() {
        // Windows puts a new window above the ones there are.
        let windows = [(); 4].map(|()| Hidden::new());
        let [under, owner, other, above] = windows.each_ref().map(|window| window.0);
        let order = || from_the_top(&[under, owner, other, above]);
        assert_eq!(order(), [above, other, owner, under]);
        under.set_owner(Some(owner));
        assert_eq!(order(), [above, other, under, owner]);
        // One that was above its owner already isn't kept above the windows of others.
        above.set_owner(Some(owner));
        assert_eq!(order(), [other, under, above, owner]);
        above.set_owner(Some(owner));
        assert_eq!(order(), [other, under, above, owner]);
    }

    #[test]
    fn a_window_isnt_topmost_with_an_owner_that_isnt() {
        let program = Hidden::new();
        for window in [Hidden::new(), Hidden::topmost()] {
            window.0.set_owner(Some(program.0));
            assert_eq!(window.0.owner(), Some(program.0));
            assert!(!window.0.is_topmost());
            assert!(!program.0.is_topmost());
        }
        let nothing = Hwnd::from_raw(0);
        nothing.set_owner(Some(program.0));
        assert!(!nothing.is_topmost());
    }

    #[test]
    fn a_faded_window_shows_nothing_and_comes_back_as_it_was() {
        let window = Hidden::new();
        // SAFETY: a window of this test's, and a number.
        let style = || unsafe { GetWindowLongPtrW(window.0.get(), GWL_EXSTYLE) };
        let before = style();
        window.0.set_faded(true).expect("a window of this test's");
        assert_ne!(style(), before);
        window.0.set_faded(false).expect("a faded window");
        assert_eq!(style(), before);
        assert!(Hwnd::from_raw(0).set_faded(true).is_err());
    }

    #[test]
    fn a_window_that_leaves_the_taskbar_keeps_the_rest_of_its_style() {
        let window = Hidden::new();
        // SAFETY: a window of this test's, and a number.
        let style = || unsafe { GetWindowLongPtrW(window.0.get(), GWL_EXSTYLE) };
        let before = style();
        let asks = isize::try_from(WS_EX_APPWINDOW.0).expect("a style");
        // SAFETY: as above.
        unsafe { SetWindowLongPtrW(window.0.get(), GWL_EXSTYLE, before | asks) };
        assert_ne!(style(), before);
        window.0.leave_taskbar();
        assert_eq!(style(), before);
        window.0.leave_taskbar();
        assert_eq!(style(), before, "there was nothing left to take away");
    }

    #[test]
    fn an_owned_window_names_its_owner_and_a_control_its_number() {
        let (owner, window) = (Hidden::new(), Hidden::new());
        assert_eq!(window.0.owner(), None);
        window.0.set_owner(Some(owner.0));
        assert_eq!(window.0.owner(), Some(owner.0));
        let control = Hidden::child_of(owner.0);
        assert_eq!((control.0.owner(), control.0.control_id()), (None, 0));
        // SAFETY: a control of this test's, and a number.
        unsafe { SetWindowLongPtrW(control.0.get(), GWL_ID, 42) };
        assert_eq!(control.0.control_id(), 42);
        assert_eq!(owner.0.dialog_item(42), Some(control.0));
    }

    #[test]
    fn a_window_text_is_read_and_set_within_a_time() {
        let window = Hidden::new();
        let child = Hidden::child_of(window.0);
        let second = Duration::from_secs(1);
        window
            .0
            .set_text_within(OsStr::new("held"), second)
            .expect("the text is set");
        assert_eq!(window.0.text_within(100, second).expect("the text"), "held");
        assert_eq!(window.0.text_within(2, second).expect("the text's start"), "he");
        assert_eq!(window.0.first_child_of_class("Static"), Some(child.0));
        assert_eq!(
            window.0.dialog_item(0),
            Some(child.0),
            "a child made without an id has 0"
        );
        let nothing = Hwnd::from_raw(0x7FFF_0000);
        assert!(nothing.text_within(100, second).is_err());
        assert!(nothing.set_text_within(OsStr::new("nothing"), second).is_err());
        assert_eq!(nothing.first_child_of_class("Static"), None);
        assert_eq!(nothing.dialog_item(0), None);
    }

    thread_local! {
        /// The windows this thread's test hook heard of.
        static CAME_TO_FRONT: RefCell<Vec<Hwnd>> = const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn a_front_hook_calls_its_function_with_each_window_until_it_is_dropped() {
        let hook =
            FrontHook::new(|window| CAME_TO_FRONT.with(|heard| heard.borrow_mut().push(window))).expect("a hook");
        let raw = hook.hook;
        let window = Hwnd::from_raw(0x1234);
        // SAFETY: the function takes its arguments by value.
        unsafe { front_changed(raw, EVENT_SYSTEM_FOREGROUND, window.get(), OBJID_WINDOW.0, 0, 0, 0) };
        // SAFETY: as above. An object other than the window itself, such as its system menu, is left out.
        unsafe { front_changed(raw, EVENT_SYSTEM_FOREGROUND, window.get(), OBJID_WINDOW.0 - 1, 0, 0, 0) };
        assert_eq!(CAME_TO_FRONT.with(RefCell::take), [window]);
        drop(hook);
        // SAFETY: as above.
        unsafe { front_changed(raw, EVENT_SYSTEM_FOREGROUND, window.get(), OBJID_WINDOW.0, 0, 0, 0) };
        assert_eq!(CAME_TO_FRONT.with(RefCell::take), [], "a hook let go calls nothing");
    }

    #[test]
    fn a_rectangle_measures_without_overflowing() {
        let wide = Rect {
            left: i32::MIN,
            top: 0,
            right: i32::MAX,
            bottom: -5,
        };
        assert_eq!(wide.width(), i64::from(u32::MAX));
        assert_eq!(wide.height(), -5);
    }
}
