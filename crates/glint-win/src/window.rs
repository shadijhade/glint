//! Windows: a handle to any window, its place, corners and how it shows, the window in front and which processes may
//! bring windows there, the top-level windows in order, the monitors' work areas, the classes of windows of our own and
//! the files dropped on them, whether what is inside windows animates, and the window station's clipboard sequence
//! number.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use std::ffi::c_void;
use std::ops::ControlFlow;
use windows::Win32::Foundation::{ERROR_CLASS_ALREADY_EXISTS, HMODULE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, ScreenToClient,
};
use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetForegroundWindow, GetWindowPlacement, GetWindowRect,
    GetWindowThreadProcessId, IDC_ARROW, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, MONITORINFOF_PRIMARY,
    RegisterClassW, SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SW_RESTORE, SW_SHOW,
    SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetWindowPlacement, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WINDOWPLACEMENT, WNDCLASSW, WNDPROC, WPF_RESTORETOMAXIMIZED,
};
use windows::core::{BOOL, HSTRING, PCWSTR};

pub mod drop;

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
    pub(crate) fn raw(self) -> isize {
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

    /// Shows or hides the window.
    pub fn show(self, show: Show) {
        // SAFETY: Windows checks the handle; the command is a number. The result says whether the window was visible
        // before, not whether the call worked.
        let _ = unsafe { ShowWindow(self.get(), show.command()) };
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

    /// Asks for the rounded corners Windows 11 gives its own pop-ups, which a window without a title bar doesn't get by
    /// default.
    ///
    /// # Errors
    ///
    /// When the handle has no window, or Windows doesn't round windows' corners, as Windows 10 doesn't.
    pub fn round_corners(self) -> Result<(), CallError> {
        let preference = DWMWCP_ROUND;
        // SAFETY: Windows checks the handle, and the value is a DWM_WINDOW_CORNER_PREFERENCE, passed with its size, that
        // lives until the call returns.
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

    /// The id of the process that made the window. Zero for a handle with no window.
    #[must_use]
    pub fn process_id(self) -> u32 {
        let mut process = 0;
        // SAFETY: Windows checks the handle, and `process` is a local the call writes.
        unsafe { GetWindowThreadProcessId(self.get(), Some(&raw mut process)) };
        process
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
    pub left: i32,
    pub top: i32,
    pub right: i32,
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
    pub x: i32,
    pub y: i32,
}

impl From<POINT> for Point {
    fn from(point: POINT) -> Self {
        Self { x: point.x, y: point.y }
    }
}

impl From<Point> for POINT {
    fn from(point: Point) -> Self {
        Self { x: point.x, y: point.y }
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
}

impl Show {
    fn command(self) -> SHOW_WINDOW_CMD {
        match self {
            Self::Hidden => SW_HIDE,
            Self::AsItWas => SW_SHOW,
            Self::Normal => SW_SHOWNORMAL,
            Self::Maximized => SW_SHOWMAXIMIZED,
            Self::Restored => SW_RESTORE,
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

/// Registers window class `class` in the program's module, for windows with `procedure` and the arrow cursor, and
/// returns the module. A class that is registered already is left as it is.
///
/// # Errors
///
/// When Windows won't register the class.
///
/// # Safety
///
/// `procedure` must be sound for Windows to call with any message for a window of the class.
pub(crate) unsafe fn register_class(class: &HSTRING, procedure: WNDPROC) -> Result<HMODULE, CallError> {
    // SAFETY: no arguments. The handle of the program's own module is never released.
    let module = unsafe { GetModuleHandleW(None) }.named("GetModuleHandleW")?;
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
        let error = CallError::last("RegisterClassW");
        if error.code() != ERROR_CLASS_ALREADY_EXISTS.to_hresult() {
            return Err(error);
        }
    }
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

/// The clipboard's sequence number in this window station, which changes whenever what the clipboard holds does. Zero
/// when the process may not read the clipboard.
#[must_use]
pub fn clipboard_sequence() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetClipboardSequenceNumber() }
}

/// Whether Windows' "Animation effects" setting is on, which asks programs to animate what is inside their windows.
///
/// # Errors
///
/// When Windows can't say.
pub fn animation_effects() -> Result<bool, CallError> {
    let mut on = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL through the pointer, which points at `on`.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .named("SystemParametersInfoW")?;
    Ok(on.as_bool())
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
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP};
    use windows::core::w;

    /// A top-level window that is never shown, destroyed at the end of the test.
    struct Hidden(Hwnd);

    impl Hidden {
        fn new() -> Self {
            // SAFETY: a window of a system class, with static strings and no creation data.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    w!("STATIC"),
                    w!(""),
                    WS_POPUP,
                    0,
                    0,
                    100,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("Windows makes a hidden window");
            Self(hwnd.into())
        }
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
    fn a_window_gets_round_corners_from_windows_11_on() {
        let window = Hidden::new();
        // 22000 is the first build of Windows 11.
        let windows_11 = crate::process::windows_build().is_ok_and(|build| build >= 22000);
        assert_eq!(window.0.round_corners().is_ok(), windows_11);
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
        assert!(nothing.client_to_screen(Point::default()).is_err());
        assert!(nothing.screen_to_client(Point::default()).is_err());
        assert!(nothing.placement().is_err());
        assert!(nothing.move_to(Rect::default()).is_err());
        assert!(nothing.show_in(Rect::default()).is_err());
        assert!(nothing.show_at(Point::default()).is_err());
        assert!(nothing.move_corner_to(Point::default()).is_err());
        assert!(nothing.round_corners().is_err());
        nothing.show(Show::Hidden);
        nothing.focus();
        nothing.bring_to_front();
    }

    #[test]
    fn the_clipboard_sequence_only_goes_up() {
        let first = clipboard_sequence();
        assert!(clipboard_sequence() >= first);
    }

    #[test]
    fn windows_says_whether_animation_effects_are_on() {
        assert!(animation_effects().is_ok());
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
