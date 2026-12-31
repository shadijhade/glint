//! What the thumb of a slider goes along, or the line between two pictures: from the start of the line to its end, which
//! is at the left in Arabic.
//!
//! A press on it puts the thumb there and a drag moves it, also once the pointer has left it.

use crate::components::preview::player::engine::across;
use crate::i18n;
use crate::kit::prelude::*;
use gpui_kit::{MouseDownEvent, MouseMoveEvent};
use std::cell::Cell;
use std::rc::Rc;

/// Where it was drawn last, and whether the pointer holds what is on it.
#[derive(Default)]
pub(super) struct Track {
    bounds: Rc<Cell<Bounds<Pixels>>>,
    is_held: bool,
}

impl Track {
    /// Whether the pointer holds what is on it.
    pub(super) fn is_held(&self) -> bool {
        self.is_held
    }
}

/// A view with something on a track.
pub(super) trait OnTrack: Sized + 'static {
    fn track(&mut self) -> &mut Track;

    /// The person takes it to `share` of the way, from 0 to 1.
    fn go_to(&mut self, share: f64, cx: &mut Context<Self>);
}

/// Where a key takes what is on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Step {
    /// By so many steps.
    By(f64),
    /// By a large one, or back by it.
    Large(f64),
    /// To the start, or to the end.
    To(f64),
}

impl Step {
    /// An arrow is one step (up is more, as is the arrow towards the end), and Page Up and Page Down are a large one.
    pub(super) fn of(event: &KeyDownEvent) -> Option<Self> {
        if event.keystroke.modifiers.modified() {
            return None;
        }
        let (more, less) = if i18n::is_rtl() {
            ("left", "right")
        } else {
            ("right", "left")
        };
        Some(match event.keystroke.key.as_str() {
            "up" => Self::By(1.),
            "down" => Self::By(-1.),
            key if key == more => Self::By(1.),
            key if key == less => Self::By(-1.),
            "pageup" => Self::Large(1.),
            "pagedown" => Self::Large(-1.),
            "home" => Self::To(0.),
            "end" => Self::To(1.),
            _ => return None,
        })
    }
}

/// The person pressed on it.
pub(super) fn grab<V: OnTrack>(view: &mut V, event: &MouseDownEvent, cx: &mut Context<V>) {
    view.track().is_held = true;
    follow(view, event.position.x, cx);
    cx.notify();
}

/// They let go. Where the pointer is then doesn't matter, and a press let go at once is over before a frame has drawn it
/// as held.
pub(super) fn let_go<V: OnTrack>(view: &mut V, cx: &mut Context<V>) {
    if std::mem::take(&mut view.track().is_held) {
        cx.notify();
    }
}

fn follow<V: OnTrack>(view: &mut V, x: Pixels, cx: &mut Context<V>) {
    let bounds = view.track().bounds.get();
    let share = across(
        f32::from(x),
        f32::from(bounds.origin.x),
        f32::from(bounds.size.width),
        i18n::is_rtl(),
    );
    view.go_to(share, cx);
}

fn dragged<V: OnTrack>(view: &mut V, event: &MouseMoveEvent, cx: &mut Context<V>) {
    // A button let go outside the window never said so.
    if event.pressed_button == Some(MouseButton::Left) {
        follow(view, event.position.x, cx);
    } else {
        let_go(view, cx);
    }
}

/// What tells the track of `view` where it is drawn, and follows the pointer while that holds what is on it.
pub(super) fn probe<V: OnTrack>(view: &mut V, cx: &Context<V>) -> impl IntoElement + use<V> {
    let track = view.track();
    follows(track.bounds.clone(), track.is_held, dragged, cx)
}

/// What says in `bounds` where it is drawn, and while the pointer holds something tells the view how that is `dragged`:
/// every move in the window, not only those over what it is drawn on.
pub(super) fn follows<V: 'static>(
    bounds: Rc<Cell<Bounds<Pixels>>>,
    is_held: bool,
    dragged: fn(&mut V, &MouseMoveEvent, &mut Context<V>),
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let this = cx.weak_entity();
    canvas(
        move |now, _, _| bounds.set(now),
        move |_, (), window, _| {
            if !is_held {
                return;
            }
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    this.update(cx, |view, cx| dragged(view, event, cx)).ok();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}
