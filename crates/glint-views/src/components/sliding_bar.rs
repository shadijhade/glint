//! The bar of a copy, a move or a delete, which slides to each number that core tells rather than jumping there.

use crate::kit::meter;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::num::saturating_u64;
use gpui_kit::{Animation, AnimationExt as _, Hsla};
use std::time::Duration;

/// How long a bar takes to reach the number core just told: as long as core waits between news, so it is always
/// on its way and never waits.
const SLIDE: Duration = Duration::from_millis(150);

/// How far a bar was and is going to, from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Slide {
    pub(super) from: f32,
    pub(super) to: f32,
    /// Names the slide: another number is another one.
    pub(super) version: u32,
}

impl Slide {
    /// A bar that stands at `share`.
    pub(super) fn at(share: f32) -> Self {
        Slide {
            from: share,
            to: share,
            version: 0,
        }
    }

    /// Has the bar go to `share` from where it was going to.
    pub(super) fn go_to(&mut self, share: f32) {
        if (self.to - share).abs() > f32::EPSILON {
            *self = Slide {
                from: self.to,
                to: share,
                version: self.version.wrapping_add(1),
            };
        }
    }
}

/// The ids of a bar's parts: the bar, what is filled of it, and the slide.
pub(super) struct Ids(
    pub(super) &'static str,
    pub(super) &'static str,
    pub(super) &'static str,
);

/// The bar of the thing called `title` and numbered `key`, filled with `fill` as far as `slide` says. `percent` is what is
/// said of it.
pub(super) fn sliding_bar(
    ids: &Ids,
    key: usize,
    title: &SharedString,
    percent: f64,
    slide: Slide,
    fill: Hsla,
    cx: &App,
) -> impl IntoElement + use<> {
    let reduce = cx.reduce_motion();
    let (high, track) = (space(1.5), theme::tokens(cx).muted);
    // Blocks light up one after the other: nothing in them slides.
    let bar = if meter::is_of_blocks(cx) {
        meter::blocks(slide.to, high, track, fill)
    } else {
        meter::track(high, track, cx).child(
            meter::filled(fill, cx)
                .id((ids.1, key))
                .w(relative(slide.to))
                // Slides from where the bar was to where it is, once for each news of core's.
                .with_animation(
                    (ids.2, key * 65_536 + slide.version as usize),
                    Animation::new(SLIDE),
                    move |fill, delta| {
                        let delta = if reduce { 1.0 } else { delta };
                        fill.w(relative(slide.from + (slide.to - slide.from) * delta))
                    },
                ),
        )
    };
    bar.id((ids.0, key))
        .role(Role::ProgressIndicator)
        .aria_label(t!(
            "{title}: {n}%",
            title = title.clone(),
            n = saturating_u64(percent.round())
        ))
        .test_support()
}
