//! The preview pane's view of files Glint can't show itself, such as Office documents and fonts, which the preview
//! handler Windows has for the type draws in its own process, as in File Explorer.
//!
//! GDI-drawn handlers are invisible as children of GPUI's DirectComposition window, so each one draws in an owned
//! pop-up kept over the pane. The pop-up follows the window, and hides while something covers the pane ([`hide`]).
//! Like File Explorer, it keeps away from files downloaded from the internet, as previewing one can leak credentials,
//! and from everything when Glint runs as administrator.
//!
//! Calls into a handler pump messages, so they run from jobs posted to the UI thread, never inside a GPUI callback. A
//! watchdog cancels a call that hangs for 15 seconds, and that handler isn't used again this session.

use crate::core_bridge;
use crate::t;
use crate::unheard::{Unheard, unheard};
use glint_model::format::now_ms;
use glint_win::CallError;
use glint_win::com::CallCanceller;
use glint_win::popup::Popup;
use glint_win::preview::{Colors, PreviewHandler, Previewer};
use glint_win::subclass::{self, Message, Next, Subclass};
use glint_win::window::{Hwnd, Point, Rect, Show};
use gpui_kit::{Bounds, Pixels, Window};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, Once, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{RPC_E_CALL_CANCELED, RPC_E_DISCONNECTED, S_FALSE};
use windows::Win32::UI::Shell::{IPreviewHandlerFrame, IPreviewHandlerFrame_Impl, PREVIEWHANDLERFRAMEINFO};
use windows::Win32::UI::WindowsAndMessaging::{WM_DPICHANGED, WM_MOVE, WM_SHOWWINDOW, WM_SIZE, WM_WINDOWPOSCHANGED};
use windows::core::{ComObject, Result as WinResult};

/// A handler that takes longer than this in one call is stopped, and not used again this session.
const HUNG: Duration = Duration::from_secs(15);
/// HTML and mail previewers run a browser engine on the file, which would load what a page or a message links to:
/// Glint's own preview shows the HTML types, and mail is text.
const SKIPPED: [&str; 7] = ["htm", "html", "xhtml", "mht", "mhtml", "eml", "svg"];
/// The pane's colors in the dark theme, for a handler that takes colors.
const DARK: Colors = Colors {
    background: 0x001C_1C1C,
    text: 0x00F2_F2F2,
};
/// The pane's background in the light theme.
const LIGHT_BACKGROUND: u32 = 0x00FF_FFFF;

/// What happened to a preview, sent on the channel [`show`] returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// The preview is on screen (or will be as soon as it's placed).
    Ready,
    /// No preview, and why (empty when the type simply has no previewer).
    Unavailable {
        /// Why there is none, or empty when the type has no previewer.
        reason: String,
    },
    /// No preview because Windows marked the file as downloaded from the internet. Once the mark is taken off,
    /// a new [`show`] previews it.
    Downloaded,
    /// Glint let the file go because it is about to rename, move or recycle it; the preview is gone.
    Released,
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
    HOOK.call_once(|| glint_core::host::previews::set_release_hook(release));
}

/// Shows `path` over `bounds` (the pane's rectangle in the window's client area, in logical pixels; None
/// keeps it hidden until [`set_rect`]) for the claimant `claimant` (the preview pane or Quick Look: the
/// newest call wins). `dark` picks the handler's background and text colors. Call from the UI thread.
///
/// Returns at once: the handler is created from a posted job. The receiver gets [`Event::Ready`],
/// [`Event::Unavailable`] or [`Event::Downloaded`], and [`Event::Released`] later if core needs the file.
///
/// # Errors
///
/// [`PreviewError::NoWindow`] when the window has no Win32 handle yet.
pub fn show(
    window: &Window,
    claimant: u32,
    bounds: Option<Bounds<Pixels>>,
    path: &str,
    dark: bool,
) -> Result<async_channel::Receiver<Event>, PreviewError> {
    let owner = Hwnd::from(core_bridge::hwnd_of(window).ok_or(PreviewError::NoWindow)?);
    init();
    install_subclass(owner);
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    HOST.with(|host| {
        host.borrow_mut().wanted = Wanted {
            claimant,
            rect: bounds.map(Logical::from_bounds),
            covered: false,
        }
    });
    let (reply, events) = async_channel::unbounded();
    let path = path.to_string();
    // Known to core's release hook from now on, not only once the handler has it: a rename asked for while
    // the open job waits must wait for it too.
    lock(&PENDING_PATHS).push(path.clone());
    core_bridge::post_to_ui(move || {
        serialized(move || {
            let pending = path.clone();
            open_job(generation, claimant, owner, &path, dark, &reply);
            let mut paths = lock(&PENDING_PATHS);
            if let Some(i) = paths.iter().position(|p| *p == pending) {
                paths.swap_remove(i);
            }
        });
    });
    Ok(events)
}

/// Moves and resizes the preview to `bounds` (logical pixels in the window's client area) when the pane
/// moves or changes size. Cheap to call every frame: nothing happens unless the rectangle changed.
pub fn set_rect(claimant: u32, bounds: Bounds<Pixels>) {
    let rect = Logical::from_bounds(bounds);
    let changed = HOST.with(|host| {
        let mut host = host.borrow_mut();
        if host.wanted.claimant != claimant || host.wanted.rect == Some(rect) {
            return false;
        }
        host.wanted.rect = Some(rect);
        true
    });
    if changed {
        post_apply();
    }
}

/// Hides the preview while something covers the pane (a menu, a dialog, the palette). [`reveal`] undoes it.
pub fn hide(claimant: u32) {
    set_covered(claimant, true);
}

/// Shows the preview again after [`hide`].
pub fn reveal(claimant: u32) {
    set_covered(claimant, false);
}

/// Ends the preview of `claimant`'s (unless another claimant took over): the handler is unloaded and its
/// window destroyed. Nothing is waited for.
pub fn unload(claimant: u32) {
    let ours = HOST.with(|host| {
        let mut host = host.borrow_mut();
        let ours = host.wanted.claimant == claimant;
        if ours {
            host.wanted.rect = None;
            // A show still waiting to open is superseded.
            GENERATION.fetch_add(1, Ordering::SeqCst);
        }
        ours
    });
    // Out of sight now; the handler is unloaded from the posted job.
    if ours {
        follow();
    }
    core_bridge::post_to_ui(move || serialized(move || close_job(claimant)));
}

/// Whether Windows has a preview handler this module would use for a file like `path`.
#[cfg(test)]
#[must_use]
pub fn has_handler(path: &str) -> bool {
    handler_for(path).is_some()
}

fn set_covered(claimant: u32, covered: bool) {
    let changed = HOST.with(|host| {
        let mut host = host.borrow_mut();
        if host.wanted.claimant != claimant || host.wanted.covered == covered {
            return false;
        }
        host.wanted.covered = covered;
        true
    });
    if changed {
        // Hiding is immediate and needs no COM; showing again goes through the normal placement.
        if covered {
            follow();
        } else {
            post_apply();
        }
    }
}

/// Before Glint moves, renames or deletes `paths`: a handler may hold one of them open. Called by core
/// from any thread; waits (briefly) for the UI thread to let go.
fn release(paths: &[String]) {
    let named = |held: &str| paths.iter().any(|p| p.eq_ignore_ascii_case(held));
    let holds = lock(&SHOWN_PATH).as_deref().is_some_and(named) || lock(&PENDING_PATHS).iter().any(|p| named(p));
    if !holds {
        return;
    }
    if ON_UI_THREAD.with(Cell::get) {
        // Already on the UI thread: nobody else can run the job, so don't wait for it.
        let paths = paths.to_vec();
        serialized(move || release_job(&paths));
        return;
    }
    let (done, wait) = channel();
    let paths = paths.to_vec();
    // `done` goes when the job has run, not when it was queued: behind an open that is inside a handler call
    // it runs later, and core must not touch the file before.
    core_bridge::post_to_ui(move || {
        serialized(move || {
            release_job(&paths);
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

    /// The rectangle in screen coordinates, at the window's current scale (client logical px times DPI / 96).
    fn on_screen(self, owner: Hwnd) -> Rect {
        let dpi = owner.dpi();
        let scale = if dpi == 0 {
            1.0
        } else {
            glint_model::num::nearest_f32(dpi) / 96.0
        };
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

/// What the views asked for, kept even while the handler is still opening.
#[derive(Clone, Copy)]
struct Wanted {
    claimant: u32,
    rect: Option<Logical>,
    covered: bool,
}

/// The preview on screen.
struct Shown {
    claimant: u32,
    path: String,
    previewer: Previewer,
    handler: PreviewHandler,
    popup: Popup,
    owner: Hwnd,
    /// The size last given to the handler, in physical pixels.
    size: (i32, i32),
    reply: async_channel::Sender<Event>,
}

struct Host {
    wanted: Wanted,
    shown: Option<Shown>,
    /// The pop-up and the window it is owned by, while a preview has one (the placement needs no more).
    tracked: Option<(Hwnd, Hwnd)>,
    /// Handlers that hung or failed this session: not tried again.
    bad: Vec<Previewer>,
}

thread_local! {
    /// The preview on screen and what is wanted next. Per thread, because its handlers are COM objects that live on
    /// the UI thread.
    static HOST: RefCell<Host> = const { RefCell::new(Host {
        wanted: Wanted { claimant: 0, rect: None, covered: false },
        shown: None,
        tracked: None,
        bad: Vec::new(),
    }) };
    /// Jobs that arrived while another was inside a handler call (which pumps messages).
    static QUEUE: RefCell<VecDeque<Box<dyn FnOnce()>>> = const { RefCell::new(VecDeque::new()) };
    /// Whether a job is running, so that [`serialized`] queues the next one. Per thread, like the jobs.
    static RUNNING: Cell<bool> = const { Cell::new(false) };
    /// Whether a placement job is already posted, so that a burst of moves posts one. Per thread, like the jobs.
    static APPLY_QUEUED: Cell<bool> = const { Cell::new(false) };
    /// Set by [`ui_ready`] on the UI thread.
    static ON_UI_THREAD: Cell<bool> = const { Cell::new(false) };
}

/// Bumped by every show and unload, so a show that has been overtaken is not made at all (arrowing through
/// files asks for many previews and only the last matters).
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// When a call into a handler started (ms since the epoch), 0 when none is running.
static BUSY: AtomicU64 = AtomicU64::new(0);
/// The file on screen, for core's release hook, which runs on other threads.
static SHOWN_PATH: Mutex<Option<String>> = Mutex::new(None);
/// Files asked for whose open job hasn't finished yet (one entry per show in flight).
static PENDING_PATHS: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `job` now, or after the job running now if that one is inside a handler call: those pump messages,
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
    // Process-wide: the first thread made ready starts the one watchdog thread.
    static WATCHDOG: Once = Once::new();
    if ON_UI_THREAD.with(|on| on.replace(true)) {
        return;
    }
    // GPUI has usually put the thread in an apartment already, and then it stays in that one.
    glint_win::com::sta();
    // Without cancelling, the watchdog could only watch a hung handler.
    if let Ok(canceller) = CallCanceller::enable() {
        WATCHDOG.call_once(|| {
            glint_core::named_thread("glint-preview-watchdog", move || watchdog(canceller));
        });
    }
}

/// Cancels a call into a handler that hangs, so the UI thread comes back.
fn watchdog(canceller: CallCanceller) -> ! {
    glint_win::com::mta();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let since = BUSY.load(Ordering::Relaxed);
        if since != 0
            && now_ms().cast_unsigned().saturating_sub(since) > u64::try_from(HUNG.as_millis()).unwrap_or(u64::MAX)
        {
            BUSY.store(0, Ordering::Relaxed);
            // The call may have ended since BUSY was read, and then there is none to cancel.
            let _ = canceller.cancel();
        }
    }
}

/// A call into the handler, watched by the watchdog.
///
/// # Errors
///
/// Any error from `call`.
fn watched<T>(call: impl FnOnce() -> Result<T, CallError>) -> Result<T, CallError> {
    BUSY.store(now_ms().cast_unsigned(), Ordering::Relaxed);
    let result = call();
    BUSY.store(0, Ordering::Relaxed);
    result
}

/// The watchdog cancelled the call, or the handler's process went away: that handler isn't used again.
fn broken<T>(result: &Result<T, CallError>) -> bool {
    result
        .as_ref()
        .is_err_and(|e| e.code() == RPC_E_CALL_CANCELED || e.code() == RPC_E_DISCONNECTED)
}

/// The preview handler for files like `path`, unless the type is one Glint keeps away from.
fn handler_for(path: &str) -> Option<Previewer> {
    let ext = Path::new(path).extension()?.to_str()?.to_lowercase();
    if SKIPPED.contains(&ext.as_str()) {
        return None;
    }
    Previewer::for_extension(&ext)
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

/// Where the pop-up goes ([`place_popup`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Placing {
    /// Off the screen.
    Hidden,
    /// Shown at the top-left corner of the rectangle (screen), its size as it is: it follows the window.
    MovedTo(Rect),
    /// Shown over the rectangle (screen), sized to it: the pane changed.
    Over(Rect),
}

impl Placing {
    /// `placing` where the pop-up may be on screen (`may_show`), or hidden.
    fn when(shown: bool, placing: Placing) -> Placing {
        if shown { placing } else { Placing::Hidden }
    }
}

/// Puts the pop-up where `placing` says, and shows or hides it.
fn place_popup(popup: Hwnd, placing: Placing) {
    // The calls fail only for a pop-up that is gone, which needs no place.
    let _ = match placing {
        Placing::Hidden => {
            popup.show(Show::Hidden);
            return;
        }
        Placing::MovedTo(at) => popup.show_at(Point { x: at.left, y: at.top }),
        Placing::Over(at) => popup.show_in(at),
    };
}

/// Whether the pop-up may be on screen: something wanted it, nothing covers it, and the window is up.
fn may_show(wanted: &Wanted, owner: Hwnd) -> bool {
    let up = owner.is_window() && owner.is_visible() && !owner.is_minimized();
    up && wanted.rect.is_some() && !wanted.covered
}

/// Keeps the pop-up over its pane: called when the window moves, resizes, minimizes or restores. Only
/// moves and shows or hides; the size changes with the pane (`apply`).
fn follow() {
    let target = HOST.with(|host| {
        let host = host.borrow();
        let (popup, owner) = host.tracked?;
        Some((popup, owner, host.wanted.rect, may_show(&host.wanted, owner)))
    });
    let Some((popup, owner, rect, visible)) = target else {
        return;
    };
    let at = rect.map_or_else(Rect::default, |r| r.on_screen(owner));
    place_popup(popup, Placing::when(visible, Placing::MovedTo(at)));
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
        let host = host.borrow();
        let (popup, owner) = host.tracked?;
        let shown = host.shown.as_ref();
        Some((
            popup,
            owner,
            host.wanted,
            shown.map(|s| s.size),
            shown.map(|s| s.handler.clone()),
        ))
    });
    let Some((popup, owner, wanted, size, handler)) = target else {
        return;
    };
    let Some(rect) = wanted.rect else {
        place_popup(popup, Placing::Hidden);
        return;
    };
    let at = rect.on_screen(owner);
    let now = (at.right - at.left, at.bottom - at.top);
    place_popup(popup, Placing::when(may_show(&wanted, owner), Placing::Over(at)));
    if let (Some(handler), true) = (handler, size.is_some_and(|size| size != now)) {
        let inside = Rect {
            left: 0,
            top: 0,
            right: now.0,
            bottom: now.1,
        };
        // No borrow is held: the call pumps messages, which may come back into this module. A handler that fails
        // keeps its old size.
        let _ = watched(|| handler.set_rect(inside));
        HOST.with(|host| {
            if let Some(shown) = host.borrow_mut().shown.as_mut().filter(|s| s.popup.handle() == popup) {
                shown.size = now;
            }
        });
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
    fn message(_: Hwnd, message: &Message, next: Next<'_>) -> isize {
        let answer = next.pass();
        // GPUI has handled the message; now the pop-up follows. Minimizing hides it with its owner.
        if matches!(
            message.id(),
            WM_WINDOWPOSCHANGED | WM_MOVE | WM_SIZE | WM_SHOWWINDOW | WM_DPICHANGED
        ) {
            follow();
        }
        answer
    }

    fn destroyed(window: Hwnd) {
        // The pop-up, which the window owns, goes with it.
        serialized_close_now(window);
    }
}

/// The owner is being destroyed: drop what we hold without calling the handler (the apartment may be
/// going too), and destroy the pop-up.
fn serialized_close_now(owner: Hwnd) {
    let shown = HOST.with(|host| {
        let mut host = host.borrow_mut();
        if host.shown.as_ref().is_some_and(|s| s.owner == owner) {
            host.tracked = None;
            host.shown.take()
        } else {
            None
        }
    });
    if let Some(shown) = shown {
        *SHOWN_PATH.lock().unwrap_or_else(PoisonError::into_inner) = None;
        drop(shown.popup);
        unheard(shown.reply.try_send(Event::Released), Unheard::Left);
    }
}

fn open_job(generation: u64, claimant: u32, owner: Hwnd, path: &str, dark: bool, reply: &async_channel::Sender<Event>) {
    // The replies go to a viewer that may have closed meanwhile.
    let unavailable = |reason: String| {
        unheard(reply.try_send(Event::Unavailable { reason }), Unheard::Left);
    };
    if GENERATION.load(Ordering::SeqCst) != generation {
        // Overtaken by a later show or an unload.
        return unavailable(String::new());
    }
    // The same file for another claimant (Quick Look closing): it moves.
    let same = HOST.with(|host| {
        let mut host = host.borrow_mut();
        match host.shown.as_mut().filter(|s| s.path.eq_ignore_ascii_case(path)) {
            Some(shown) => {
                shown.claimant = claimant;
                shown.reply = reply.clone();
                true
            }
            None => false,
        }
    });
    if same {
        apply();
        unheard(reply.try_send(Event::Ready), Unheard::Left);
        return;
    }
    close_current(false);
    match open(claimant, path, owner, dark, reply) {
        Ok(()) => {
            // A handler can take the keyboard (Office does): the list keeps it.
            owner.focus();
            apply();
            unheard(reply.try_send(Event::Ready), Unheard::Left);
        }
        Err(Refusal::Unavailable(reason)) => unavailable(reason),
        Err(Refusal::Downloaded) => unheard(reply.try_send(Event::Downloaded), Unheard::Left),
    }
}

/// Why [`open`] made no preview.
enum Refusal {
    /// Words for the person saying why; empty when the type simply has no previewer.
    Unavailable(String),
    /// Windows marked the file as downloaded from the internet.
    Downloaded,
}

/// For `?` on errors already worded for the person, such as the pop-up failing to open.
impl From<String> for Refusal {
    fn from(reason: String) -> Self {
        Refusal::Unavailable(reason)
    }
}

fn close_job(claimant: u32) {
    let ours = HOST.with(|host| host.borrow().shown.as_ref().is_some_and(|s| s.claimant == claimant));
    if ours {
        close_current(false);
    }
}

fn release_job(paths: &[String]) {
    let holds = HOST.with(|host| {
        host.borrow()
            .shown
            .as_ref()
            .map(|s| paths.iter().any(|p| p.eq_ignore_ascii_case(&s.path)))
    });
    if holds == Some(true) {
        close_current(true);
    }
}

/// Why `path` gets no preview, or the preview made, hidden until `apply` places it.
///
/// # Errors
///
/// [`Refusal::Downloaded`] for a file Windows marked as downloaded from the internet; otherwise words for the
/// person saying why there is no preview, empty when the type simply has none.
fn open(
    claimant: u32,
    path: &str,
    owner: Hwnd,
    dark: bool,
    reply: &async_channel::Sender<Event>,
) -> Result<(), Refusal> {
    if glint_win::process::is_admin() {
        let reason = t!("Windows' previewers don't run while Glint runs as administrator.");
        return Err(Refusal::Unavailable(reason.to_string()));
    }
    if glint_core::xray::zone_of(Path::new(path)).is_some_and(|zone| zone >= 3) {
        return Err(Refusal::Downloaded);
    }
    let Some(previewer) = handler_for(path) else {
        return Err(Refusal::Unavailable(String::new()));
    };
    if HOST.with(|host| host.borrow().bad.contains(&previewer)) {
        let reason = t!("This kind of file's previewer stopped responding. Open it to see it.");
        return Err(Refusal::Unavailable(reason.to_string()));
    }
    let wanted = HOST.with(|host| host.borrow().wanted);
    let at = wanted.rect.map_or(
        Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        },
        |r| r.on_screen(owner),
    );
    let (width, height) = ((at.right - at.left).max(1), (at.bottom - at.top).max(1));
    let background = if dark { DARK.background } else { LIGHT_BACKGROUND };
    let popup = Popup::new(Some(owner), at, background).map_err(|e| e.message())?;
    let inside = Rect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    let frame: IPreviewHandlerFrame = ComObject::new(Frame).to_interface();
    let handler = watched(|| {
        PreviewHandler::open(
            previewer,
            Path::new(path),
            popup.handle(),
            inside,
            &frame,
            dark.then_some(DARK),
        )
    });
    if broken(&handler) {
        HOST.with(|host| host.borrow_mut().bad.push(previewer));
    }
    let handler = match handler {
        Ok(handler) => handler,
        Err(e) => {
            let reason = t!("Windows' previewer couldn't show it: {reason}", reason = e.message());
            return Err(Refusal::Unavailable(reason.to_string()));
        }
    };
    HOST.with(|host| {
        let mut host = host.borrow_mut();
        host.tracked = Some((popup.handle(), owner));
        host.shown = Some(Shown {
            claimant,
            path: path.to_string(),
            previewer,
            handler,
            popup,
            owner,
            size: (width, height),
            reply: reply.clone(),
        });
    });
    *SHOWN_PATH.lock().unwrap_or_else(PoisonError::into_inner) = Some(path.to_string());
    Ok(())
}

/// Unloads the handler and destroys its pop-up. `released` tells the view the file was let go for core.
fn close_current(released: bool) {
    let Some(shown) = HOST.with(|host| {
        let mut host = host.borrow_mut();
        host.tracked = None;
        host.shown.take()
    }) else {
        return;
    };
    *SHOWN_PATH.lock().unwrap_or_else(PoisonError::into_inner) = None;
    shown.popup.handle().show(Show::Hidden);
    // No borrow is held during the calls: they pump messages.
    let unloaded = watched(|| shown.handler.unload());
    if broken(&unloaded) {
        HOST.with(|host| host.borrow_mut().bad.push(shown.previewer));
    }
    drop(shown.popup);
    if released {
        unheard(shown.reply.try_send(Event::Released), Unheard::Left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::num::saturating_i32;
    use glint_win::message::pump;

    #[test]
    fn text_files_have_a_windows_previewer() {
        assert!(has_handler("C:\\notes\\readme.txt"));
        assert!(
            handler_for("C:\\notes\\README.TXT").is_some(),
            "the lookup ignores case"
        );
    }

    #[test]
    fn files_without_a_previewer_or_with_a_browser_engine_have_none() {
        assert!(!has_handler("C:\\notes\\no extension"));
        assert!(!has_handler("C:\\notes\\page.html"));
        assert!(!has_handler("C:\\notes\\mail.eml"));
        assert!(!has_handler("C:\\notes\\unknown.zzqqxx"));
    }

    #[test]
    fn pdf_lookup_does_not_fail_or_panic() {
        // Edge's PDF previewer is registered on most PCs but not all; either answer is fine, a crash is not.
        let _ = handler_for("C:\\docs\\report.pdf");
    }

    #[test]
    fn logical_rectangles_become_physical_screen_rectangles() {
        let window = test_window(false);
        let owner = window.handle();
        let origin = owner
            .client_to_screen(Point::default())
            .expect("the window's client area is on the screen");
        let at = Logical {
            x: 10.0,
            y: 20.0,
            width: 100.0,
            height: 50.0,
        }
        .on_screen(owner);
        let dpi = owner.dpi().max(96);
        let scale = glint_model::num::nearest_f32(dpi) / 96.0;
        assert_eq!(at.left, origin.x + saturating_i32((10.0 * scale).round()));
        assert_eq!(at.top, origin.y + saturating_i32((20.0 * scale).round()));
        assert_eq!(
            at.right - at.left,
            saturating_i32((110.0 * scale).round() - (10.0 * scale).round())
        );
    }

    #[test]
    fn the_subclass_moves_a_tracked_popup_with_its_owner() {
        let window = test_window(true);
        let owner = window.handle();
        install_subclass(owner);
        let pane = Logical {
            x: 25.0,
            y: 15.0,
            width: 160.0,
            height: 90.0,
        };
        let popup = Popup::new(Some(owner), pane.on_screen(owner), DARK.background).expect("a pop-up window");
        let handle = popup.handle();
        HOST.with(|host| {
            let mut host = host.borrow_mut();
            host.wanted = Wanted {
                claimant: 1,
                rect: Some(pane),
                covered: false,
            };
            host.tracked = Some((handle, owner));
        });
        follow();
        assert!(handle.is_visible(), "the pop-up shows over its pane");
        let first = handle.rect().expect("the pop-up's rectangle");
        assert_eq!(first, pane.on_screen(owner), "it starts over the pane");

        let (left, top) = off_screen();
        owner
            .show_at(Point {
                x: left + 420,
                y: top + 310,
            })
            .expect("the owner moves");
        pump();
        let moved = handle.rect().expect("the pop-up's rectangle");
        assert_eq!(
            moved,
            pane.on_screen(owner),
            "the pop-up sits over the pane after the owner moved"
        );
        assert_ne!(first.left, moved.left, "it really moved");
        assert_eq!(
            moved.right - moved.left,
            first.right - first.left,
            "following keeps the size"
        );

        // A cover hides it, revealing shows it again.
        HOST.with(|host| host.borrow_mut().wanted.covered = true);
        follow();
        assert!(!handle.is_visible(), "a cover hides it");
        HOST.with(|host| host.borrow_mut().wanted.covered = false);
        follow();
        assert!(handle.is_visible(), "revealing shows it again");

        // A hidden owner (as when minimized) hides the pop-up.
        owner.show(Show::Hidden);
        pump();
        assert!(!handle.is_visible(), "a hidden owner hides the pop-up");

        HOST.with(|host| host.borrow_mut().tracked = None);
    }

    /// A point to the right of and below every monitor, where a window shows nothing on the screen.
    fn off_screen() -> (i32, i32) {
        let monitors = glint_win::window::monitors();
        let right = monitors.iter().map(|m| m.right).max().unwrap_or(0);
        let bottom = monitors.iter().map(|m| m.bottom).max().unwrap_or(0);
        (right.saturating_add(4000), bottom.saturating_add(4000))
    }

    /// A pop-up's owner at [`off_screen`], shown only when `shown` is true. It is itself a pop-up, which has no
    /// taskbar button and leaves the user's windows alone.
    fn test_window(shown: bool) -> Popup {
        glint_win::com::sta();
        let (left, top) = off_screen();
        let at = Rect {
            left,
            top,
            right: left + 800,
            bottom: top + 600,
        };
        let owner = Popup::new(None, at, LIGHT_BACKGROUND).expect("a test window");
        if shown {
            owner.handle().show_in(at).expect("the test window shows");
        }
        owner
    }

    #[test]
    fn the_pending_queue_keeps_jobs_in_order() {
        let order = std::rc::Rc::new(RefCell::new(Vec::new()));
        let (a, b, c) = (order.clone(), order.clone(), order.clone());
        serialized(move || {
            a.borrow_mut().push(1);
            // Arrives while the first is running (as when a handler call pumps messages).
            serialized(move || b.borrow_mut().push(3));
            c.borrow_mut().push(2);
        });
        assert_eq!(*order.borrow(), vec![1, 2, 3]);
    }

    #[test]
    fn release_ignores_paths_when_nothing_is_shown() {
        // No UI thread, no job posted, no wait.
        *SHOWN_PATH.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let started = std::time::Instant::now();
        release(&["C:\\a.txt".to_string()]);
        assert!(started.elapsed() < Duration::from_millis(500));
    }
}
