//! Two pictures in one place with a line between them, which is moved to see more of the one or of the other: a photo as it
//! was and as it is now.

use super::picture::{Draws, Sight, Tallest, gives_room, no_picture_yet, width_within};
use super::track::{self, OnTrack, Step, Track};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::plugins::picture::Picture;
use gpui_kit::{MouseDownEvent, ObjectFit, RenderImage, img};
use std::sync::Arc;

/// How far a key takes the line, and one that takes it further.
const STEP: f64 = 0.02;
const LARGE_STEP: f64 = 0.1;

/// The block.
pub(super) struct Compare {
    /// The one before the line, and the one after it.
    sights: [Entity<Sight>; 2],
    alt: SharedString,
    tallest: Tallest,
    /// Where the line stands, from 0 at the start to 1 at the end.
    at: f64,
    focus: FocusHandle,
    track: Track,
    _heard: [Subscription; 2],
}

impl OnTrack for Compare {
    fn track(&mut self) -> &mut Track {
        &mut self.track
    }

    fn go_to(&mut self, share: f64, cx: &mut Context<Self>) {
        self.at = share.clamp(0., 1.);
        cx.notify();
    }
}

impl Compare {
    pub(super) fn new(
        both: [Picture; 2],
        alt: impl Into<SharedString>,
        draws: &Draws,
        tallest: Tallest,
        cx: &mut Context<Self>,
    ) -> Self {
        let sights = both.map(|picture| cx.new(|_| Sight::new(picture, draws.clone())));
        Self {
            _heard: [0, 1].map(|at: usize| cx.observe(&sights[at], |_, _, cx| cx.notify())),
            sights,
            alt: alt.into(),
            tallest,
            at: 0.5,
            focus: cx.focus_handle().tab_stop(true),
            track: Track::default(),
        }
    }

    /// Has `both` for those before. The line stays where it is.
    pub(super) fn take(&mut self, both: &[Picture; 2], alt: &str, cx: &mut Context<Self>) {
        self.alt = alt.to_owned().into();
        for (sight, picture) in self.sights.iter().zip(both) {
            sight.update(cx, |sight, cx| sight.take(picture, cx));
        }
        cx.notify();
    }

    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        track::grab(self, event, cx);
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match Step::of(event) {
            Some(Step::By(steps)) => self.go_to(self.at + steps * STEP, cx),
            Some(Step::Large(steps)) => self.go_to(self.at + steps * LARGE_STEP, cx),
            Some(Step::To(share)) => self.go_to(share, cx),
            None => return,
        }
        cx.stop_propagation();
    }

    /// The two pictures, once both are there.
    fn both(&self, cx: &App) -> Option<[Seen; 2]> {
        let seen = |sight: &Entity<Sight>| {
            let sight = sight.read(cx);
            Some(Seen {
                image: sight.image()?.clone(),
                own: sight.own()?,
            })
        };
        let [first, second] = &self.sights;
        Some([seen(first)?, seen(second)?])
    }
}

/// A picture that is there.
struct Seen {
    image: Arc<RenderImage>,
    /// How large it is by itself, in logical pixels.
    own: Size<f32>,
}

impl Seen {
    /// The picture in the middle of a place that is `scale` times as large as the larger of the two is by itself.
    fn draw(&self, scale: f32) -> impl IntoElement + use<> {
        let picture = img(self.image.clone()).object_fit(ObjectFit::Fill);
        row_start().size_full().justify_center().child(
            picture
                .flex_none()
                .w(px(self.own.width * scale))
                .h(px(self.own.height * scale)),
        )
    }
}

impl Render for Compare {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let t = theme::tokens(cx).clone();
        let name = if self.alt.is_empty() {
            t!("Before and after")
        } else {
            self.alt.clone()
        };
        let tallest = (self.tallest)(window);
        let around = row_start()
            .relative()
            .w_full()
            .justify_center()
            .child(gives_room(self.sights.clone(), tallest));
        let Some([first, second]) = self.both(cx) else {
            let can_be_seen = self.sights.iter().all(|sight| sight.read(cx).can_be_seen());
            let (place, words) = no_picture_yet(can_be_seen, &t);
            return around.child(
                place
                    .id("plugin-compare")
                    .role(Role::Image)
                    .aria_label(name)
                    .when_some(words, StatefulInteractiveElement::aria_description)
                    .test_support(),
            );
        };
        let own = size(
            first.own.width.max(second.own.width),
            first.own.height.max(second.own.height),
        );
        let has_keyboard = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let (at, line) = (nearest_f32(self.at), line(has_keyboard, &t));
        let pictures = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            let room = bounds.size;
            let scale = f32::from(room.width) / own.width;
            // Only the part of the second one that is past the line shows. It stays where it would be whole.
            let past = div().absolute().top_0().h_full().w(room.width * (1. - at));
            let whole = div()
                .absolute()
                .top_0()
                .w(room.width)
                .h(room.height)
                .child(second.draw(scale));
            let (past, whole) = if i18n::is_rtl() {
                (past.left_0(), whole.left_0())
            } else {
                (past.right_0(), whole.right_0())
            };
            div()
                .relative()
                .size_full()
                .child(div().absolute().size_full().child(first.draw(scale)))
                .child(past.overflow_hidden().child(whole))
                .child(line_at(line, room.width * at))
                .into_any_element()
        };
        // A screen reader's "more" and "less".
        let stepper = |by: f64| {
            let this = cx.weak_entity();
            move |_: Option<&_>, _: &mut Window, cx: &mut App| {
                this.update(cx, |compare, cx| compare.go_to(compare.at + by, cx)).ok();
            }
        };
        let (more, less) = (stepper(STEP), stepper(-STEP));
        let said = t!("{n}%", n = format_decimal(self.at * 100., 0));
        let probe = track::probe(self, cx);
        around.child(
            div()
                .id("plugin-compare")
                .role(Role::Slider)
                .aria_label(name)
                .aria_value(said)
                .aria_numeric_value(self.at)
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(1.)
                .aria_numeric_value_step(STEP)
                .on_a11y_action(AccessibleAction::Increment, more)
                .on_a11y_action(AccessibleAction::Decrement, less)
                .test_support()
                .track_focus(&self.focus)
                .cursor_ew_resize()
                .on_key_down(cx.listener(Self::key))
                .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|compare, _, _, cx| track::let_go(compare, cx)),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|compare, _, _, cx| track::let_go(compare, cx)),
                )
                .relative()
                .w_full()
                .max_w(width_within(own, tallest))
                .aspect_ratio(own.width / own.height)
                .overflow_hidden()
                .child(probe)
                .child(fitted(pictures).absolute().size_full()),
        )
    }
}

/// The line, with what it is held by in its middle.
fn line(has_keyboard: bool, t: &theme::Tokens) -> Div {
    let hand = row_start()
        .flex_none()
        .size(space(6.))
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(if has_keyboard { t.ring } else { t.primary })
        .bg(t.background)
        .text_color(t.foreground)
        .child(icon(IconName::MoveHorizontal).size_3p5());
    div()
        .absolute()
        .top_0()
        .h_full()
        .w(space(6.))
        .child(
            row_start()
                .absolute()
                .size_full()
                .justify_center()
                .child(div().h_full().w(px(2.)).bg(t.primary)),
        )
        .child(row_start().absolute().size_full().justify_center().child(hand))
}

/// The `line` at `from` the start.
fn line_at(line: Div, from: Pixels) -> Div {
    if i18n::is_rtl() {
        line.right(from).mr(space(-3.))
    } else {
        line.left(from).ml(space(-3.))
    }
}
