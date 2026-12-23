//! A color mixed by hand: a field of every shade of one hue, a strip of the hues under it, and a box with the color as it
//! is written (`#rrggbb`).
//!
//! A press on the field or the strip puts the color there and a drag moves it, also once the pointer has left them. With
//! the keyboard on the field the arrows go over it, left and right to a grayer and a fuller color and up and down to a
//! brighter and a darker one; on the strip they turn the hue. With Shift a step is ten. Both are pictures, so in a
//! language read from the right they are the same way round.
//!
//! The mixer keeps the hue and the saturation by itself: a gray has no hue and black neither, and the handles would jump
//! on the way through them.

use super::widgets;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::num::saturating_u8;
use glint_model::style::{Color, Hsv};
use gpui_kit::{linear_color_stop, linear_gradient};
use std::cell::Cell;
use std::rc::Rc;

/// How many hues the strip is drawn from: one gradient goes from each to the next.
const HUES: u8 = 6;
/// How large the field is, in the unit of [`space`].
const FIELD: (f32, f32) = (60., 32.);

/// What the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    Field,
    Strip,
}

/// The color was changed here.
pub(crate) struct Mixed(pub(crate) Color);

/// The mixer.
pub(crate) struct Mixer {
    /// What it mixes, for a screen reader.
    name: SharedString,
    at: Hsv,
    field: FocusHandle,
    strip: FocusHandle,
    /// Where each was drawn last.
    field_at: Rc<Cell<Bounds<Pixels>>>,
    strip_at: Rc<Cell<Bounds<Pixels>>>,
    held: Option<Held>,
    written: Entity<InputState>,
    /// What is in the box isn't a color.
    unreadable: bool,
    _typed: Subscription,
}

impl EventEmitter<Mixed> for Mixer {}

impl Mixer {
    /// A mixer that starts at `color`.
    pub(crate) fn new(name: SharedString, color: Color, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let written = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(color.hex())
                .placeholder("#rrggbb")
        });
        let typed = cx.subscribe_in(
            &written,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.typed(cx),
                // Left as it isn't a color: the box says again what the color is.
                InputEvent::Blur | InputEvent::PressEnter { .. } => this.write(window, cx),
                InputEvent::Focus => {}
            },
        );
        Self {
            name,
            at: Hsv::of(color, Hsv::default()),
            field: cx.focus_handle().tab_stop(true),
            strip: cx.focus_handle().tab_stop(true),
            field_at: Rc::default(),
            strip_at: Rc::default(),
            held: None,
            written,
            unreadable: false,
            _typed: typed,
        }
    }

    /// Shows `color`, which was changed elsewhere (a reset, a theme).
    pub(crate) fn show(&mut self, color: Color, window: &mut Window, cx: &mut Context<Self>) {
        if self.at.color() == color {
            return;
        }
        self.at = Hsv::of(color, self.at);
        self.write(window, cx);
    }

    /// Puts the color in the box as it is written.
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.unreadable = false;
        let hex = self.at.color().hex();
        if self.written.read(cx).value().as_ref() != hex.as_str() {
            self.written.update(cx, |input, cx| input.set_value(hex, window, cx));
        }
        cx.notify();
    }

    /// Takes what is typed, once it is a color.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.written.read(cx).value().to_string();
        let color = Color::parse(&text);
        self.unreadable = color.is_none() && !text.trim().is_empty();
        if let Some(color) = color.filter(|color| *color != self.at.color()) {
            self.at = Hsv::of(color, self.at);
            cx.emit(Mixed(color));
        }
        cx.notify();
    }

    /// Goes to `at` and says so.
    fn go(&mut self, at: Hsv, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.at.color();
        self.at = at;
        let color = at.color();
        if color != before {
            cx.emit(Mixed(color));
        }
        self.write(window, cx);
    }

    /// Moves what is held to where the pointer is.
    fn drag_to(&mut self, held: Held, to: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let share = |at: Pixels, from: Pixels, length: Pixels| {
            if length > px(0.) {
                f64::from(((at - from) / length).clamp(0., 1.))
            } else {
                0.
            }
        };
        let at = match held {
            Held::Field => {
                let field = self.field_at.get();
                Hsv {
                    saturation: share(to.x, field.left(), field.size.width),
                    value: 1. - share(to.y, field.top(), field.size.height),
                    ..self.at
                }
            }
            Held::Strip => {
                let strip = self.strip_at.get();
                Hsv {
                    hue: share(to.x, strip.left(), strip.size.width) * 360.,
                    ..self.at
                }
            }
        };
        self.go(at, window, cx);
    }

    fn grab(&mut self, held: Held, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match held {
            Held::Field => &self.field,
            Held::Strip => &self.strip,
        };
        window.focus(focus, cx);
        self.held = Some(held);
        self.drag_to(held, event.position, window, cx);
    }

    fn dragged(&mut self, held: Held, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button == Some(MouseButton::Left) {
            self.drag_to(held, event.position, window, cx);
        } else {
            self.let_go(cx);
        }
    }

    fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    /// Moves `held` by `(across, up)` steps: a hundredth of the field, or a degree of the strip.
    fn step(&mut self, held: Held, (across, up): (f64, f64), window: &mut Window, cx: &mut Context<Self>) {
        let at = match held {
            Held::Field => Hsv {
                saturation: (self.at.saturation + across / 100.).clamp(0., 1.),
                value: (self.at.value + up / 100.).clamp(0., 1.),
                ..self.at
            },
            Held::Strip => Hsv {
                hue: (self.at.hue + across + up).clamp(0., 360.),
                ..self.at
            },
        };
        self.go(at, window, cx);
    }

    fn key(&mut self, held: Held, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keys = event.keystroke.modifiers;
        if keys.control || keys.alt || keys.platform {
            return;
        }
        let far = if keys.shift { 10. } else { 1. };
        let by = match event.keystroke.key.as_str() {
            "right" => (far, 0.),
            "left" => (-far, 0.),
            "up" => (0., far),
            "down" => (0., -far),
            _ => return,
        };
        self.step(held, by, window, cx);
        // The page behind scrolls on these keys.
        cx.stop_propagation();
    }

    /// What tells `held`'s part where it is drawn, and follows the pointer while it is held: every move in the window, not
    /// only those over it.
    fn probe(&self, held: Held, cx: &Context<Self>) -> impl IntoElement + use<> {
        let at = match held {
            Held::Field => self.field_at.clone(),
            Held::Strip => self.strip_at.clone(),
        };
        let follows = self.held == Some(held);
        let this = cx.weak_entity();
        canvas(
            move |bounds, _, _| at.set(bounds),
            move |_, (), window, _| {
                if !follows {
                    return;
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        this.update(cx, |mixer, cx| mixer.dragged(held, event, window, cx)).ok();
                    }
                });
            },
        )
        .absolute()
        .size_full()
    }

    /// The round handle, filled with the color it is at, `(across, down)` shares of its part.
    fn handle(color: Hsla, (across, down): (f32, f32), by_keyboard: bool, t: &theme::Tokens, cx: &App) -> Div {
        div()
            .absolute()
            .left(relative(across))
            .top(relative(down))
            .size(space(4.))
            .ml(space(-2.))
            .mt(space(-2.))
            .rounded_full()
            .bg(color)
            .border_2()
            .border_color(if by_keyboard { t.ring } else { white() })
            .shadow(theme::elevation::raised(cx))
    }

    /// One of the two parts, without what is drawn in it.
    fn part(
        &self,
        held: Held,
        id: &'static str,
        name: SharedString,
        said: SharedString,
        cx: &mut Context<Self>,
    ) -> impl Styled + ParentElement + IntoElement + use<> {
        let focus = match held {
            Held::Field => &self.field,
            Held::Strip => &self.strip,
        };
        let stepper = |by: f64| {
            let this = cx.weak_entity();
            move |_: Option<&_>, window: &mut Window, cx: &mut App| {
                this.update(cx, |mixer, cx| mixer.step(held, (0., by), window, cx)).ok();
            }
        };
        let (more, less) = (stepper(1.), stepper(-1.));
        div()
            .id(id)
            .role(Role::Slider)
            .aria_label(name)
            .aria_value(said)
            .on_a11y_action(AccessibleAction::Increment, more)
            .on_a11y_action(AccessibleAction::Decrement, less)
            .test_support()
            .track_focus(focus)
            .on_key_down(cx.listener(move |this, event, window, cx| this.key(held, event, window, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event, window, cx| this.grab(held, event, window, cx)),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.let_go(cx)))
            .relative()
            .flex_none()
            .w(space(FIELD.0))
            .cursor_pointer()
    }
}

/// A share as whole percent, to be read out.
fn percent(share: f64) -> u8 {
    saturating_u8((share * 100.).round())
}

/// The full color of `hue`.
fn full(hue: f64) -> Hsla {
    theme::of_color(
        Hsv {
            hue,
            saturation: 1.,
            value: 1.,
        }
        .color(),
    )
}

impl Render for Mixer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let keyboard = window.last_input_was_keyboard();
        let on = |focus: &FocusHandle| keyboard && focus.is_focused(window);
        let (field_on, strip_on) = (on(&self.field), on(&self.strip));
        #[expect(clippy::cast_possible_truncation, reason = "shares of one")]
        let share = |of: f64| of as f32;
        let Hsv { hue, saturation, value } = self.at;
        let (light, dark) = (white(), black());
        let rounded = theme::size::RADIUS;
        let blend = |angle: f32, from: Hsla, to: Hsla| {
            div().absolute().inset_0().rounded(rounded).bg(linear_gradient(
                angle,
                linear_color_stop(from, 0.),
                linear_color_stop(to, 1.),
            ))
        };
        let field = self
            .part(
                Held::Field,
                "settings-mixer-field",
                t!("{name}: saturation and brightness", name = self.name),
                t!(
                    "Saturation {saturation}%, brightness {brightness}%",
                    saturation = percent(saturation),
                    brightness = percent(value)
                ),
                cx,
            )
            .h(space(FIELD.1))
            .child(div().absolute().inset_0().rounded(rounded).bg(full(hue)))
            .child(blend(90., light, light.opacity(0.)))
            .child(blend(180., dark.opacity(0.), dark))
            .child(self.probe(Held::Field, cx))
            .child(Self::handle(
                theme::of_color(self.at.color()),
                (share(saturation), share(1. - value)),
                field_on,
                &t,
                cx,
            ));
        let hues = (0..HUES).map(|nth| {
            let from = f64::from(nth) * 60.;
            div()
                .flex_1()
                .h_full()
                .when(nth == 0, |part| part.rounded_l(rounded))
                .when(nth + 1 == HUES, |part| part.rounded_r(rounded))
                .bg(linear_gradient(
                    90.,
                    linear_color_stop(full(from), 0.),
                    linear_color_stop(full(from + 60.), 1.),
                ))
        });
        let strip = self
            .part(
                Held::Strip,
                "settings-mixer-strip",
                t!("{name}: hue", name = self.name),
                SharedString::from(format!("{hue:.0}°")),
                cx,
            )
            .h(space(3.))
            .child(div().flex().flex_row().size_full().children(hues))
            .child(self.probe(Held::Strip, cx))
            .child(Self::handle(full(hue), (share(hue / 360.), 0.5), strip_on, &t, cx));
        let refusal = self
            .unreadable
            .then(|| widgets::refusal(&["settings-mixer-unreadable"], t!("Write it as #rrggbb"), &t));
        col()
            .flex_none()
            .gap(space(3.))
            .child(field)
            .child(strip)
            .child(
                div().w(space(28.)).child(
                    Input::new(&self.written)
                        .small()
                        .aria_label(t!("{name} as #rrggbb", name = self.name)),
                ),
            )
            .children(refusal)
    }
}
