//! Two pictures in one place with a line between them, which is moved to see more of the one or of the other: a photo as it
//! was and as it is now.

use super::picture::{Draws, Sight, Tallest, gives_room, no_picture_yet, seen, width_within};
use super::track::{self, OnTrack, Step, Track};
use crate::kit::prelude::*;
use crate::kit::spoken;
use crate::{i18n, t, theme};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::plugins::picture::Picture;
use gpui_kit::MouseDownEvent;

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

    /// The two pictures and how large the place for them is by itself, once both are there.
    fn both(&self, cx: &App) -> Option<([Seen; 2], Size<f32>)> {
        let seen = |sight: &Entity<Sight>| {
            let (picture, own) = seen(sight, cx)?;
            Some(Seen { picture, own })
        };
        let [first, second] = &self.sights;
        let (mut first, mut second) = (seen(first)?, seen(second)?);
        let place = size(
            first.own.width.max(second.own.width),
            first.own.height.max(second.own.height),
        );
        if have_same_shape(first.own, second.own) {
            // The same spot of both is in one place then, however much smaller one of them is. Others keep their sizes to
            // each other, as a picture and a part that was cut out of it.
            (first.own, second.own) = (place, place);
        }
        Some(([first, second], place))
    }
}

/// A picture that is there.
struct Seen {
    picture: AnyElement,
    /// How large it is by itself, in logical pixels.
    own: Size<f32>,
}

impl Seen {
    /// The picture `scale` times as large as it is by itself.
    fn draw(self, id: &'static str, scale: f32) -> AnyElement {
        div()
            .id(id)
            .flex_none()
            .w(px(self.own.width * scale))
            .h(px(self.own.height * scale))
            .child(self.picture)
            .test_support()
            .into_any_element()
    }
}

/// Whether these are the sizes of one picture that was made larger or smaller. Its sides are whole pixels, and a video's
/// even ones, so the shape isn't quite the same after that.
fn have_same_shape(first: Size<f32>, second: Size<f32>) -> bool {
    let (large, small) = if first.width * first.height < second.width * second.height {
        (second, first)
    } else {
        (first, second)
    };
    let is_near = |side: f32, expected: f32| (side - expected).abs() < (side * 0.01).max(1.);
    is_near(small.height, large.height * small.width / large.width)
        || is_near(small.width, large.width * small.height / large.height)
}

impl Render for Compare {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let t = theme::tokens(cx).clone();
        let name = if self.alt.is_empty() {
            t!("Before and after")
        } else {
            spoken(self.alt.clone())
        };
        let tallest = (self.tallest)(window);
        let around = row_start()
            .relative()
            .w_full()
            .justify_center()
            .child(gives_room(self.sights.clone(), tallest));
        let Some(([first, second], own)) = self.both(cx) else {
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
        let has_keyboard = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let (at, line) = (nearest_f32(self.at), line(has_keyboard, &t));
        let pictures = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            let room = bounds.size;
            let scale = f32::from(room.width) / own.width;
            // Each shows only on its side of the line, as the other can be seen through or be larger. It stays where it
            // would be whole.
            let part = |picture: AnyElement, share: f32, is_left: bool| {
                let part = div().absolute().top_0().h_full().w(room.width * share);
                let whole = div().absolute().top_0().w(room.width).h(room.height);
                let whole = whole.child(row_start().size_full().justify_center().child(picture));
                let (part, whole) = if is_left {
                    (part.left_0(), whole.left_0())
                } else {
                    (part.right_0(), whole.right_0())
                };
                part.overflow_hidden().child(whole)
            };
            let is_rtl = i18n::is_rtl();
            div()
                .relative()
                .size_full()
                .child(part(first.draw("plugin-compared-before", scale), at, !is_rtl))
                .child(part(second.draw("plugin-compared-after", scale), 1. - at, is_rtl))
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
