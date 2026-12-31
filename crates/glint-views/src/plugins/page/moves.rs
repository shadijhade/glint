//! A picture that the person moves about in, such as a map, or a model that turns: they drag it or press the arrow keys, and
//! see it larger or smaller with Ctrl and the wheel, two fingers, or + and −. Its plugin draws what there is to see then.
//! One that a drag turns can be moved aside too, with another button, or with Shift.
//!
//! There can be handles on it too, each of which is moved by itself, and it can be something to draw on.

use super::picture::Shown;
use super::{Room, track};
use crate::components::preview::ZoomCommand;
use crate::kit::prelude::*;
use crate::plugins::settles::is_meant;
use crate::stage::{NOTCH, Notches};
use crate::{t, theme};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::plugins::page::{By, Handle, Moves};
use gpui_kit::{
    CursorStyle, HitboxBehavior, Keystroke, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PinchEvent, ScrollEvent,
};
use std::cell::Cell;
use std::rc::Rc;

/// How far an arrow key drags it, as a part of its width or its height, and how far with Shift.
const STEP: f64 = 0.05;
const LARGE_STEP: f64 = 0.25;

/// How many of its own steps a handle goes with an arrow key and Shift.
const STRIDE: f64 = 5.;

/// How many times as large it is after a notch of the wheel, or a key.
const LARGER: f64 = 1.2;

/// How large a handle is, and one that the pointer holds.
const GRIP: Pixels = px(18.);
const HELD_GRIP: Pixels = px(24.);

/// How far from the middle of a handle a press still takes hold of it.
const REACH: f32 = 22.;

/// How far the pointer goes with the right button down before that moves the picture. A press that goes less far opens the
/// menu, where there is one.
const STAYS: f32 = 3.;

/// How near two places are that are the same to a plugin, which rounds them or has a color for each.
const SAME: f64 = 0.03;

/// How many places it is remembered of that a plugin heard of them.
const LATELY: usize = 32;

/// The person moved what is in a picture, and this function is there for that.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moved {
    pub(super) function: String,
    pub(super) by: By,
}

impl EventEmitter<Moved> for Shown {}

/// A place in a picture: how far it is from the left and from the top, from 0 to 1.
type Place = (f64, f64);

/// The place that is nearer or farther with a key.
const MIDDLE: Place = (0.5, 0.5);

/// What the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// The picture, with where the pointer was last.
    Picture(Point<Pixels>),
    /// The picture, to move it aside, and whether it has been moved.
    Pan(Point<Pixels>, bool),
    /// The handle of this number, so far from its middle.
    Handle(usize, Point<Pixels>),
    /// A pen, and whether that is on the picture now.
    Pen(bool),
}

/// A handle that the person moves. It is seen where they have it at once: its plugin hears of that, and says a moment later
/// where it is by then. Only where the plugin keeps it from there it is seen where that has it.
struct Carried {
    number: usize,
    at: Place,
    /// Where the plugin heard that it is.
    told: Vec<Place>,
    is_elsewhere: bool,
}

/// What a picture is moved by.
pub(super) struct Hand {
    moves: Moves,
    room: Room,
    /// The keyboard on the picture, and on each of its handles.
    focus: FocusHandle,
    grips: Vec<FocusHandle>,
    /// Where the picture is.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    held: Option<Held>,
    /// The button that it is held with.
    button: MouseButton,
    carried: Option<Carried>,
    /// Whether the plugin has yet to say how it is after what was moved last.
    waits: bool,
}

impl Hand {
    pub(super) fn new(moves: Moves, room: Room, cx: &App) -> Self {
        let grip = |_: &Handle| cx.focus_handle().tab_stop(true);
        Self {
            grips: moves.handles.iter().map(grip).collect(),
            moves,
            room,
            focus: cx.focus_handle().tab_stop(true),
            bounds: Rc::default(),
            held: None,
            button: MouseButton::Left,
            carried: None,
            waits: false,
        }
    }

    /// Has these `moves` for those before.
    pub(super) fn take(&mut self, moves: &Moves, cx: &App) {
        self.moves.clone_from(moves);
        let count = moves.handles.len();
        self.grips.resize_with(count, || cx.focus_handle().tab_stop(true));
        let is_there = match self.held {
            Some(Held::Picture(_)) => moves.drag.is_some(),
            Some(Held::Pan(..)) => moves.pan.is_some(),
            Some(Held::Handle(number, _)) => moves.carry.is_some() && number < count,
            Some(Held::Pen(_)) => moves.draw.is_some(),
            None => true,
        };
        if !is_there {
            self.held = None;
        }
        let Some(carried) = &mut self.carried else {
            return;
        };
        match moves.handles.get(carried.number) {
            Some(handle) => {
                let is_near = |place: &Place| {
                    let (across, down) = *place;
                    (across - handle.across).hypot(down - handle.down) < SAME
                };
                carried.is_elsewhere = !carried.told.iter().any(is_near);
            }
            None => self.carried = None,
        }
    }

    /// Nothing runs any more that would say where something is: each handle is where the plugin has it, but for one that the
    /// pointer still holds.
    pub(super) fn rests(&mut self) {
        self.waits = false;
        if !matches!(self.held, Some(Held::Handle(..))) {
            self.carried = None;
        }
    }

    /// Whether the handles can be moved.
    fn has_handles(&self) -> bool {
        self.moves.carry.is_some() && !self.moves.handles.is_empty()
    }

    /// Whether all that is in the picture can be moved together.
    fn moves_whole(&self) -> bool {
        self.moves.drag.is_some() || self.moves.pan.is_some() || self.moves.zoom.is_some()
    }

    /// Whether what is in the picture can be moved, or drawn.
    pub(super) fn can_move(&self) -> bool {
        self.moves_whole() || self.moves.draw.is_some() || self.has_handles()
    }

    /// The keyboard on the picture, or on the first of its handles, where one of them does something with it.
    pub(super) fn keyboard(&self) -> Option<&FocusHandle> {
        if self.moves_whole() {
            Some(&self.focus)
        } else if self.has_handles() {
            self.grips.first()
        } else {
            None
        }
    }

    /// What a key does, for who hears that there is a picture.
    pub(super) fn keys(&self) -> Option<SharedString> {
        let keys = match (&self.moves.drag, &self.moves.zoom) {
            (Some(_), Some(_)) => Some(t!("The arrow keys move it, and + and − make it larger or smaller.")),
            (Some(_), None) => Some(t!("The arrow keys move it.")),
            (None, Some(_)) => Some(t!("+ and − make it larger or smaller.")),
            (None, None) => None,
        };
        let aside = (self.moves.pan.is_some()).then(|| t!("With Ctrl the arrow keys move it aside."));
        match (keys, aside) {
            (Some(keys), Some(aside)) => Some(format!("{keys} {aside}").into()),
            (keys, aside) => keys.or(aside),
        }
    }

    /// Which place in the picture `position` is, and whether it is on that at all. Past its edge it is the nearest there.
    fn place(&self, position: Point<Pixels>) -> Option<(Place, bool)> {
        let bounds = self.bounds.get();
        if bounds.size.width <= Pixels::ZERO || bounds.size.height <= Pixels::ZERO {
            return None;
        }
        let from = position - bounds.origin;
        let (across, down) = (from.x / bounds.size.width, from.y / bounds.size.height);
        let place = (f64::from(across.clamp(0., 1.)), f64::from(down.clamp(0., 1.)));
        Some((place, bounds.contains(&position)))
    }

    /// How far it is `from` one position `to` another: to the right as a part of the picture's width, and down as one of its
    /// height. None when the two are the same.
    fn gone(&self, from: Point<Pixels>, to: Point<Pixels>) -> Option<(f64, f64)> {
        let room = self.bounds.get().size;
        let by = to - from;
        let has_room = room.width > Pixels::ZERO && room.height > Pixels::ZERO;
        (has_room && by != Point::default()).then(|| (f64::from(by.x / room.width), f64::from(by.y / room.height)))
    }

    /// Where the handle of this `number` is seen.
    fn place_of(&self, number: usize, handle: &Handle) -> Place {
        match &self.carried {
            Some(carried) if carried.number == number && !carried.is_elsewhere => carried.at,
            _ => (handle.across, handle.down),
        }
    }

    /// The handle that a press at `position` takes hold of, and how far from its middle that is. Of two in one place it is
    /// the upper one, which is seen. Where there is nothing else to do with the picture it is the nearest one, which leaps
    /// to the pointer then.
    fn grabs(&self, position: Point<Pixels>) -> Option<(usize, Option<Point<Pixels>>)> {
        if !self.has_handles() {
            return None;
        }
        let bounds = self.bounds.get();
        let off = |(number, handle): (usize, &Handle)| {
            let (across, down) = self.place_of(number, handle);
            let across = bounds.size.width * nearest_f32(across);
            let down = bounds.size.height * nearest_f32(down);
            let off = position - (bounds.origin + point(across, down));
            (number, off, f32::from(off.x).hypot(f32::from(off.y)))
        };
        let each = self.moves.handles.iter().enumerate().rev().map(off);
        let (number, off, far) = each.min_by(|one, other| one.2.total_cmp(&other.2))?;
        if far <= REACH {
            return Some((number, Some(off)));
        }
        let is_all = self.moves.drag.is_none() && self.moves.draw.is_none();
        is_all.then_some((number, None))
    }
}

/// To have it so many `times` as large, with this place of it in sight.
fn zoom(times: f64, (across, down): Place) -> By {
    By::Zoom { times, across, down }
}

/// How `keystroke` moves what is in a picture.
fn moved_by(keystroke: &Keystroke) -> Option<By> {
    match ZoomCommand::of(keystroke) {
        Some(ZoomCommand::In) => return Some(zoom(LARGER, MIDDLE)),
        Some(ZoomCommand::Out) => return Some(zoom(LARGER.recip(), MIDDLE)),
        Some(ZoomCommand::Fit | ZoomCommand::Actual) | None => {}
    }
    let modifiers = keystroke.modifiers;
    if modifiers.alt || modifiers.platform {
        return None;
    }
    let step = if modifiers.shift { LARGE_STEP } else { STEP };
    let (across, down) = match keystroke.key.as_str() {
        "left" => (-step, 0.),
        "right" => (step, 0.),
        "up" => (0., -step),
        "down" => (0., step),
        _ => return None,
    };
    Some(if modifiers.control {
        By::Pan(across, down)
    } else {
        By::Drag(across, down)
    })
}

impl Shown {
    /// Tells that the person moved it, if there is a function for that. Whether there is.
    fn moved(&mut self, by: By, cx: &mut Context<Self>) -> bool {
        let moves = &self.hand.moves;
        let function = match &by {
            By::Drag(..) => &moves.drag,
            By::Pan(..) => &moves.pan,
            By::Zoom { .. } => &moves.zoom,
            By::Handle { .. } => &moves.carry,
            By::Line { .. } => &moves.draw,
            // Nothing in a picture has a level: that is of what a look is made with by hand.
            By::Level(_) => &None,
        };
        let Some(function) = function.clone() else {
            return false;
        };
        self.hand.waits = true;
        cx.emit(Moved { function, by });
        true
    }

    /// What was moved is where the plugin has it now ([`Hand::rests`]).
    pub(super) fn rests(&mut self, cx: &mut Context<Self>) {
        self.hand.rests();
        cx.notify();
    }

    /// The person moves the handle of this `number` to `at`.
    fn carry(&mut self, number: usize, at: Place, cx: &mut Context<Self>) {
        let before = self.hand.carried.take();
        let before = before.filter(|carried| carried.number == number);
        let mut carried = before.unwrap_or(Carried {
            number,
            at,
            told: Vec::new(),
            is_elsewhere: false,
        });
        if carried.told.len() >= LATELY {
            carried.told.remove(0);
        }
        carried.told.push(at);
        carried.at = at;
        self.hand.carried = Some(carried);
        let by = By::Handle {
            handle: number,
            across: at.0,
            down: at.1,
        };
        self.moved(by, cx);
        cx.notify();
    }

    /// The person presses a button on it. With the left one they move, draw or drag what is there, and with another one, or
    /// with Shift, they move all of it aside.
    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_left = event.button == MouseButton::Left;
        let pans = self.hand.moves.pan.is_some() && (!is_left || event.modifiers.shift);
        let is_held = self.hand.held.is_some() && self.hand.button != event.button;
        let is_meant = is_meant(("plugin-picture", cx.entity_id()), event.click_count, window);
        if is_held || !is_meant || !(is_left || pans) {
            return;
        }
        let Some((place, _)) = self.hand.place(event.position) else {
            return;
        };
        self.hand.button = event.button;
        if pans {
            self.hand.held = Some(Held::Pan(event.position, false));
        } else if let Some((number, off)) = self.hand.grabs(event.position) {
            self.hand.held = Some(Held::Handle(number, off.unwrap_or_default()));
            if self.hand.room != Room::Pane
                && let Some(grip) = self.hand.grips.get(number)
            {
                window.focus(grip, cx);
                // What the picture is on would have the keyboard next.
                window.prevent_default();
            }
            if off.is_none() {
                self.carry(number, place, cx);
            }
        } else if self.hand.moves.draw.is_some() {
            self.hand.held = Some(Held::Pen(true));
            self.draws(vec![place], (true, false), cx);
        } else if self.hand.moves.drag.is_some() {
            self.hand.held = Some(Held::Picture(event.position));
        }
        cx.notify();
    }

    /// The person draws a `line` on it, which begins or ends with that.
    fn draws(&mut self, line: Vec<Place>, (begins, ends): (bool, bool), cx: &mut Context<Self>) {
        self.moved(By::Line { line, begins, ends }, cx);
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(held) = self.hand.held else {
            return;
        };
        // A button let go outside the window never said so.
        if event.pressed_button != Some(self.hand.button) {
            return self.let_go(cx);
        }
        match held {
            Held::Picture(from) => {
                if let Some((across, down)) = self.hand.gone(from, event.position) {
                    self.hand.held = Some(Held::Picture(event.position));
                    self.moved(By::Drag(across, down), cx);
                }
            }
            Held::Pan(from, has_moved) => {
                let off = event.position - from;
                let stays = f32::from(off.x).hypot(f32::from(off.y)) < STAYS;
                if !has_moved && stays {
                    return;
                }
                if let Some((across, down)) = self.hand.gone(from, event.position) {
                    self.hand.held = Some(Held::Pan(event.position, true));
                    self.moved(By::Pan(across, down), cx);
                }
            }
            Held::Handle(number, off) => {
                if let Some((place, _)) = self.hand.place(event.position - off) {
                    self.carry(number, place, cx);
                }
            }
            // A line that leaves the picture ends there, and another begins where the pointer comes back.
            Held::Pen(was_on) => {
                let Some((place, is_on)) = self.hand.place(event.position) else {
                    return;
                };
                if was_on || is_on {
                    self.draws(vec![place], (!was_on, !is_on), cx);
                }
                self.hand.held = Some(Held::Pen(is_on));
            }
        }
    }

    /// The person lets go of a button, on the picture or beside it.
    fn released(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.hand.held.is_none() || event.button != self.hand.button {
            return;
        }
        // It was no press that opens a menu.
        if matches!(self.hand.held, Some(Held::Pan(_, true))) {
            cx.stop_propagation();
        }
        self.let_go(cx);
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        let Some(held) = self.hand.held.take() else {
            return;
        };
        if held == Held::Pen(true) {
            self.draws(Vec::new(), (false, true), cx);
        }
        if !self.hand.waits {
            self.hand.rests();
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if moved_by(&event.keystroke).is_some_and(|by| self.moved(by, cx)) {
            cx.stop_propagation();
        }
    }

    /// A key with the keyboard on the handle of this `number`: an arrow moves it, and Space or Enter draws where it is.
    fn key_on(&mut self, number: usize, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let Some(handle) = self.hand.moves.handles.get(number) else {
            return;
        };
        let (across, down) = self.hand.place_of(number, handle);
        let step = handle.step * if modifiers.shift { STRIDE } else { 1. };
        let (across, down) = match event.keystroke.key.as_str() {
            "left" => (across - step, down),
            "right" => (across + step, down),
            "up" => (across, down - step),
            "down" => (across, down + step),
            "space" | "enter" if self.hand.moves.draw.is_some() => {
                self.draws(vec![(across, down)], (true, true), cx);
                cx.stop_propagation();
                return;
            }
            _ => return,
        };
        self.carry(number, (across.clamp(0., 1.), down.clamp(0., 1.)), cx);
        cx.stop_propagation();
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
                around.on_any_mouse_down(|_, window, _| window.prevent_default())
            })
    }

    /// Has the pointer move what is in the picture, which is `drawn`, if it can be moved.
    pub(super) fn with_hand(&self, drawn: Stateful<Div>, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let hand = &self.hand;
        if !hand.can_move() {
            return drawn;
        }
        let follows = track::follows(hand.bounds.clone(), hand.held.is_some(), Self::dragged, cx);
        let grip = |(number, handle)| self.grip(number, handle, window, cx);
        let grips: Vec<AnyElement> = hand.moves.handles.iter().enumerate().map(grip).collect();
        let hears = |drawn: Stateful<Div>, button| {
            drawn
                .on_mouse_down(button, cx.listener(Self::grab))
                .on_mouse_up(button, cx.listener(Self::released))
                .on_mouse_up_out(button, cx.listener(Self::released))
        };
        let buttons = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];
        let held_by = if hand.moves.pan.is_some() {
            &buttons[..]
        } else {
            &buttons[..1]
        };
        held_by
            .iter()
            .copied()
            .fold(drawn, hears)
            .map(
                |drawn| match (hand.moves.drag.as_ref().or(hand.moves.pan.as_ref()), hand.held) {
                    _ if hand.moves.draw.is_some() => drawn.cursor(CursorStyle::Crosshair),
                    (Some(_), Some(_)) => drawn.cursor_grabbing(),
                    (Some(_), None) => drawn.cursor_grab(),
                    (None, _) if hand.has_handles() => drawn.cursor_pointer(),
                    (None, _) => drawn,
                },
            )
            .relative()
            .child(follows)
            .children(hand.moves.zoom.is_some().then(|| zooms(cx)))
            .children(focus_ring(&hand.focus, window, cx))
            .children(grips)
    }

    /// The handle of this `number`, on the picture it is on.
    fn grip(&self, number: usize, handle: &Handle, window: &Window, cx: &Context<Self>) -> AnyElement {
        let hand = &self.hand;
        let (across, down) = hand.place_of(number, handle);
        let is_held = matches!(hand.held, Some(Held::Handle(held, _)) if held == number);
        let large = if is_held { HELD_GRIP } else { GRIP };
        let percent = |part: f64| format_decimal(part * 100., 0);
        let place = t!(
            "{x}% from the left, {y}% from the top",
            x = percent(across),
            y = percent(down)
        );
        let label = SharedString::from(handle.label.clone());
        let tip = label.clone();
        let t = theme::tokens(cx);
        let focus = hand.grips.get(number);
        let has_keyboard = focus.is_some_and(|focus| focus.is_focused(window)) && window.last_input_was_keyboard();
        div()
            .id(("plugin-picture-handle", number))
            .role(Role::Slider)
            .aria_label(label)
            .aria_value(place)
            .aria_description(t!("The arrow keys move it."))
            .test_support()
            .absolute()
            .left(relative(nearest_f32(across)))
            .top(relative(nearest_f32(down)))
            .ml(-large / 2.)
            .mt(-large / 2.)
            .size(large)
            .rounded_full()
            // White within a shadow, which is seen on every picture.
            .border_2()
            .border_color(if has_keyboard { t.ring } else { white() })
            .bg(handle.color.map_or(t.primary, theme::of_color))
            .shadow_md()
            .when_some(focus, InteractiveElement::track_focus)
            .on_key_down(cx.listener(move |shown, event, _, cx| shown.key_on(number, event, cx)))
            .when(!is_held, |grip| {
                grip.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            })
            .into_any_element()
    }
}

/// Takes the wheel with Ctrl, and two fingers, over the picture that this lies on. It does so before what the picture is
/// in hears of them, which would scroll.
fn zooms(cx: &Context<Shown>) -> impl IntoElement + use<> {
    let this = cx.weak_entity();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal).id,
        move |_, picture, window, _| {
            let zoomed = move |times: f64, position: Point<Pixels>, cx: &mut App| {
                this.update(cx, |shown, cx| {
                    let place = shown.hand.place(position).map_or(MIDDLE, |(place, _)| place);
                    shown.moved(zoom(times, place), cx)
                })
                .ok();
                cx.stop_propagation();
            };
            let pinched = zoomed.clone();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.modifiers.control && picture.should_handle_scroll(window) {
                    let times = LARGER.powf(f64::from(Notches::of_wheel(&event.delta) / NOTCH));
                    zoomed(times, event.position, cx);
                }
            });
            window.on_mouse_event(move |event: &PinchEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && picture.should_handle_scroll(window) {
                    pinched(f64::from((1. + event.delta).max(0.1)), event.position, cx);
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
        assert_eq!(by("ctrl-up"), Some(By::Pan(0., -STEP)));
        assert_eq!(by("+"), Some(zoom(LARGER, MIDDLE)));
        assert_eq!(by("-"), Some(zoom(LARGER.recip(), MIDDLE)));
        for other in ["alt-up", "0", "1", "a", "enter"] {
            assert_eq!(by(other), None, "{other}");
        }
    }
}
