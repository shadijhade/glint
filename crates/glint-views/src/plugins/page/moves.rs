//! A picture that the person moves about in, such as a map, or a model that turns: they drag it or press the arrow keys, and
//! see it larger or smaller with Ctrl and the wheel, two fingers, or + and −. Its plugin draws what there is to see then.

use super::picture::Shown;
use super::{Room, track};
use crate::components::preview::ZoomCommand;
use crate::kit::prelude::*;
use crate::stage::{NOTCH, Notches};
use crate::t;
use glint_model::plugins::page::{By, Moves};
use gpui_kit::{HitboxBehavior, Keystroke, MouseDownEvent, MouseMoveEvent, PinchEvent, ScrollEvent};
use std::cell::Cell;
use std::rc::Rc;

/// How far an arrow key drags it, as a part of its width or its height, and how far with Shift.
const STEP: f64 = 0.05;
const LARGE_STEP: f64 = 0.25;

/// How many times as large it is after a notch of the wheel, or a key.
const LARGER: f64 = 1.2;

/// The person moved what is in a picture, and this function is there for that.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moved {
    pub(super) function: String,
    pub(super) by: By,
}

impl EventEmitter<Moved> for Shown {}

/// What a picture is moved by.
pub(super) struct Hand {
    moves: Moves,
    room: Room,
    focus: FocusHandle,
    /// Where the picture is, and where the pointer was last while it holds that.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    held: Option<Point<Pixels>>,
}

impl Hand {
    pub(super) fn new(moves: Moves, room: Room, cx: &App) -> Self {
        Self {
            moves,
            room,
            focus: cx.focus_handle().tab_stop(true),
            bounds: Rc::default(),
            held: None,
        }
    }

    /// Has these `moves` for those before.
    pub(super) fn take(&mut self, moves: &Moves) {
        self.moves.clone_from(moves);
        if self.moves.drag.is_none() {
            self.held = None;
        }
    }

    /// Whether what is in the picture can be moved.
    pub(super) const fn can_move(&self) -> bool {
        self.moves.drag.is_some() || self.moves.zoom.is_some()
    }

    /// The keyboard on the picture.
    pub(super) const fn focus(&self) -> &FocusHandle {
        &self.focus
    }

    /// What a key does, for who hears that there is a picture.
    pub(super) fn keys(&self) -> Option<SharedString> {
        match (&self.moves.drag, &self.moves.zoom) {
            (Some(_), Some(_)) => Some(t!("The arrow keys move it, and + and − make it larger or smaller.")),
            (Some(_), None) => Some(t!("The arrow keys move it.")),
            (None, Some(_)) => Some(t!("+ and − make it larger or smaller.")),
            (None, None) => None,
        }
    }
}

/// How `keystroke` moves what is in a picture.
fn moved_by(keystroke: &Keystroke) -> Option<By> {
    match ZoomCommand::of(keystroke) {
        Some(ZoomCommand::In) => return Some(By::Zoom(LARGER)),
        Some(ZoomCommand::Out) => return Some(By::Zoom(LARGER.recip())),
        Some(ZoomCommand::Fit | ZoomCommand::Actual) | None => {}
    }
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform {
        return None;
    }
    let step = if modifiers.shift { LARGE_STEP } else { STEP };
    Some(match keystroke.key.as_str() {
        "left" => By::Drag(-step, 0.),
        "right" => By::Drag(step, 0.),
        "up" => By::Drag(0., -step),
        "down" => By::Drag(0., step),
        _ => return None,
    })
}

impl Shown {
    /// Tells that the person moved it, if there is a function for that. Whether there is.
    fn moved(&self, by: By, cx: &mut Context<Self>) -> bool {
        let moves = &self.hand.moves;
        let function = match by {
            By::Drag(..) => &moves.drag,
            By::Zoom(_) => &moves.zoom,
        };
        let Some(function) = function.clone() else {
            return false;
        };
        cx.emit(Moved { function, by });
        true
    }

    fn grab(&mut self, event: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.hand.moves.drag.is_some() {
            self.hand.held = Some(event.position);
            cx.notify();
        }
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(from) = self.hand.held else {
            return;
        };
        // A button let go outside the window never said so.
        if !event.dragging() {
            return self.let_go(cx);
        }
        let room = self.hand.bounds.get().size;
        let by = event.position - from;
        if room.width > Pixels::ZERO && room.height > Pixels::ZERO && by != Point::default() {
            self.hand.held = Some(event.position);
            let part = |by: Pixels, of: Pixels| f64::from(by / of);
            self.moved(By::Drag(part(by.x, room.width), part(by.y, room.height)), cx);
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.hand.held.take().is_some() {
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if moved_by(&event.keystroke).is_some_and(|by| self.moved(by, cx)) {
            cx.stop_propagation();
        }
    }

    /// Has the keyboard on the block `around` the picture move that, if it can be moved.
    pub(super) fn with_keys(&self, around: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let hand = &self.hand;
        let Some(keys) = hand.keys() else {
            return around;
        };
        around
            .aria_description(keys)
            .track_focus(&hand.focus)
            .on_key_down(cx.listener(Self::key))
            // With a press the keyboard stays where it is, as with Glint's own pictures: in the files, whose arrow keys go
            // on to the next one.
            .when(hand.room == Room::Pane, |around| {
                around.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            })
    }

    /// Has the pointer move what is in the picture, which is `drawn`, if it can be moved.
    pub(super) fn with_hand(&self, drawn: Stateful<Div>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let hand = &self.hand;
        if !hand.can_move() {
            return drawn;
        }
        let follows = track::follows(hand.bounds.clone(), hand.held.is_some(), Self::dragged, cx);
        drawn
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|shown, _, _, cx| shown.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|shown, _, _, cx| shown.let_go(cx)))
            .map(|drawn| match (&hand.moves.drag, hand.held) {
                (Some(_), Some(_)) => drawn.cursor_grabbing(),
                (Some(_), None) => drawn.cursor_grab(),
                (None, _) => drawn,
            })
            .relative()
            .child(follows)
            .children(hand.moves.zoom.is_some().then(|| zooms(cx)))
            .children(focus_ring(&hand.focus, window, cx))
    }
}

/// Takes the wheel with Ctrl, and two fingers, over the picture that this lies on. It does so before what the picture is
/// in hears of them, which would scroll.
fn zooms(cx: &Context<Shown>) -> impl IntoElement + use<> {
    let this = cx.weak_entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal).id,
        move |_, picture, window, _| {
            let zoomed = move |times: f64, cx: &mut App| {
                this.update(cx, |shown, cx| shown.moved(By::Zoom(times), cx)).ok();
                cx.stop_propagation();
            };
            let pinched = zoomed.clone();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.modifiers.control && picture.should_handle_scroll(window) {
                    zoomed(LARGER.powf(f64::from(Notches::of_wheel(&event.delta) / NOTCH)), cx);
                }
            });
            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && picture.should_handle_scroll(window) {
                    pinched(f64::from((1. + event.delta).max(0.1)), cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_moves_what_is_in_a_picture() {
        let by = |key| moved_by(&Keystroke::parse(key).expect("a key"));
        assert_eq!(by("left"), Some(By::Drag(-STEP, 0.)));
        assert_eq!(by("shift-down"), Some(By::Drag(0., LARGE_STEP)));
        assert_eq!(by("+"), Some(By::Zoom(LARGER)));
        assert_eq!(by("-"), Some(By::Zoom(LARGER.recip())));
        for other in ["ctrl-left", "alt-up", "0", "1", "a", "enter"] {
            assert_eq!(by(other), None, "{other}");
        }
    }
}
