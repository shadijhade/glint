//! Scrolling with the middle button, as a web browser does. The list, the grid and the columns share it.
//!
//! - **Held**: press the middle button and move away from where it went down, and the view scrolls toward the
//!   pointer, faster the farther it is ([`speed`]). Letting go stops it.
//! - **Clicked**: pressed and let go without moving, on a folder or an archive it opens it in a new tab, as before;
//!   anywhere else the scrolling stays on, steered by the pointer alone, until the next click, Esc, a turn of the
//!   wheel or another window coming to the front. The click that ends it goes no further.
//! - A mark shows where the button went down, and the pointer wears the up-and-down arrows while it lasts.
//!
//! A view keeps an `Option<Autoscroll>` ([`Autoscrolls`]), starts it from its middle-button press ([`press`]) and
//! draws [`layer`] while it is on.

use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::theme;
use std::time::{Duration, Instant};

/// A press that moves less than this far (pixels) before the button goes up is a click, as a press on an item
/// becomes a drag only past this far.
const CLICK_SLOP: f32 = crate::components::file_list::pointer::DRAG_AFTER;
/// How far the pointer may be from the mark, up or down, with the view at rest (pixels).
const REST: f32 = 12.;
/// How often the view moves while the scrolling is on: each frame at 60 Hz.
const TICK: Duration = Duration::from_millis(16);
/// A late step moves the view this much time's worth at most, so a stall doesn't end in a jump.
const LONGEST_STEP: Duration = Duration::from_millis(64);
/// The fastest the view goes, pixels a second.
const FASTEST: f32 = 8000.;
/// The mark's width and height (pixels).
const MARK: f32 = 28.;

/// How fast the view scrolls, pixels a second (down above zero), with the pointer `dy` pixels below the mark (above
/// it below zero): at rest within [`REST`] of it, then faster the farther it goes, slowly at first so a short way
/// past the mark can be read as it passes.
pub fn speed(dy: f32) -> f32 {
    let past = (dy.abs() - REST).max(0.);
    (past * (4. + past / 20.)).min(FASTEST).copysign(dy)
}

/// What the middle button is doing.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    /// It is down. `steered`: the pointer has left the click's slop, so letting go ends the scrolling.
    Held { steered: bool },
    /// It was clicked: the pointer steers until the next press.
    Free,
    /// A press ended the scrolling: its release is taken too, then the scrolling is gone.
    Ending(MouseButton),
}

/// The middle button's scrolling, while it is on.
pub struct Autoscroll {
    /// Where the button went down (window pixels): the mark.
    origin: Point<Pixels>,
    /// Where the pointer is now.
    pointer: Point<Pixels>,
    phase: Phase,
    /// What a click opens in a new tab: the folder or the archive the button went down on.
    opens: Option<String>,
    /// What scrolls: the list or the grid the button went down on.
    handle: ScrollHandle,
    /// Whether its window was the active one when it started: the scrolling ends when that changes.
    active: bool,
    /// When the view last moved, by the executor's clock.
    last: Option<Instant>,
    /// The task that moves the view every [`TICK`].
    ticker: Keep<Task<()>>,
    /// Esc, taken before the key bindings see it (in the list it would step back).
    escape: Keep<Subscription>,
}

/// A view that scrolls with the middle button.
pub trait Autoscrolls: Sized + 'static {
    /// Its middle-button scrolling: None while it is off.
    fn autoscroll(&mut self) -> &mut Option<Autoscroll>;
}

/// The middle button went down at `at`, over what `handle` scrolls, on `opens` (the folder or archive a click would
/// open in a new tab; None anywhere else). The scrolling starts, at rest until the pointer moves away from the mark.
pub fn press<V: Autoscrolls>(
    view: &mut V,
    at: Point<Pixels>,
    opens: Option<String>,
    handle: ScrollHandle,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let mut scroll = Autoscroll {
        origin: at,
        pointer: at,
        phase: Phase::Held { steered: false },
        opens,
        handle,
        active: window.is_window_active(),
        last: None,
        ticker: Keep::default(),
        escape: Keep::default(),
    };
    scroll.ticker.hold(cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor().timer(TICK).await;
            if !matches!(this.update_in(cx, step::<V>), Ok(true)) {
                break;
            }
        }
    }));
    let (this, ours) = (cx.weak_entity(), window.window_handle().window_id());
    scroll.escape.hold(cx.intercept_keystrokes(move |event, window, cx| {
        if event.keystroke.key == "escape" && window.window_handle().window_id() == ours {
            cx.stop_propagation();
            this.update(cx, |this, cx| end(this, cx)).ok();
        }
    }));
    *view.autoscroll() = Some(scroll);
    cx.notify();
}

/// One step: the view moves by the speed times the time since the last step. False once the scrolling is off.
fn step<V: Autoscrolls>(view: &mut V, window: &mut Window, cx: &mut Context<V>) -> bool {
    let now = cx.background_executor().now();
    let active = window.is_window_active();
    let Some(scroll) = view.autoscroll().as_mut() else {
        return false;
    };
    if active != scroll.active {
        // Another window came to the front (or this one did): it ends rather than scrolling on behind it.
        end(view, cx);
        return false;
    }
    let since = scroll
        .last
        .replace(now)
        .map_or(TICK, |last| now.saturating_duration_since(last));
    let dy = match scroll.phase {
        Phase::Held { .. } | Phase::Free => speed(f32::from(scroll.pointer.y - scroll.origin.y)),
        Phase::Ending(_) => 0.,
    };
    if dy != 0. && scroll_by(&scroll.handle, dy * since.min(LONGEST_STEP).as_secs_f32()) {
        cx.notify();
    }
    true
}

/// Scrolls `handle` by `dy` pixels (down above zero), no further than its content goes. False when it was already
/// as far as it goes.
fn scroll_by(handle: &ScrollHandle, dy: f32) -> bool {
    let most = f32::from(handle.max_offset().y).max(0.);
    let offset = handle.offset();
    let top = -f32::from(offset.y);
    let next = (top + dy).clamp(0., most);
    if (next - top).abs() < 0.01 {
        return false;
    }
    handle.set_offset(point(offset.x, px(-next)));
    true
}

/// The scrolling is over.
fn end<V: Autoscrolls>(view: &mut V, cx: &mut Context<V>) {
    if view.autoscroll().take().is_some() {
        cx.notify();
    }
}

/// Whether a move says the middle button is up. It names one held button, the left and the right one before the
/// middle one (the order GPUI reads Windows' flags in): with one of those held, the middle one isn't known.
fn middle_is_up(event: &MouseMoveEvent) -> bool {
    !matches!(
        event.pressed_button,
        Some(MouseButton::Left | MouseButton::Right | MouseButton::Middle)
    )
}

/// The pointer moved, anywhere in the window.
fn pointer_moved<V: Autoscrolls>(view: &mut V, event: &MouseMoveEvent, cx: &mut Context<V>) {
    let Some(scroll) = view.autoscroll().as_mut() else {
        return;
    };
    match scroll.phase {
        // The button went up where the window didn't hear it (before the listeners were in place): as if now.
        Phase::Held { .. } if middle_is_up(event) => {
            released(view, MouseButton::Middle, cx);
        }
        Phase::Held { steered } => {
            scroll.pointer = event.position;
            let (dx, dy) = (
                f32::from(event.position.x - scroll.origin.x),
                f32::from(event.position.y - scroll.origin.y),
            );
            if !steered && dx.hypot(dy) >= CLICK_SLOP {
                scroll.phase = Phase::Held { steered: true };
            }
        }
        Phase::Free => scroll.pointer = event.position,
        // Every button is up, and the release that ends it was not heard.
        Phase::Ending(_) if event.pressed_button.is_none() => end(view, cx),
        Phase::Ending(_) => {}
    }
}

/// A button went down while the scrolling is on. It ends it, and goes no further: a click on a row neither selects
/// nor opens it. Its release is taken too.
fn pressed<V: Autoscrolls>(view: &mut V, button: MouseButton, cx: &mut Context<V>) {
    if let Some(scroll) = view.autoscroll().as_mut() {
        scroll.phase = Phase::Ending(button);
        cx.notify();
    }
}

/// A button went up. The middle one, after a click: a folder or an archive opens in a new tab and the scrolling
/// ends, anywhere else the pointer steers from now on; after the pointer steered, the scrolling ends. The release
/// of a press that ended the scrolling: it is gone.
fn released<V: Autoscrolls>(view: &mut V, button: MouseButton, cx: &mut Context<V>) {
    let Some(scroll) = view.autoscroll().as_mut() else {
        return;
    };
    match scroll.phase {
        Phase::Held { steered: false } if button == MouseButton::Middle => {
            if let Some(path) = scroll.opens.take() {
                end(view, cx);
                crate::explorer::explorer(cx).update(cx, |explorer, cx| explorer.open_in_new_tab(&path, cx));
            } else {
                scroll.phase = Phase::Free;
            }
        }
        Phase::Held { steered: true } if button == MouseButton::Middle => end(view, cx),
        Phase::Ending(pressed) if pressed == button => end(view, cx),
        _ => {}
    }
}

/// What a view draws while the scrolling is on: the mark where the middle button went down, and the listeners on
/// the whole window that steer the scrolling and end it.
pub fn layer<V: Autoscrolls>(scroll: &Autoscroll, view: WeakEntity<V>, cx: &App) -> impl IntoElement + use<V> {
    let t = theme::tokens(cx);
    let half = px(MARK / 2.);
    let mark = matches!(scroll.phase, Phase::Held { .. } | Phase::Free).then(|| {
        deferred(
            anchored().position(scroll.origin - point(half, half)).child(
                col()
                    .id("autoscroll-mark")
                    .test_support()
                    .size(px(MARK))
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(t.popover)
                    .border_1()
                    .border_color(t.border)
                    .shadow(theme::elevation::floating(cx))
                    .text_color(t.muted_foreground)
                    .child(icon(IconName::ChevronUp).size(rems(0.75)))
                    .child(icon(IconName::ChevronDown).size(rems(0.75))),
            ),
        )
        .with_priority(Z_HINTS)
    });
    div()
        .absolute()
        .inset_0()
        .child(canvas(|_, _, _| {}, move |_, (), window, _| listen(&view, window)).size_full())
        .children(mark)
}

/// The window's listeners for this frame: the pointer steers, a press ends the scrolling (and is taken, with its
/// release), the middle button let go decides what a click was, and the wheel takes over.
fn listen<V: Autoscrolls>(view: &WeakEntity<V>, window: &mut Window) {
    window.set_window_cursor_style(CursorStyle::ResizeUpDown);
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                view.update(cx, |this, cx| pointer_moved(this, event, cx)).ok();
            }
        }
    });
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture {
                view.update(cx, |this, cx| pressed(this, event.button, cx)).ok();
                window.prevent_default();
                cx.stop_propagation();
            }
        }
    });
    window.on_mouse_event({
        let view = view.clone();
        move |event: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Capture {
                view.update(cx, |this, cx| released(this, event.button, cx)).ok();
                cx.stop_propagation();
            }
        }
    });
    window.on_mouse_event({
        let view = view.clone();
        move |_: &ScrollEvent, phase, _, cx| {
            // The scrolling ends, and the wheel scrolls.
            if phase == DispatchPhase::Capture {
                view.update(cx, |this, cx| end(this, cx)).ok();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_rests_near_the_mark_and_speeds_up_away_from_it() {
        for dy in [0., 5., -5., REST, -REST] {
            assert!(speed(dy).abs() < f32::EPSILON, "{dy}: {}", speed(dy));
        }
        // Toward the pointer: down below the mark, up above it, the same either way.
        assert!(speed(40.) > 0. && speed(-40.) < 0.);
        assert!((speed(40.) + speed(-40.)).abs() < f32::EPSILON);
        // Faster the farther until the fastest, a few lines a second just past the mark.
        let mut last = 0.;
        for dy in (13..2000).step_by(7) {
            let now = speed(glint_model::num::nearest_f32(dy));
            assert!(
                now > last || (now - FASTEST).abs() < f32::EPSILON,
                "{dy}: {now} after {last}"
            );
            last = now;
        }
        assert!(speed(REST + 10.) < 100., "{}", speed(REST + 10.));
        assert!((speed(1.0e6) - FASTEST).abs() < f32::EPSILON);
    }
}
