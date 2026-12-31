//! The wheel that the colors of a look are chosen on ([`look::Wheel`]): all colors of one light, with handles on them.
//! A handle is dragged, and the others turn with it as the page's rule says. The slider under the wheel makes the
//! handle that was moved last lighter or darker, and the wheel with it. The colors of the look that a handle is for
//! are that color at once.
//!
//! The handles follow the hand, and not the plugin's code, for as long as the hand holds one or the code has
//! something of it to hear: where the code has them counts again once it has heard all of it.

use super::Bench;
use crate::components::preview::player::mf::bgra_image;
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::plugins::page::moves::Moved;
use crate::plugins::page::track::{self, OnTrack, Step, Track};
use crate::plugins::settles::is_meant;
use crate::{i18n, t, theme};
use glint_model::format::format_decimal;
use glint_model::num::{nearest_f32, saturating_u16};
use glint_model::plugins::look;
use glint_model::plugins::page::By;
use glint_model::style::Color;
use glint_model::style::craft::Sight;
use glint_model::style::craft::wheel::{self, LIGHTS, Spot};
use gpui_kit::{MouseDownEvent, MouseMoveEvent, ObjectFit, img};
use std::cell::Cell;
use std::rc::Rc;

/// How many pixels a side of the wheel's picture has. Nothing in it is sharp, and the window cuts it round.
const SIDE: u16 = 256;

/// How wide the wheel is at the most.
const WIDEST: Rems = rems(20.);

/// How many lights there is a picture for, from black to white.
const SHADES: f64 = 200.;

/// How large a handle is, the one that was moved last, and one that the pointer holds.
const GRIP: Pixels = px(18.);
const CHOSEN_GRIP: Pixels = px(22.);
const HELD_GRIP: Pixels = px(26.);

/// How far from the middle of a handle a press still takes hold of it.
const REACH: f32 = 22.;

/// How far an arrow key moves a handle, as a part of the wheel's width, and how many times as far with Shift.
const STEP: f64 = 0.01;
const STRIDE: f64 = 5.;

/// How much lighter a step of the slider makes a color, and a large one.
const LIGHTER: f64 = 0.01;
const MUCH_LIGHTER: f64 = 0.1;

/// In how many parts the slider's line goes from dark to light. Each goes from one color to the next.
const PARTS: u8 = 8;

/// The wheel that is drawn: how light it is, in [`SHADES`], and for which eye.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Shade {
    light: u16,
    eye: Sight,
}

/// The pointer holds a handle.
struct Drag {
    which: usize,
    /// Where all of them were when it took this one: the others turn from there.
    from: Vec<Spot>,
    /// How far from the middle of the handle the pointer is.
    off: Point<Pixels>,
}

/// The block.
pub(in crate::plugins::page) struct Wheel {
    /// As the page has it.
    of: look::Wheel,
    /// Where each handle is, and how light its color is.
    spots: Vec<Spot>,
    lights: Vec<f64>,
    /// The handle that was moved last. The wheel is as light as its color.
    held: usize,
    drag: Option<Drag>,
    /// The code has something of it to hear, and where it has the handles is behind the hand.
    waits: bool,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    grips: Vec<FocusHandle>,
    /// The slider that says how light the handle is.
    slider: FocusHandle,
    track: Track,
    picture: Picture,
    shade: Option<Shade>,
    making: Option<Task<()>>,
    bench: Bench,
    _eye: Subscription,
}

impl EventEmitter<Moved> for Wheel {}

impl OnTrack for Wheel {
    fn track(&mut self) -> &mut Track {
        &mut self.track
    }

    fn go_to(&mut self, share: f64, cx: &mut Context<Self>) {
        let (least, most) = (*LIGHTS.start(), *LIGHTS.end());
        self.relight(least + (most - least) * share.clamp(0., 1.), cx);
    }
}

impl Wheel {
    pub(super) fn new(of: look::Wheel, bench: Bench, cx: &mut Context<Self>) -> Self {
        let eye = cx.observe(&bench.eye, |wheel: &mut Self, _, cx| {
            wheel.makes(cx);
            cx.notify();
        });
        let mut wheel = Self {
            of,
            spots: Vec::new(),
            lights: Vec::new(),
            held: 0,
            drag: None,
            waits: false,
            bounds: Rc::default(),
            grips: Vec::new(),
            slider: cx.focus_handle().tab_stop(true),
            track: Track::default(),
            picture: Picture::default(),
            shade: None,
            making: None,
            bench,
            _eye: eye,
        };
        wheel.adopt(cx);
        wheel
    }

    /// The page says how it is now.
    pub(super) fn take(&mut self, of: &look::Wheel, cx: &mut Context<Self>) {
        if self.of == *of {
            return;
        }
        let is_another = of.handles.len() != self.of.handles.len();
        self.of = of.clone();
        if is_another {
            (self.drag, self.waits) = (None, false);
        }
        if !self.is_ahead() {
            self.adopt(cx);
        }
        cx.notify();
    }

    /// The code has heard all there was: its handles are where the page has them, unless the hand still holds one.
    pub(super) fn rests(&mut self, cx: &mut Context<Self>) {
        self.waits = false;
        if !self.is_ahead() {
            self.adopt(cx);
        }
    }

    /// Whether the hand is ahead of what the page says: it holds something, or the code hasn't heard all of it.
    fn is_ahead(&self) -> bool {
        self.drag.is_some() || self.track.is_held() || self.waits
    }

    /// The handles are where the page has them.
    fn adopt(&mut self, cx: &mut Context<Self>) {
        let handles = &self.of.handles;
        self.spots = handles
            .iter()
            .map(|handle| Spot::at(handle.across, handle.down))
            .collect();
        self.lights = handles.iter().map(|handle| handle.light).collect();
        self.held = self.of.held.unwrap_or(self.held).min(handles.len().saturating_sub(1));
        self.grips
            .resize_with(handles.len(), || cx.focus_handle().tab_stop(true));
        self.makes(cx);
        cx.notify();
    }

    /// The color of the handle of this number.
    fn color(&self, at: usize) -> Option<Color> {
        Some(self.spots.get(at)?.color(*self.lights.get(at)?))
    }

    /// The look has the colors of the handles where they are for some, and the code's `function` hears what was done
    /// `by` the person.
    fn tells(&mut self, function: Option<String>, by: By, cx: &mut Context<Self>) {
        let mut fills = Vec::new();
        for (at, handle) in self.of.handles.iter().enumerate() {
            let Some(color) = self.color(at) else {
                continue;
            };
            let paints = handle.sets.iter().filter_map(|name| Paint::named(name));
            fills.extend(paints.map(|paint| (paint, paint.now(cx).with_first(color))));
        }
        self.bench.paints(&fills, function.is_some(), cx);
        if let Some(function) = function {
            self.waits = true;
            cx.emit(Moved { function, by });
        }
        cx.notify();
    }

    /// The handle of this number is the one that was moved last, and all of them are at `spots`.
    fn moves(&mut self, which: usize, spots: Vec<Spot>, cx: &mut Context<Self>) {
        if spots == self.spots && self.held == which {
            return;
        }
        let Some((across, down)) = spots.get(which).map(|spot| spot.place()) else {
            return;
        };
        (self.spots, self.held) = (spots, which);
        // The wheel is as light as this one.
        self.makes(cx);
        self.tells(
            self.of.carry.clone(),
            By::Handle {
                handle: which,
                across,
                down,
            },
            cx,
        );
    }

    /// The handle that was moved last is so light now.
    fn relight(&mut self, light: f64, cx: &mut Context<Self>) {
        let light = light.clamp(*LIGHTS.start(), *LIGHTS.end());
        let Some(own) = self.lights.get_mut(self.held) else {
            return;
        };
        if own.total_cmp(&light).is_eq() {
            return;
        }
        *own = light;
        self.makes(cx);
        self.tells(self.of.relight.clone(), By::Level(light), cx);
    }

    /// The wheel that there is to see now.
    fn wanted(&self, cx: &App) -> Shade {
        let light = self.lights.get(self.held).copied().unwrap_or(*LIGHTS.end());
        Shade {
            light: saturating_u16((light * SHADES).round()),
            eye: self.bench.sight(cx),
        }
    }

    /// Makes the picture of the wheel that there is to see, unless it is the one there is. One at a time is made, away
    /// from the window: the one before stays until then, and the last that was wanted is made in the end.
    fn makes(&mut self, cx: &mut Context<Self>) {
        let wanted = self.wanted(cx);
        if self.shade == Some(wanted) || self.making.is_some() {
            return;
        }
        let made = cx.background_spawn(async move {
            let mut pixels = wheel::picture(usize::from(SIDE), f64::from(wanted.light) / SHADES, wanted.eye);
            // As the window has them: blue first.
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            pixels
        });
        self.making = Some(cx.spawn(async move |this, cx| {
            let pixels = made.await;
            this.update(cx, |wheel, cx| {
                wheel.making = None;
                wheel.picture.set(bgra_image(u32::from(SIDE), u32::from(SIDE), pixels));
                wheel.shade = Some(wanted);
                cx.notify();
                wheel.makes(cx);
            })
            .ok();
        }));
    }

    /// Which place of the wheel's picture `position` is: how far from its left and from its top, from 0 to 1 inside.
    fn place(&self, position: Point<Pixels>) -> Option<(f64, f64)> {
        let bounds = self.bounds.get();
        if bounds.size.width <= Pixels::ZERO || bounds.size.height <= Pixels::ZERO {
            return None;
        }
        let from = position - bounds.origin;
        Some((
            f64::from(from.x / bounds.size.width),
            f64::from(from.y / bounds.size.height),
        ))
    }

    /// A press on the wheel takes the nearest handle. One that it is not on leaps to the pointer.
    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !is_meant(("plugin-wheel", cx.entity_id()), event.click_count, window) {
            return;
        }
        let bounds = self.bounds.get();
        let off = |(at, spot): (usize, &Spot)| {
            let (across, down) = spot.place();
            let across = bounds.size.width * nearest_f32(across);
            let down = bounds.size.height * nearest_f32(down);
            let off = event.position - (bounds.origin + point(across, down));
            (at, off, f32::from(off.x).hypot(f32::from(off.y)))
        };
        // Of two in one place it is the one that was moved last, which lies on top.
        let each = self.spots.iter().enumerate().map(off);
        let nearest = each.min_by(|one, other| {
            let chosen = |at: usize| at != self.held;
            (one.2, chosen(one.0))
                .partial_cmp(&(other.2, chosen(other.0)))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let Some((which, off, far)) = nearest else {
            return;
        };
        self.drag = Some(Drag {
            which,
            from: self.spots.clone(),
            off: if far <= REACH { off } else { Point::default() },
        });
        if let Some(grip) = self.grips.get(which) {
            window.focus(grip, cx);
            // The keyboard stays there: the press may have been beside the handle, which leapt to it.
            window.prevent_default();
        }
        self.follows(event.position, cx);
        cx.notify();
    }

    /// The handle that the pointer holds goes where that is, and the others with it.
    fn follows(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = &self.drag else {
            return;
        };
        let Some((across, down)) = self.place(position - drag.off) else {
            return;
        };
        let which = drag.which;
        let spots = self.of.rule().moved(&drag.from, which, Spot::at(across, down));
        self.moves(which, spots, cx);
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button == Some(MouseButton::Left) {
            self.follows(event.position, cx);
        } else {
            self.lets_go(cx);
        }
    }

    fn lets_go(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_none() {
            return;
        }
        // The code has heard all of it already: its handles are the ones that count.
        if !self.is_ahead() && self.of.carry.is_some() {
            self.adopt(cx);
        }
        cx.notify();
    }

    /// A key with the keyboard on the handle of this number: an arrow moves it, and Space or Enter makes it the one
    /// that the slider is for.
    fn key_on(&mut self, which: usize, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let Some((across, down)) = self.spots.get(which).map(|spot| spot.place()) else {
            return;
        };
        let step = STEP * if modifiers.shift { STRIDE } else { 1. };
        let (across, down) = match event.keystroke.key.as_str() {
            "left" => (across - step, down),
            "right" => (across + step, down),
            "up" => (across, down - step),
            "down" => (across, down + step),
            "space" | "enter" => (across, down),
            _ => return,
        };
        let spots = self.of.rule().moved(&self.spots, which, Spot::at(across, down));
        self.moves(which, spots, cx);
        cx.stop_propagation();
    }

    fn light_grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if is_meant(("plugin-wheel-light", cx.entity_id()), event.click_count, window) {
            window.focus(&self.slider, cx);
            track::grab(self, event, cx);
        }
    }

    fn light_lets_go(&mut self, cx: &mut Context<Self>) {
        track::let_go(self, cx);
    }

    fn light_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(light) = self.lights.get(self.held).copied() else {
            return;
        };
        match Step::of(event) {
            Some(Step::By(steps)) => self.relight(light + LIGHTER * steps, cx),
            Some(Step::Large(steps)) => self.relight(light + MUCH_LIGHTER * steps, cx),
            Some(Step::To(share)) => self.go_to(share, cx),
            None => return,
        }
        // The page around it scrolls on some of these keys.
        cx.stop_propagation();
    }

    /// The handle of this number, on the wheel.
    fn grip(&self, at: usize, eye: Sight, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let (spot, handle, color) = (self.spots.get(at)?, self.of.handles.get(at)?, self.color(at)?);
        let (across, down) = spot.place();
        let is_held = self.drag.as_ref().is_some_and(|drag| drag.which == at);
        let large = match (is_held, self.held == at) {
            (true, _) => HELD_GRIP,
            (false, true) => CHOSEN_GRIP,
            (false, false) => GRIP,
        };
        let percent = |part: f64| format_decimal(part * 100., 0);
        let place = t!(
            "{x}% from the left, {y}% from the top",
            x = percent(across),
            y = percent(down)
        );
        let label = SharedString::from(handle.label.clone());
        let tip = label.clone();
        let focus = self.grips.get(at);
        let has_keyboard = focus.is_some_and(|focus| focus.is_focused(window)) && window.last_input_was_keyboard();
        let grip = div()
            .id(("plugin-wheel-handle", at))
            .role(Role::Slider)
            .aria_label(label)
            .aria_value(format!("{}, {place}", color.hex()))
            .aria_description(t!("The arrow keys move this color."))
            .test_support()
            .absolute()
            .left(relative(nearest_f32(across)))
            .top(relative(nearest_f32(down)))
            .ml(-large / 2.)
            .mt(-large / 2.)
            .size(large)
            .rounded_full()
            // White within a shadow, which is seen on every color.
            .border_2()
            .border_color(if has_keyboard { theme::tokens(cx).ring } else { white() })
            .bg(theme::of_color(eye.sees(color)))
            .shadow_md()
            .when_some(focus, InteractiveElement::track_focus)
            .on_key_down(cx.listener(move |wheel, event, _, cx| wheel.key_on(at, event, cx)))
            .when(!is_held, |grip| {
                grip.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            });
        Some(grip.into_any_element())
    }

    /// The slider that says how light the handle is that was moved last: its color from dark to light, and a thumb.
    fn lightness(&mut self, eye: Sight, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let probe = track::probe(self, cx);
        let (least, most) = (*LIGHTS.start(), *LIGHTS.end());
        let light = self.lights.get(self.held).copied().unwrap_or(most);
        let share = nearest_f32((light - least) / (most - least));
        let spot = self.spots.get(self.held).copied().unwrap_or(Spot { turn: 0., out: 0. });
        let seen = move |light: f64| theme::of_color(eye.sees(spot.color(light)));
        let is_rtl = i18n::is_rtl();
        let at = |part: u8| least + (most - least) * f64::from(part) / f64::from(PARTS);
        let parts = (0..PARTS).map(|part| {
            // The line goes from its start, which is at the right where the window is read from there.
            let towards = if is_rtl { 270. } else { 90. };
            let colors = linear_gradient(
                towards,
                linear_color_stop(seen(at(part)), 0.),
                linear_color_stop(seen(at(part + 1)), 1.),
            );
            let part_of_line = div().flex_1().h_full().bg(colors);
            match (part == 0, part + 1 == PARTS, is_rtl) {
                (true, _, false) | (_, true, true) => part_of_line.rounded_l(space(1.5)),
                (true, _, true) | (_, true, false) => part_of_line.rounded_r(space(1.5)),
                _ => part_of_line,
            }
        });
        let line = row_start()
            .absolute()
            .left_0()
            .right_0()
            .top(space(1.5))
            .h(space(3.))
            .children(parts);
        let has_keyboard = self.slider.is_focused(window) && window.last_input_was_keyboard();
        let thumb = div()
            .absolute()
            .top(space(0.5))
            .size(space(5.))
            .rounded_full()
            .bg(seen(light))
            .border_2()
            .border_color(if has_keyboard { theme::tokens(cx).ring } else { white() })
            .shadow_md();
        let thumb = if is_rtl {
            thumb.right(relative(share)).mr(space(-2.5))
        } else {
            thumb.left(relative(share)).ml(space(-2.5))
        };
        let name = self.of.handles.get(self.held).map(|handle| handle.label.clone());
        // For translators: the name of a slider. {name} is what a color is for, as a plugin calls it: "Accent".
        let name = t!("{name}: lightness", name = name.unwrap_or_default());
        let stepper = |by: f64| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |wheel, cx| wheel.relight(light + by, cx)).ok();
            }
        };
        div()
            .id(("plugin-wheel-light", cx.entity_id()))
            .role(Role::Slider)
            .aria_label(name)
            .aria_value(t!("{n}%", n = format_decimal(light * 100., 0)))
            .aria_numeric_value(light * 100.)
            .aria_min_numeric_value(least * 100.)
            .aria_max_numeric_value(most * 100.)
            .aria_numeric_value_step(LIGHTER * 100.)
            .on_a11y_action(AccessibleAction::Increment, stepper(LIGHTER))
            .on_a11y_action(AccessibleAction::Decrement, stepper(-LIGHTER))
            .test_support()
            .track_focus(&self.slider)
            .cursor_pointer()
            .on_key_down(cx.listener(Self::light_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::light_grab))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|wheel, _, _, cx| wheel.light_lets_go(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|wheel, _, _, cx| wheel.light_lets_go(cx)),
            )
            .w_full()
            .max_w(WIDEST)
            .h(space(6.))
            // Half a thumb at each end, so that the thumb stays inside at both.
            .px(space(2.5))
            .child(div().relative().size_full().child(probe).child(line).child(thumb))
    }
}

impl Render for Wheel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let eye = self.bench.sight(cx);
        let follows = track::follows(self.bounds.clone(), self.drag.is_some(), Self::dragged, cx);
        // The one that was moved last lies on top.
        let others = (0..self.spots.len()).filter(|at| *at != self.held);
        let grips: Vec<AnyElement> = others
            .chain([self.held])
            .filter_map(|at| self.grip(at, eye, window, cx))
            .collect();
        let picture = match self.picture.get() {
            Some(picture) => img(picture.clone())
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element(),
            None => div()
                .absolute()
                .inset_0()
                .rounded_full()
                .bg(theme::tokens(cx).muted)
                .into_any_element(),
        };
        let wheel = div()
            .id(("plugin-wheel", cx.entity_id()))
            .relative()
            .w_full()
            .max_w(WIDEST)
            .aspect_square()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|wheel, _, _, cx| wheel.lets_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|wheel, _, _, cx| wheel.lets_go(cx)))
            .child(picture)
            .child(follows)
            .children(grips);
        let slider = self.lightness(eye, window, cx);
        col().w_full().items_center().gap(space(3.)).child(wheel).child(slider)
    }
}
