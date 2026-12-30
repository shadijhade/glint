//! The preview pane's view of files Glint can't show itself, such as Office documents and fonts, which the preview
//! handler Windows has for the type draws in its own process, as in File Explorer.
//!
//! GDI-drawn handlers are invisible as children of GPUI's DirectComposition window, so each one draws in an owned
//! pop-up kept over the pane. The pop-up follows the window, and hides while something covers the pane ([`hide`]).
//! Like File Explorer, it keeps away from files downloaded from the internet, as previewing one can leak credentials,
//! and from everything when Glint runs as administrator.
//!
//! There is one preview at a time, and the view that asked for one last has it. Each view goes by the [`Token`] that
//! [`show`] gave it, so what an older one still asks for does nothing.
//!
//! While a handler is called, the window handles what other threads and programs send it, so the calls are made from
//! jobs posted to the UI thread, never inside a GPUI callback. A watchdog cancels a call that hangs for 15 seconds, and
//! that handler isn't used again this session. The program a handler is in can take seconds to start, so that is waited
//! for on another thread (`programs`). One that is busy, as Word is while it asks the user something, refuses every
//! call, so its handler is asked again for a while.

mod claims;
mod held;
mod programs;
#[cfg(test)]
mod tests;
mod watch;

pub use claims::Token;
pub use glint_win::preview::Lost;

use super::reg_dword;
use crate::core_bridge;
use crate::interface_size;
use crate::t;
use crate::unheard::{Unheard, unheard};
use claims::Claims;
use glint_core::host::async_runtime;
use glint_core::host::previews::Freed;
use glint_model::errors::WithSources;
use glint_win::CallError;
use glint_win::com::CallCanceller;
use glint_win::popup::Popup;
use glint_win::preview::{Colors, PreviewHandler, Previewer, is_busy};
use glint_win::subclass::{self, Message, Next, Subclass};
use glint_win::window::{Hwnd, Point, Rect, Show};
use gpui_kit::{Bounds, Pixels, SharedString, Window};
use held::Hold;
use programs::{Programs, Use};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant, SystemTime};
use watch::Watch;
use windows::Win32::Foundation::{E_ACCESSDENIED, S_FALSE};
use windows::Win32::UI::Shell::{
    E_PREVIEWHANDLER_CORRUPT, E_PREVIEWHANDLER_DRM_FAIL, E_PREVIEWHANDLER_NOAUTH, E_PREVIEWHANDLER_NOTFOUND,
    IPreviewHandlerFrame, IPreviewHandlerFrame_Impl, PREVIEWHANDLERFRAMEINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_CLOSE, WM_DPICHANGED, WM_MOVE, WM_SHOWWINDOW, WM_SIZE, WM_WINDOWPOSCHANGED,
};
use windows::core::{ComObject, HRESULT, Result as WinResult};

/// A handler that takes longer than this over one thing is stopped, and not used again this session.
const HUNG: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(15)
};
/// How long a handler whose program is busy is asked again. Its view waits a little longer.
const BUSY: Duration = Duration::from_secs(20);
/// How long that program is left alone in between.
const PAUSE: Duration = if cfg!(test) {
    Duration::from_millis(10)
} else {
    Duration::from_millis(500)
};
/// How long a handler has to let go of its file as Glint ends, and then the programs that run for handlers to end.
const LEAVING: Duration = Duration::from_secs(1);
/// The first of the zones that File Explorer previews nothing from: the internet, and restricted sites after it.
const INTERNET: u32 = 3;
/// Where Windows keeps an administrator's policies for File Explorer.
const POLICIES_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";
/// Where Windows keeps File Explorer's own options.
const OPTIONS_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
/// HTML and mail previewers run a browser engine on the file, which would load what a page or a message links to:
/// Glint's own preview shows the HTML types and pictures, and mail is text.
const SKIPPED: [&str; 9] = ["htm", "html", "xhtml", "mht", "mhtml", "eml", "msg", "svg", "svgz"];
/// The pane's colors in the dark theme, for a handler that takes colors.
const DARK: Colors = Colors {
    background: 0x001C_1C1C,
    text: 0x00F2_F2F2,
};
/// The pane's background in the light theme.
const LIGHT_BACKGROUND: u32 = 0x00FF_FFFF;
/// Where a handler draws while the pane has no place for it yet: out of the way.
const NO_PLACE: Rect = Rect {
    left: 0,
    top: 0,
    right: 1,
    bottom: 1,
};

/// What happened to a preview, sent on the channel [`show`] returns. The channel closes without one when another view
/// has the preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The preview is on screen (or will be as soon as it's placed).
    Ready,
    /// No preview, or none any more, and why.
    Unavailable(Reason),
    /// No preview because Windows marked the file as downloaded from the internet. Once the mark is taken off,
    /// a new [`show`] previews it.
    Downloaded,
    /// Glint let the file go because it is about to rename, move or recycle it; the preview is gone.
    Released,
    /// Glint is done with a file it let go, and the file is still there: a new [`show`] previews it.
    Returned,
}

/// Why there is no preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Windows has no previewer for the type, or none that Glint uses.
    NoPreviewer,
    /// None is used, whatever the file, for this reason: a sentence.
    Off(SharedString),
    /// The previewer answers no more. One that hung isn't used again this session.
    Stopped(Lost),
    /// The previewer can't show the file.
    Failed {
        /// Why, as a sentence.
        why: SharedString,
        /// The error, in Windows' words.
        error: SharedString,
    },
}

/// What a preview depends on besides its file and its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Whether the window is dark, for the handler's background and text.
    pub dark: bool,
    /// Whether Settings lets handlers be used.
    pub allowed: bool,
}

/// Why [`show`] couldn't even start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PreviewError {
    /// The GPUI window has no Win32 handle (yet).
    NoWindow,
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PreviewError::NoWindow => f.write_str("the window has no handle yet"),
        }
    }
}

impl std::error::Error for PreviewError {}

/// Call once at start-up, on the UI thread: prepares COM call cancellation and the watchdog, and
/// registers core's release hook so a file a handler holds is let go before core renames, moves or
/// recycles it. Safe to call again.
pub fn init() {
    // Process-wide: core's release hook is registered once, however often `init` runs.
    static HOOK: Once = Once::new();
    ui_ready();
    HOOK.call_once(|| glint_core::host::previews::add_release_hook(release));
}

/// Call once the app has ended, on the UI thread: the handler lets go of the file on screen, and the programs that run
/// for handlers end. Otherwise both would last after Glint until Windows notices.
pub fn shutdown() {
    serialized(|| {
        close_current(LEAVING);
        HOST.with(|host| host.borrow_mut().programs.end(LEAVING));
    });
}

/// Shows `path` over `bounds` (the pane's rectangle in the window's client area, in logical pixels; None
/// keeps it hidden until [`set_rect`]), in place of any other preview. Call from the UI thread.
///
/// Returns at once: the handler is created from a posted job. The token stands for this preview in the calls below. The
/// receiver gets [`Event::Ready`], [`Event::Unavailable`] or [`Event::Downloaded`], and [`Event::Released`] later if
/// core needs the file.
///
/// # Errors
///
/// [`PreviewError::NoWindow`] when the window has no Win32 handle yet.
pub fn show(
    window: &Window,
    bounds: Option<Bounds<Pixels>>,
    path: &Path,
    options: Options,
) -> Result<(Token, async_channel::Receiver<Event>), PreviewError> {
    let owner = core_bridge::hwnd_of(window).ok_or(PreviewError::NoWindow)?;
    init();
    install_subclass(owner);
    let (view, events) = async_channel::unbounded();
    let mut request = Request::new(owner, bounds.map(Logical::from_bounds), path, options.dark, view);
    let token = request.token;
    // The preview on screen was another view's, and goes out of sight.
    follow();
    // The registry and the disk are read off the UI thread, as either can take long.
    async_runtime::spawn_blocking(move || {
        request.written = written(&request.path);
        let previewer = previewer_for(&request.path, options.allowed);
        core_bridge::post_to_ui(move || serialized(move || open_job(request, previewer)));
    });
    Ok((token, events))
}

/// Moves and resizes the preview to `bounds` (logical pixels in the window's client area) when the pane
/// moves or changes size. Cheap to call every frame: nothing happens unless the rectangle changed.
pub fn set_rect(token: Token, bounds: Bounds<Pixels>) {
    let rect = Logical::from_bounds(bounds);
    if HOST.with(|host| host.borrow_mut().claims.place(token, rect)) {
        post_apply();
    }
}

/// Hides the preview while something covers the pane (a menu, a dialog, the palette). [`reveal`] undoes it.
pub fn hide(token: Token) {
    if HOST.with(|host| host.borrow_mut().claims.cover(token, true)) {
        // Hiding is immediate and needs no COM.
        follow();
    }
}

/// Shows the preview again after [`hide`].
pub fn reveal(token: Token) {
    if HOST.with(|host| host.borrow_mut().claims.cover(token, false)) {
        post_apply();
    }
}

/// Ends the preview, unless another view has it: the handler is unloaded and its window destroyed. Nothing is waited
/// for.
pub fn unload(token: Token) {
    let popup = HOST.with(|host| {
        let mut host = host.borrow_mut();
        host.claims.give_up(token);
        let shown = host.shown.as_ref().filter(|shown| shown.request.token == token)?;
        Some(shown.drawing.popup.handle())
    });
    if let Some(popup) = popup {
        // Out of sight now; the handler is unloaded from the posted job. The window may go before that comes.
        popup.show(Show::Hidden);
        popup.set_owner(None);
    }
    core_bridge::post_to_ui(move || {
        serialized(move || close_if(|shown| shown.request.token == token));
    });
}

/// Before Glint moves, renames or deletes `paths`: a handler may hold one of them open. Called by core
/// from any thread; waits (briefly) for the UI thread to let go. Once what it gives back is dropped, the views hear of
/// the files that are still there.
fn release(paths: &[String]) -> Freed {
    let taken = held::take_back(paths);
    if taken.is_empty() {
        return Freed::default();
    }
    let close = || close_if(|shown| !shown.request.hold.is_held());
    if ON_UI_THREAD.with(Cell::get) {
        // Already on the UI thread: nobody else can run the job, so don't wait for it.
        serialized(close);
        return Freed::until(taken);
    }
    let (done, wait) = channel();
    // `done` goes when the job has run, not when it was queued: behind an open that is inside a handler call
    // it runs later, and core must not touch the file before.
    core_bridge::post_to_ui(move || {
        serialized(move || {
            close();
            // After the wait below gave up, no one is waiting.
            unheard(done.send(()), Unheard::Left);
        });
    });
    // A handler that hangs on Unload mustn't hold up the file operation for long. A job that was dropped instead of
    // run is noted where it was dropped.
    if wait.recv_timeout(Duration::from_secs(3)) == Err(RecvTimeoutError::Timeout) {
        glint_core::crash::note(format_args!(
            "a preview handler kept files for over 3 seconds; the file operation goes ahead"
        ));
    }
    Freed::until(taken)
}

/// A rectangle in the window's client area in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Logical {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl Logical {
    fn from_bounds(bounds: Bounds<Pixels>) -> Self {
        Self {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            width: f32::from(bounds.size.width),
            height: f32::from(bounds.size.height),
        }
    }

    /// The rectangle in screen coordinates, at the scale the window is drawn at now.
    fn on_screen(self, owner: Hwnd) -> Rect {
        let scale = interface_size::scale_at(owner.dpi());
        // Both edges are rounded, not the size, so neighbouring rectangles still meet without a gap.
        let edge = |v: f32| glint_model::num::saturating_i32((v * scale).round());
        let (left, top) = (edge(self.x), edge(self.y));
        let (right, bottom) = (edge(self.x + self.width), edge(self.y + self.height));
        let corner = Point { x: left, y: top };
        // The pop-up of a window that is gone is never shown, wherever it goes.
        let origin = owner.client_to_screen(corner).unwrap_or(corner);
        Rect {
            left: origin.x,
            top: origin.y,
            right: origin.x + (right - left).max(1),
            bottom: origin.y + (bottom - top).max(1),
        }
    }
}

/// `area` with its corner at the origin, as a handler takes the place in its pop-up.
fn at_origin(area: Rect) -> Rect {
    Rect {
        left: 0,
        top: 0,
        right: area.right - area.left,
        bottom: area.bottom - area.top,
    }
}

/// A preview that a view asked for, until it ends or is refused. The view's channel closes with it.
struct Request {
    token: Token,
    owner: Hwnd,
    path: PathBuf,
    /// When the file was last written, as far as that could be read.
    written: Option<SystemTime>,
    dark: bool,
    /// Until when a handler whose program is busy is asked again.
    until: Instant,
    /// Known to core from the start, not only once the handler has the file: a rename asked for while the open job
    /// waits must wait for it too.
    hold: Hold,
}

impl Request {
    /// The newest request, so the one that counts.
    fn new(owner: Hwnd, rect: Option<Logical>, path: &Path, dark: bool, view: async_channel::Sender<Event>) -> Self {
        let token = HOST.with(|host| host.borrow_mut().claims.take(rect));
        Self {
            token,
            owner,
            path: path.to_owned(),
            written: None,
            dark,
            until: Instant::now() + BUSY,
            hold: Hold::new(token, path, view),
        }
    }

    /// Checks that the view still waits for the preview: no other view has it, the window is there, and core doesn't
    /// need the file. Any of these can change while a handler is called.
    ///
    /// # Errors
    ///
    /// [`Refusal::Unwanted`] when it doesn't.
    fn still_wanted(&self) -> Result<(), Refusal> {
        let claimed = HOST.with(|host| host.borrow().claims.get(self.token).is_some());
        if claimed && self.owner.is_window() && self.hold.is_held() {
            Ok(())
        } else {
            Err(Refusal::Unwanted)
        }
    }

    /// Whether the preview that `other` asks for looks the same, wherever it goes in the window.
    fn looks_like(&self, other: &Self) -> bool {
        self.owner == other.owner
            && self.dark == other.dark
            && self.written == other.written
            && self.path.as_os_str().eq_ignore_ascii_case(&other.path)
    }
}

/// The preview on screen.
struct Shown {
    request: Request,
    drawing: Drawing,
    /// The area last given to the handler, in physical pixels.
    area: Rect,
}

impl Shown {
    /// Where the pop-up goes on the screen. Nowhere while another view has the preview, its view has no place for it or
    /// something covers that, or the window isn't up.
    fn spot(&self, claims: &Claims) -> Option<Rect> {
        let owner = self.request.owner;
        let claim = claims.get(self.request.token).filter(|claim| !claim.covered)?;
        let rect = claim.rect?;
        (owner.is_visible() && !owner.is_minimized()).then(|| rect.on_screen(owner))
    }
}

/// A handler and the pop-up it draws in.
struct Drawing {
    previewer: Previewer,
    handler: PreviewHandler,
    popup: Popup,
    /// Keeps the handler's program for the next preview too.
    program: Use,
}

impl Drawing {
    /// Has the handler draw the file of `request` in `area` of the pop-up.
    ///
    /// # Errors
    ///
    /// [`Refusal::Unavailable`] when the handler fails, [`Refusal::Busy`] when its program is, and
    /// [`Refusal::Unwanted`] as soon as no view waits for it.
    fn draw(&self, request: &Request, area: Rect) -> Result<(), Refusal> {
        request.still_wanted()?;
        watched(self.previewer, HUNG, || self.handler.load(&request.path))?;
        request.still_wanted()?;
        let frame: IPreviewHandlerFrame = ComObject::new(Frame).to_interface();
        let colors = request.dark.then_some(DARK);
        watched(self.previewer, HUNG, || {
            self.handler.show(self.popup.handle(), area, &frame, colors)
        })?;
        request.still_wanted()
    }

    /// Has the handler let go of the file within `patience`, and destroys the pop-up.
    fn close(self, patience: Duration) {
        let Self {
            previewer,
            handler,
            popup,
            program,
        } = self;
        popup.handle().show(Show::Hidden);
        // One that fails to let go of the file has nothing more to be asked.
        let _ = watched(previewer, patience, || handler.unload());
        drop(program);
    }
}

struct Host {
    claims: Claims,
    shown: Option<Shown>,
    programs: Programs,
    /// Handlers that hung this session: not tried again, as each time would cost the window [`HUNG`]. A handler whose
    /// process ended is tried again: Word's is Word itself, which ends when the person quits it.
    hung: Vec<Previewer>,
}

thread_local! {
    /// The preview on screen and what is wanted next. Per thread, because its handlers are COM objects that live on
    /// the UI thread.
    static HOST: RefCell<Host> = const { RefCell::new(Host {
        claims: Claims::new(),
        shown: None,
        programs: Programs::new(),
        hung: Vec::new(),
    }) };
    /// Jobs that arrived while another was inside a handler call.
    static QUEUE: RefCell<VecDeque<Box<dyn FnOnce()>>> = const { RefCell::new(VecDeque::new()) };
    /// Whether a job is running, so that [`serialized`] queues the next one. Per thread, like the jobs.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// Whether a placement job is already posted, so that a burst of moves posts one. Per thread, like the jobs.
    static APPLY_QUEUED: Cell<bool> = const { Cell::new(false) };
    /// Set by [`ui_ready`] on the UI thread.
    static ON_UI_THREAD: Cell<bool> = const { Cell::new(false) };
    /// Times the calls into handlers for the watchdog. Per thread, like the calls.
    static WATCH: Arc<Watch> = Arc::default();
}

/// Runs `job` now, or after the job running now if that one is inside a handler call: those let messages in,
/// and a second job starting in the middle of the first would see a half-made preview.
fn serialized(job: impl FnOnce() + 'static) {
    /// Clears RUNNING however the jobs end: a job that panicked must not leave every later one queued.
    struct Running;
    impl Drop for Running {
        fn drop(&mut self) {
            RUNNING.with(|r| r.set(false));
        }
    }
    if RUNNING.with(Cell::get) {
        QUEUE.with(|q| q.borrow_mut().push_back(Box::new(job)));
        return;
    }
    RUNNING.with(|r| r.set(true));
    let _running = Running;
    job();
    while let Some(next) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
        next();
    }
}

/// Makes this thread ready to talk to handlers: COM, call cancellation, the watchdog.
fn ui_ready() {
    if ON_UI_THREAD.with(|on| on.replace(true)) {
        return;
    }
    // GPUI has usually put the thread in an apartment already, and then it stays in that one.
    glint_win::com::sta();
    // Without cancelling, the watchdog could only watch a hung handler.
    if let Ok(canceller) = CallCanceller::enable() {
        let watch = WATCH.with(Arc::clone);
        glint_core::named_thread("glint-preview-watchdog", move || watchdog(&watch, canceller));
    }
}

/// Cancels each call into a handler that hangs, so the UI thread comes back.
fn watchdog(watch: &Watch, canceller: CallCanceller) -> ! {
    glint_win::com::mta();
    loop {
        watch.wait_for_hung();
        // The call may have ended since, and then there is none to cancel.
        let _ = canceller.cancel();
    }
}

/// A call into the handler of `previewer`, which the watchdog cancels after `patience`. One that hangs isn't used again.
///
/// # Errors
///
/// Any error from `call`.
fn watched<T>(
    previewer: Previewer,
    patience: Duration,
    call: impl FnOnce() -> Result<T, CallError>,
) -> Result<T, CallError> {
    let watch = WATCH.with(Arc::clone);
    let timed = watch.time(patience);
    let result = call();
    drop(timed);
    if let Err(error) = &result
        && Lost::from_error(error) == Some(Lost::Hung)
    {
        HOST.with(|host| {
            let host = &mut *host.borrow_mut();
            if !host.hung.contains(&previewer) {
                host.hung.push(previewer);
            }
            host.programs.forget(previewer);
        });
    }
    result
}

/// The preview handler for files like `path`, unless the type is one Glint keeps away from.
fn handler_for(path: &Path) -> Option<Previewer> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    if SKIPPED.contains(&ext.as_str()) {
        return None;
    }
    Previewer::for_extension(&ext)
}

/// The preview handler that may show the file at `path`, as long as Settings has them `allowed`. It reads the registry
/// and the disk.
///
/// # Errors
///
/// [`Refusal::Downloaded`] for a file Windows marked as downloaded from the internet, otherwise why there is none.
fn previewer_for(path: &Path, allowed: bool) -> Result<Previewer, Refusal> {
    // A type without one needs no other reason.
    let Some(previewer) = handler_for(path) else {
        return Err(Refusal::Unavailable(Reason::NoPreviewer));
    };
    if let Some(reason) = why_off(allowed, glint_win::process::is_admin(), reg_dword) {
        return Err(Refusal::Unavailable(Reason::Off(reason)));
    }
    check_mark(glint_core::xray::zone_of(path))?;
    Ok(previewer)
}

/// Why no handler is used, whatever the file, if that is so: Settings doesn't have them `allowed`, Glint runs as `admin`,
/// or File Explorer doesn't use them either. `number` reads a setting of Windows' by its key and name.
fn why_off(allowed: bool, admin: bool, number: impl Fn(&str, &str) -> Option<u32>) -> Option<SharedString> {
    if !allowed {
        return Some(t!("Windows' previewers are turned off in Settings."));
    }
    if admin {
        return Some(t!("Windows' previewers don't run while Glint runs as administrator."));
    }
    // "Turn off Preview Pane", an administrator's policy, and "Show preview handlers in preview pane", an option.
    let policy = number(POLICIES_KEY, "NoReadingPane").is_some_and(|off| off != 0);
    (policy || number(OPTIONS_KEY, "ShowPreviewHandlers") == Some(0))
        .then(|| t!("Windows' previewers are turned off for File Explorer, so Glint doesn't use them either."))
}

/// Checks the `zone` that Windows marked a file with, which can be missing or unreadable.
///
/// # Errors
///
/// [`Refusal::Downloaded`] for a file from the internet, and [`Refusal::Unavailable`] when the mark can't be read, as
/// the file may be from there.
fn check_mark(zone: io::Result<Option<u32>>) -> Result<(), Refusal> {
    match zone {
        Ok(Some(INTERNET..)) => Err(Refusal::Downloaded),
        Ok(_) => Ok(()),
        Err(error) => Err(Refusal::Unavailable(Reason::Failed {
            why: couldnt_show(),
            error: error.to_string().into(),
        })),
    }
}

/// When the file at `path` was last written. `None` when that can't be read.
fn written(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|file| file.modified()).ok()
}

/// The host's side of the conversation: no accelerators of its own, no keys taken back.
#[expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]
#[expect(
    unsafe_code,
    reason = "windows-rs' #[implement] expands to the unsafe vtable code of a COM object"
)]
mod frame {
    use windows::Win32::UI::Shell::IPreviewHandlerFrame;
    use windows::core::implement;

    #[implement(IPreviewHandlerFrame)]
    pub(super) struct Frame;
}
use frame::{Frame, Frame_Impl};

impl IPreviewHandlerFrame_Impl for Frame_Impl {
    fn GetWindowContext(&self) -> WinResult<PREVIEWHANDLERFRAMEINFO> {
        Ok(PREVIEWHANDLERFRAMEINFO::default())
    }
    fn TranslateAccelerator(&self, _msg: *const windows::Win32::UI::WindowsAndMessaging::MSG) -> WinResult<()> {
        Err(S_FALSE.into())
    }
}

/// Keeps the pop-up over its pane: called when the window moves, resizes, minimizes or restores. Only
/// moves and shows or hides; the size changes with the pane (`apply`).
fn follow() {
    let target = HOST.with(|host| {
        let host = host.borrow();
        let shown = host.shown.as_ref()?;
        Some((shown.drawing.popup.handle(), shown.spot(&host.claims)))
    });
    let Some((popup, spot)) = target else { return };
    let Some(at) = spot else {
        popup.show(Show::Hidden);
        return;
    };
    // It fails only for a pop-up that is gone, which needs no place.
    let _ = popup.show_at(Point { x: at.left, y: at.top });
}

fn post_apply() {
    if APPLY_QUEUED.with(|q| q.replace(true)) {
        return;
    }
    core_bridge::post_to_ui(|| {
        APPLY_QUEUED.with(|q| q.set(false));
        serialized(apply);
    });
}

/// Moves the pop-up to where the pane is now, and tells the handler when its size changed.
fn apply() {
    let target = HOST.with(|host| {
        let host = &mut *host.borrow_mut();
        let shown = host.shown.as_mut()?;
        let spot = shown.spot(&host.claims);
        let resized = spot.map(at_origin).filter(|area| *area != shown.area);
        if let Some(area) = resized {
            shown.area = area;
        }
        let drawing = &shown.drawing;
        let resize = resized.map(|area| (area, drawing.previewer, drawing.handler.clone()));
        Some((drawing.popup.handle(), spot, resize))
    });
    let Some((popup, spot, resize)) = target else { return };
    let Some(at) = spot else {
        popup.show(Show::Hidden);
        return;
    };
    // It fails only for a pop-up that is gone, which needs no place.
    let _ = popup.show_in(at);
    let Some((area, previewer, handler)) = resize else {
        return;
    };
    // Nothing is borrowed during the call: messages it lets in may come back into this module.
    let resized = watched(previewer, HUNG, move || handler.set_rect(area));
    // A handler that only fails to keeps its old size.
    if let Err(error) = resized
        && Lost::from_error(&error).is_some()
    {
        tell_shown(Event::Unavailable(failure(&error)));
        close_current(HUNG);
    }
}

/// Subclasses the GPUI window so the pop-up follows it. A window that has the subclass keeps one.
fn install_subclass(owner: Hwnd) {
    // Without it the pop-up still follows the pane, but not the window.
    let _ = subclass::add::<FollowOwner>(owner);
}

/// What a pop-up's owner window is subclassed with: once GPUI has handled a move, a resize or a show, the pop-up
/// follows, and it goes when the window does.
struct FollowOwner;

impl Subclass for FollowOwner {
    fn message(window: Hwnd, message: &Message, next: Next<'_>) -> isize {
        let closes = message.id() == WM_CLOSE;
        if closes {
            set_owned(window, false);
        }
        let answer = next.pass();
        if closes && window.is_window() {
            // It only hid, as when Glint stays in the tray.
            set_owned(window, true);
        }
        after(message.id());
        answer
    }

    fn destroyed(_: Hwnd) {
        // The pop-up goes with the window. From a job, as the handler can't be called while the window goes.
        core_bridge::post_to_ui(|| serialized(|| close_if(|shown| !shown.request.owner.is_window())));
    }
}

/// Has the pop-up follow its owner, once GPUI has handled `message`. Minimizing hides it with its owner.
fn after(message: u32) {
    match message {
        WM_WINDOWPOSCHANGED | WM_MOVE | WM_SIZE | WM_SHOWWINDOW => follow(),
        WM_DPICHANGED => {
            follow();
            // The pane is as large as before in logical pixels, so no view tells the handler of it.
            post_apply();
        }
        _ => {}
    }
}

/// Has the pop-up over `window`, if there is one, be its own again, or no window's while `window` closes. Windows
/// destroys a window's pop-ups with it, and then waits without a limit for a handler that hangs.
fn set_owned(window: Hwnd, owned: bool) {
    let popup = HOST.with(|host| {
        let host = host.borrow();
        let shown = host.shown.as_ref().filter(|shown| shown.request.owner == window)?;
        Some(shown.drawing.popup.handle())
    });
    if let Some(popup) = popup {
        popup.set_owner(owned.then_some(window));
    }
}

/// Puts the preview that `request` asks for on screen once its handler's program runs, or tells its view why there is
/// none.
fn open_job(request: Request, previewer: Result<Previewer, Refusal>) {
    if request.still_wanted().is_err() {
        return;
    }
    let same = HOST.with(|host| {
        let mut host = host.borrow_mut();
        host.shown
            .take_if(|shown| previewer.is_ok() && shown.request.looks_like(&request) && shown.request.hold.is_held())
    });
    if let Some(shown) = same {
        // For another view, as when Quick Look opens on the file in the pane: it moves to this one.
        return put_up(Shown { request, ..shown });
    }
    close_current(HUNG);
    match previewer.and_then(not_hung) {
        Ok(previewer) => HOST.with(|host| {
            host.borrow_mut().programs.run(previewer, move |program| {
                core_bridge::post_to_ui(move || serialized(move || program_job(request, previewer, program)));
            });
        }),
        Err(refusal) => refusal.tell(&request.hold),
    }
}

/// Gives `previewer` back, to be used.
///
/// # Errors
///
/// [`Refusal::Unavailable`] when it hung before.
fn not_hung(previewer: Previewer) -> Result<Previewer, Refusal> {
    if HOST.with(|host| host.borrow().hung.contains(&previewer)) {
        return Err(Refusal::Unavailable(Reason::Stopped(Lost::Hung)));
    }
    Ok(previewer)
}

/// Puts the preview that `request` asks for on screen now that its handler's `program` runs, or tells its view why there
/// is none. When the program is only busy, it is asked again first.
fn program_job(request: Request, previewer: Previewer, program: Result<Use, CallError>) {
    match open(&request, previewer, program) {
        Ok((drawing, area)) => {
            // A handler can take the keyboard (Office does): the list keeps it. That brings the window to the front, over
            // the pop-up, until `put_up` gives the pop-up its owner.
            request.owner.focus();
            put_up(Shown { request, drawing, area });
        }
        Err(Refusal::Busy(_)) if Instant::now() < request.until => {
            async_runtime::spawn_blocking(move || {
                std::thread::sleep(PAUSE);
                core_bridge::post_to_ui(move || serialized(move || open_job(request, Ok(previewer))));
            });
        }
        Err(refusal) => refusal.tell(&request.hold),
    }
}

/// Has `shown` on screen, and tells its view.
fn put_up(shown: Shown) {
    // A new one has no owner yet, and the view that had this one may have let go of it.
    shown.drawing.popup.handle().set_owner(Some(shown.request.owner));
    HOST.with(|host| host.borrow_mut().shown = Some(shown));
    apply();
    tell_shown(Event::Ready);
}

/// Has a handler of `previewer` draw the file of `request` in a pop-up, which [`apply`] then shows. Returns the area it
/// drew in too.
///
/// # Errors
///
/// [`Refusal::Unavailable`] when its `program` didn't start or the handler fails, [`Refusal::Busy`] when the program has
/// no time for either, and [`Refusal::Unwanted`] as soon as no view waits for it.
fn open(request: &Request, previewer: Previewer, program: Result<Use, CallError>) -> Result<(Drawing, Rect), Refusal> {
    // The program may have taken long to start.
    request.still_wanted()?;
    let program = program?;
    let handler = watched(previewer, HUNG, || PreviewHandler::start(previewer))?;
    let place = HOST.with(|host| host.borrow().claims.get(request.token).and_then(|claim| claim.rect));
    let place = place.map_or(NO_PLACE, |rect| rect.on_screen(request.owner));
    let background = if request.dark {
        DARK.background
    } else {
        LIGHT_BACKGROUND
    };
    // It has no owner until it is shown: a window that closes meanwhile would take it along, and wait for the handler.
    let popup = Popup::new(None, place, background)?;
    let drawing = Drawing {
        previewer,
        handler,
        popup,
        program,
    };
    let area = at_origin(place);
    match drawing.draw(request, area) {
        Ok(()) => Ok((drawing, area)),
        Err(refusal) => {
            drawing.close(HUNG);
            Err(refusal)
        }
    }
}

/// Closes the preview on screen when `goes` says so.
fn close_if(goes: impl FnOnce(&Shown) -> bool) {
    if HOST.with(|host| host.borrow().shown.as_ref().is_some_and(goes)) {
        close_current(HUNG);
    }
}

/// Closes the preview on screen, if there is one. Its handler gets `patience` to let go of the file.
fn close_current(patience: Duration) {
    // Nothing is borrowed during the calls, as messages they let in may come back into this module.
    if let Some(Shown { request, drawing, .. }) = HOST.with(|host| host.borrow_mut().shown.take()) {
        drawing.close(patience);
        // Until here the file was in use, and core has to know.
        drop(request);
    }
}

/// Tells the view of the preview on screen `event`.
fn tell_shown(event: Event) {
    HOST.with(|host| {
        if let Some(shown) = &host.borrow().shown {
            shown.request.hold.tell(event);
        }
    });
}

/// Why a request gets no preview.
#[derive(Debug, PartialEq, Eq)]
enum Refusal {
    /// There is none, and why.
    Unavailable(Reason),
    /// There is none yet, as its handler's program is busy, and what the view hears if that lasts.
    Busy(Reason),
    /// Windows marked the file as downloaded from the internet.
    Downloaded,
    /// No view waits for it any more.
    Unwanted,
}

impl Refusal {
    /// Tells the view that keeps the file by `hold`, if it waits.
    fn tell(self, hold: &Hold) {
        match self {
            Self::Unavailable(reason) | Self::Busy(reason) => hold.tell(Event::Unavailable(reason)),
            Self::Downloaded => hold.tell(Event::Downloaded),
            Self::Unwanted => {}
        }
    }
}

impl From<CallError> for Refusal {
    fn from(error: CallError) -> Self {
        let refusal = if is_busy(&error) { Self::Busy } else { Self::Unavailable };
        refusal(failure(&error))
    }
}

/// Why a handler that failed with `error` shows nothing.
fn failure(error: &CallError) -> Reason {
    if let Some(lost) = Lost::from_error(error) {
        return Reason::Stopped(lost);
    }
    let why = if is_busy(error) {
        t!("This kind of file's previewer is busy. Its app may be waiting for your answer in another window.")
    } else {
        in_words(error.code())
    };
    Reason::Failed {
        why,
        error: WithSources(error).to_string().into(),
    }
}

/// What is wrong when a handler gives `code`. Windows has no words for the codes that only handlers give.
fn in_words(code: HRESULT) -> SharedString {
    match code {
        E_PREVIEWHANDLER_DRM_FAIL => t!("Its rights management keeps Windows' previewer from showing it."),
        E_PREVIEWHANDLER_NOAUTH | E_ACCESSDENIED => t!("You don't have permission to read this file."),
        E_PREVIEWHANDLER_NOTFOUND => t!("This file doesn't exist (anymore)."),
        E_PREVIEWHANDLER_CORRUPT => t!("This file is damaged."),
        _ => couldnt_show(),
    }
}

/// Says that the handler can't show the file, for whatever reason.
fn couldnt_show() -> SharedString {
    t!("Windows' previewer couldn't show it.")
}
