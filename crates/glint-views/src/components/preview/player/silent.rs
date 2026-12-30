//! A video that plays without its sound: the sign that says why, where the volume is otherwise, and the offer to install
//! FFmpeg when that is what is missing.

use super::{Command, PlayerView, Sound};
use crate::components::settings::tools::{Tools, installer, needed};
use crate::kit::prelude::*;
use crate::{t, theme};

/// FFmpeg, by its id among the tools.
const TOOL: &str = "ffmpeg";

/// The offer to install FFmpeg.
pub(super) struct Offer {
    tools: Entity<Tools>,
    /// Tells how far that is.
    _progress: Subscription,
}

/// Why there is no sound where Windows has nothing to play it on.
pub(super) fn no_device() -> SharedString {
    t!("Windows has no device to play sound on right now.")
}

impl PlayerView {
    /// Why the video plays without its sound, if it does.
    pub(super) fn why_silent(&self) -> Option<SharedString> {
        match self.facts.sound {
            Sound::None | Sound::Plays => None,
            Sound::NeedsFfmpeg => Some(t!("Windows can't play this video's sound. FFmpeg can.")),
            Sound::Unplayable => Some(t!("This video's sound can't be played here.")),
            Sound::NoDevice => Some(no_device()),
        }
    }

    /// Offers to install FFmpeg for as long as the sound needs that. Once it is here, the video goes on with its sound.
    pub(super) fn offer_ffmpeg(&mut self, cx: &mut Context<Self>) {
        if self.facts.sound != Sound::NeedsFfmpeg {
            self.offer = None;
            return;
        }
        if self.offer.is_some() {
            return;
        }
        let Some(backend) = self.sources.tools.clone() else {
            return;
        };
        let tools = installer(TOOL, backend, cx);
        let progress = cx.observe(&tools, |this, tools, cx| {
            let ffmpeg = tools.read(cx).tool(TOOL);
            if ffmpeg.is_some_and(|ffmpeg| ffmpeg.origin.is_some()) {
                this.offer = None;
                this.send(Command::TrySound);
            }
            cx.notify();
        });
        self.offer = Some(Offer {
            tools,
            _progress: progress,
        });
    }

    /// The card that offers it.
    pub(super) fn offer_view(&self, cx: &App) -> Option<AnyElement> {
        let tools = &self.offer.as_ref()?.tools;
        let card = needed(tools, TOOL, self.why_silent()?, IconName::VolumeX, cx)?;
        Some(
            div()
                .flex_none()
                .w_full()
                .max_w(rems(36.))
                .child(card)
                .into_any_element(),
        )
    }
}

/// The sign in place of the volume, which says `why` there is no sound. A screen reader doesn't read it out where the
/// offer under it says the same (`is_offered`).
pub(super) fn sign(why: SharedString, is_offered: bool, t: &theme::Tokens) -> AnyElement {
    div()
        .id("player-silent")
        .when(!is_offered, |sign| sign.role(Role::Image).aria_label(why.clone()))
        .test_support()
        .flex_none()
        .tooltip(move |window, cx| tooltip(why.clone(), window, cx))
        .child(icon(IconName::VolumeX).size_4().text_color(t.muted_foreground))
        .into_any_element()
}
