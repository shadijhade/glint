//! The Quick Search window itself: made hidden ahead of time, then shown and hidden.
//!
//! It is never destroyed while Glint runs, so the shortcut brings it up at once. [`prepare`] makes it once, hidden;
//! [`warm`] does that a second after the main window; [`toggle`] and [`summon`] show it; [`hide`] puts it away and
//! [`close`] destroys it when no tray keeps Glint running. It is 640 x 440 in the interface's own pixels, without a
//! title bar, on top while open, and sized and centered for its monitor each time it is shown. Win32 calls never run
//! inside a GPUI callback (docs/architecture/ui.md): the ones that send messages are posted with
//! [`core_bridge::post_to_ui`].

use super::{QuickSearch, QuickSearchEvent};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::{core_bridge, interface_size, state};
use glint_core::fsx::{Unreported, unreported};
use glint_model::num::saturating_i32;
use glint_win::window::{Hwnd, Rect, Show, foreground};
use std::sync::atomic::{AtomicBool, Ordering};

/// The label core knows this window by (`window("quick")`), for `open_item`'s owner and drag-out.
pub(super) const LABEL: &str = "quick";
/// The window's size in logical pixels (`inner_size(640.0, 440.0)`).
const WIDTH: f32 = 640.;
const HEIGHT: f32 = 440.;

/// Whether the window has been shown and not put away since. Set synchronously by [`summon`] and [`hide`], so a
/// second call before the posted job has run still sees what the first decided. One per process, as there is one
/// Quick Search window.
static SHOWN: AtomicBool = AtomicBool::new(false);

/// The window, once [`prepare`] has made it.
struct QuickWindow {
    handle: AnyWindowHandle,
    view: Entity<QuickSearch>,
    /// Its HWND, for the posted jobs (which can't hold a `Window`).
    hwnd: Hwnd,
    _subscriptions: Vec<Subscription>,
}

impl Global for QuickWindow {}

/// What the rest of Glint listens to: the things Quick Search asks of it.
pub struct QuickSearchHub;

impl EventEmitter<QuickSearchEvent> for QuickSearchHub {}

/// The hub, in a global ([`init`]).
struct Hub(Entity<QuickSearchHub>);

impl Global for Hub {}

/// Start-up: binds Quick Search's keys and makes the hub its events come out of. Call once, after
/// `shortcuts::init`. Subscribe to the returned hub for [`QuickSearchEvent::Reveal`].
pub fn init(cx: &mut App) -> Entity<QuickSearchHub> {
    super::bind_keys(cx);
    if let Some(hub) = cx.try_global::<Hub>() {
        return hub.0.clone();
    }
    let hub = cx.new(|_| QuickSearchHub);
    cx.set_global(Hub(hub.clone()));
    hub
}

/// Makes the window now, hidden, if it isn't there: the first press of the shortcut then shows a window that
/// already exists. Does nothing when it is there. Say why on failure; the shortcut then tries again.
pub(super) fn prepare(cx: &mut App) {
    if cx.has_global::<QuickWindow>() {
        return;
    }
    match make(cx) {
        Ok(window) => cx.set_global(window),
        Err(error) => glint_core::crash::note(format_args!("couldn't make the Quick Search window: {error}")),
    }
}

/// Whether the shortcut or the tray is on, which is when the window is wanted ahead of time.
fn wanted(cx: &App) -> bool {
    let settings = state::settings(cx);
    settings.quick_shortcut.as_deref().is_some_and(|s| !s.trim().is_empty())
        || settings.startup.keep_in_tray
        || crate::platform::tray::keep_running()
}

/// Makes the window a second after the call (the main window has just shown its first folder, and the two
/// mustn't start together) when the shortcut or the tray is on, and whenever one is turned on later
/// (`warm`, and `quick_configure`'s making it when the shortcut was set). Call once, from start-up.
pub fn warm(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
        cx.update(|cx| {
            if wanted(cx) {
                prepare(cx);
            }
            cx.observe_global::<state::UiState>(|cx| {
                if wanted(cx) {
                    prepare(cx);
                }
            })
            .detach();
        });
    })
    .detach();
}

/// Why [`make`] couldn't make the window.
#[derive(Debug, thiserror::Error)]
enum MakeError {
    /// GPUI refused to open the window or to reach it, with its message.
    #[error("{0}")]
    Open(String),
    /// The window has no native handle.
    #[error("the window has no handle")]
    NoHandle,
}

/// Opens the Quick Search window, hidden.
///
/// # Errors
///
/// When the window can't be opened or has no native handle.
fn make(cx: &mut App) -> Result<QuickWindow, MakeError> {
    let bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        // Made hidden and not taking the keyboard: it is shown when summoned.
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };
    let (handle, view) = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        core_bridge::register_window(cx, LABEL, window);
        cx.new(|cx| QuickSearch::new(window, cx))
    })
    .map_err(|e| MakeError::Open(format!("{e:#}")))?;

    let hwnd: Hwnd = handle
        .update(cx, |_, window, cx| {
            // Alt+F4 and the system menu's Close put it away; the window lives as long as Glint does.
            window.on_window_should_close(cx, |_, cx| {
                hide(cx);
                false
            });
            core_bridge::hwnd_of(window)
        })
        .map_err(|e| MakeError::Open(format!("{e:#}")))?
        .ok_or(MakeError::NoHandle)?;
    let subscription = cx.subscribe(&view, |_, event: &QuickSearchEvent, cx| {
        hide(cx);
        if let (QuickSearchEvent::Reveal { .. }, Some(hub)) = (event, cx.try_global::<Hub>().map(|h| h.0.clone())) {
            hub.update(cx, |_, cx| cx.emit(event.clone()));
        }
    });
    // Leaving core's window list when this view goes away with its window.
    let released = view.update(cx, |_, cx| {
        cx.on_release(|_, cx| core_bridge::unregister_window(cx, LABEL))
    });
    Ok(QuickWindow {
        handle,
        view,
        hwnd,
        _subscriptions: vec![subscription, released],
    })
}

/// Brings Quick Search over whatever is in front (making the window first if it isn't there), empty of
/// nothing: it shows what it showed last, with the query selected to type over, until the index has answered that
/// again.
///
/// Call it from the tray's and the shortcut's callbacks and a `--quick-search` launch. Not from inside a
/// callback of Quick Search's own window.
pub(super) fn summon(cx: &mut App) {
    prepare(cx);
    let Some((handle, view, hwnd)) = cx
        .try_global::<QuickWindow>()
        .map(|w| (w.handle, w.view.clone(), w.hwnd))
    else {
        return;
    };
    // Summoned over an Open or Save As dialog: a folder chosen goes to that dialog. It reads the foreground
    // window, so it comes before this window takes it.
    glint_core::dialogs::note_dialog();
    SHOWN.store(true, Ordering::SeqCst);
    // A window without a title bar has square corners until it asks for others.
    Frame::of(cx).give(hwnd);
    core_bridge::post_to_ui(move || show_now(hwnd));
    handle
        .update(cx, |_, window, cx| view.update(cx, |quick, cx| quick.shown(window, cx)))
        .ok();
}

/// The shortcut's and the tray's press: shows the window, or puts it away when it is up and in front.
pub fn toggle(cx: &mut App) {
    let up = SHOWN.load(Ordering::SeqCst)
        && cx
            .try_global::<QuickWindow>()
            .is_some_and(|w| foreground() == Some(w.hwnd));
    if up {
        hide(cx);
    } else {
        summon(cx);
    }
}

/// Puts the window away (it stays, hidden). Safe anywhere, including inside GPUI callbacks.
pub(super) fn hide(cx: &mut App) {
    SHOWN.store(false, Ordering::SeqCst);
    if let Some(hwnd) = cx.try_global::<QuickWindow>().map(|w| w.hwnd) {
        core_bridge::post_to_ui(move || hwnd.show(Show::Hidden));
    }
}

/// Whether the window is up (shown and not put away since).
pub fn is_shown() -> bool {
    SHOWN.load(Ordering::SeqCst)
}

/// Closes the window for good: when Glint closes its main window without the tray keeping it running, the
/// hidden search window mustn't keep it alive (GPUI quits when the last window closes).
pub fn close(cx: &mut App) {
    SHOWN.store(false, Ordering::SeqCst);
    if cx.has_global::<QuickWindow>() {
        let window = cx.remove_global::<QuickWindow>();
        window.handle.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// Whether `handle` is the Quick Search window, so a "last window closed" check can leave it out.
pub fn is_quick_window(cx: &App, handle: AnyWindowHandle) -> bool {
    cx.try_global::<QuickWindow>().is_some_and(|w| w.handle == handle)
}

/// The corner of a `size` window that centers it on `monitor` (left, top, right, bottom). Saturating, so nonsense
/// rectangles can't overflow.
pub(in crate::components) fn centered_on(monitor: (i32, i32, i32, i32), width: i32, height: i32) -> (i32, i32) {
    let (left, top, right, bottom) = monitor;
    let x = left.saturating_add(right.saturating_sub(left).saturating_sub(width) / 2);
    let y = top.saturating_add(bottom.saturating_sub(top).saturating_sub(height) / 2);
    (x, y)
}

/// The width and height on the screen of a window whose content is `content` wide and high in the interface's own pixels,
/// when one of these takes `scale` of the screen's: room for the content and a `border` around that, and no more than `most`.
pub(in crate::components) fn size_at(
    content: (f32, f32),
    scale: f32,
    border: (i32, i32),
    most: (i32, i32),
) -> (i32, i32) {
    let one = |content: f32, border: i32, most: i32| {
        saturating_i32((content * scale).round())
            .saturating_add(border)
            .min(most)
    };
    (one(content.0, border.0, most.0), one(content.1, border.1, most.1))
}

/// Centers the window on the monitor it is on (`center()`), at the size the interface has there now. A window that has
/// gone stays as it is.
fn place(hwnd: Hwnd) {
    let (Ok(rect), Ok(content), Ok(screen), Ok(free)) = (
        hwnd.rect(),
        hwnd.client_size(),
        hwnd.monitor_area(),
        hwnd.monitor_work_area(),
    ) else {
        return;
    };
    let size = |r: Rect| (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
    let whole = size(rect);
    let border = (whole.0.saturating_sub(content.0), whole.1.saturating_sub(content.1));
    let scale = interface_size::scale_at(hwnd.dpi());
    let (width, height) = size_at((WIDTH, HEIGHT), scale, border, size(free));
    let (left, top) = centered_on((screen.left, screen.top, screen.right, screen.bottom), width, height);
    let place = Rect {
        left,
        top,
        right: left.saturating_add(width),
        bottom: top.saturating_add(height),
    };
    unreported(hwnd.move_to(place), Unreported::Cosmetic);
}

/// Placed, shown and brought forward. Runs from the message pump.
fn show_now(hwnd: Hwnd) {
    place(hwnd);
    crate::platform::launch::bring_forward(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_is_as_large_as_the_interface_and_no_larger_than_its_monitor() {
        let at = |scale, border| size_at((WIDTH, HEIGHT), scale, border, (1920, 1032));
        assert_eq!(at(1., (0, 0)), (640, 440));
        assert_eq!(at(1.5, (2, 1)), (962, 661));
        // Twice as large on a monitor at 125%: as high as it can be.
        assert_eq!(at(2.5, (0, 0)), (1600, 1032));
    }

    #[test]
    fn the_window_is_centered_on_its_monitor() {
        // A 1920 x 1080 monitor with the window 640 x 440 on it.
        assert_eq!(centered_on((0, 0, 1920, 1080), 640, 440), (640, 320));
        // A second monitor to the left (negative coordinates) and one above.
        assert_eq!(centered_on((-1920, 0, 0, 1080), 640, 440), (-1280, 320));
        assert_eq!(centered_on((0, -1080, 1920, 0), 640, 440), (640, -760));
        // A window bigger than the monitor hangs over evenly, and nonsense can't overflow.
        assert_eq!(centered_on((0, 0, 400, 300), 640, 440), (-120, -70));
        assert_eq!(
            centered_on((i32::MIN, i32::MIN, i32::MAX, i32::MAX), i32::MAX, 0).0,
            i32::MIN
        );
    }
}
