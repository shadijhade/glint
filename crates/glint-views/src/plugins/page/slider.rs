//! A number between two others, on a page of a plugin: a track filled from its start or from 0 up to a thumb, and the
//! number beside it.
//!
//! With the keyboard on it an arrow moves it by one step, Page Up and Page Down by a tenth of its way, and Home and End
//! take it to its ends.

use super::form::measured;
use super::track::{self, OnTrack, Step, Track};
use crate::kit::prelude::*;
use crate::plugins::settles::is_meant;
use crate::{i18n, theme};
use glint_model::num::nearest_f32;
use glint_model::plugins::form::Scale;
use gpui_kit::MouseDownEvent;

/// The person moved it.
pub(super) struct Moved;

/// How a slider is, but for where it stands.
#[derive(Clone)]
pub(super) struct Shape {
    pub(super) id: ElementId,
    /// What it is called for a screen reader.
    pub(super) name: SharedString,
    pub(super) scale: Scale,
    pub(super) unit: Option<String>,
    /// Whether it can't be moved.
    pub(super) is_off: bool,
}

/// The slider.
pub(super) struct Slider {
    shape: Shape,
    at: f64,
    focus: FocusHandle,
    track: Track,
}

impl EventEmitter<Moved> for Slider {}

impl OnTrack for Slider {
    fn track(&mut self) -> &mut Track {
        &mut self.track
    }

    fn go_to(&mut self, share: f64, cx: &mut Context<Self>) {
        self.go(self.shape.scale.at(share), cx);
    }
}

impl Slider {
    pub(super) fn new(shape: Shape, at: f64, cx: &mut Context<Self>) -> Self {
        Self {
            shape,
            at,
            focus: cx.focus_handle().tab_stop(true),
            track: Track::default(),
        }
    }

    /// The number it stands at.
    pub(super) fn at(&self) -> f64 {
        self.at
    }

    /// Takes `shape`, and stands where it stood.
    pub(super) fn reshape(&mut self, shape: Shape, cx: &mut Context<Self>) {
        let Scale { min, max, .. } = shape.scale;
        self.at = self.at.clamp(min, max);
        self.shape = shape;
        cx.notify();
    }

    /// Stands at `at` now, which nobody moved it to.
    pub(super) fn set(&mut self, at: f64, cx: &mut Context<Self>) {
        self.at = at;
        cx.notify();
    }

    /// The person moves it to `at`.
    fn go(&mut self, at: f64, cx: &mut Context<Self>) {
        if !self.shape.is_off && at.total_cmp(&self.at).is_ne() {
            self.at = at;
            cx.emit(Moved);
            cx.notify();
        }
    }

    /// Moves it by `steps`, as far as it goes.
    fn step(&mut self, steps: f64, cx: &mut Context<Self>) {
        self.go(self.shape.scale.moved(self.at, steps), cx);
    }

    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shape.is_off && is_meant(("plugin-slider", cx.entity_id()), event.click_count, window) {
            window.focus(&self.focus, cx);
            track::grab(self, event, cx);
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let scale = self.shape.scale;
        match Step::of(event) {
            Some(Step::By(steps)) => self.step(steps, cx),
            Some(Step::Large(steps)) => self.step(steps * scale.tenth(), cx),
            Some(Step::To(share)) => self.go(scale.at(share), cx),
            None => return,
        }
        // The page around it scrolls on some of these keys.
        cx.stop_propagation();
    }

    /// The line, the part of it that is filled, and the thumb.
    fn line(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let probe = track::probe(self, cx);
        let t = theme::tokens(cx);
        let scale = self.shape.scale;
        let share = relative(nearest_f32(scale.share(self.at)));
        let (from, to) = scale.filled(self.at);
        let (from, long) = (relative(nearest_f32(from)), relative(nearest_f32(to - from)));
        let has_keyboard = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let line = div().absolute().top(space(2.25)).h(space(1.5)).rounded_full();
        let filled = line.w(long).bg(t.primary);
        let thumb = div()
            .absolute()
            .top(space(1.))
            .size(space(4.))
            .rounded_full()
            .bg(t.primary)
            .border_2()
            .border_color(if has_keyboard { t.ring } else { t.background })
            .shadow(theme::elevation::raised(cx));
        let (filled, thumb) = if i18n::is_rtl() {
            (filled.right(from), thumb.right(share).mr(space(-2.)))
        } else {
            (filled.left(from), thumb.left(share).ml(space(-2.)))
        };
        let all = div()
            .absolute()
            .left_0()
            .right_0()
            .top(space(2.25))
            .h(space(1.5))
            .rounded_full()
            .bg(t.foreground.opacity(0.12));
        div()
            .relative()
            .size_full()
            .child(probe)
            .child(all)
            .child(filled)
            .child(thumb)
    }
}

impl Render for Slider {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::tokens(cx).muted_foreground;
        let Shape {
            id,
            name,
            scale,
            unit,
            is_off,
        } = self.shape.clone();
        let said = measured(self.at, unit.as_deref());
        // A screen reader's "more" and "less".
        let stepper = |by: f64| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |slider, cx| slider.step(by, cx)).ok();
            }
        };
        let (more, less) = (stepper(1.), stepper(-1.));
        let track = self.line(window, cx);
        align_row(2.)
            .child(
                div()
                    .id(id)
                    .role(Role::Slider)
                    .aria_label(name)
                    .aria_value(said.clone())
                    .aria_numeric_value(self.at)
                    .aria_min_numeric_value(scale.min)
                    .aria_max_numeric_value(scale.max)
                    .aria_numeric_value_step(scale.step)
                    .aria_disabled(is_off)
                    .on_a11y_action(AccessibleAction::Increment, more)
                    .on_a11y_action(AccessibleAction::Decrement, less)
                    .test_support()
                    .when(is_off, |slider| slider.opacity(0.5))
                    .when(!is_off, |slider| {
                        slider
                            .track_focus(&self.focus)
                            .cursor_pointer()
                            .on_key_down(cx.listener(Self::key))
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
                            .on_mouse_up(
                                MouseButton::Left,
                                cx.listener(|slider, _, _, cx| track::let_go(slider, cx)),
                            )
                            .on_mouse_up_out(
                                MouseButton::Left,
                                cx.listener(|slider, _, _, cx| track::let_go(slider, cx)),
                            )
                    })
                    .flex_1()
                    .min_w(space(24.))
                    .max_w(space(72.))
                    .h(space(6.))
                    // Half a thumb at each end, so that the thumb stays inside at both.
                    .px(space(2.))
                    .child(track),
            )
            .child(
                div()
                    .flex_none()
                    .min_w(space(12.))
                    .text_end()
                    .text_size(theme::size::XS)
                    .text_color(muted)
                    .child(isolate(said)),
            )
    }
}
