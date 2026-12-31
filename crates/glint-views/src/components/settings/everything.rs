//! Settings → Instant search → Everything: whether an Everything that runs on this PC finds names and tells folder sizes in
//! place of Glint's own index, and how it is doing.
//!
//! The section is there while one runs, or while the switch is on: who has none has nothing to choose.

use super::backend::Backend;
use super::widgets;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{state, t, theme};
use glint_core::everything::{Info, State};
use glint_model::paths::into_text;
use std::sync::Arc;
use std::time::Duration;

/// How long to wait before asking again while it reads its index.
const READING_POLL: Duration = Duration::from_secs(2);

/// The section's card.
pub struct EverythingCard {
    backend: Arc<dyn Backend>,
    info: Info,
    /// The question under way, or the wait for the next one. A new one takes its place.
    asking: Option<Task<()>>,
    _activated: Subscription,
}

impl EverythingCard {
    /// Asks how it does at once, and whenever somebody comes back to the window: it is started and closed elsewhere.
    pub fn new(backend: Arc<dyn Backend>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activated = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.refresh(cx);
            }
        });
        let mut this = Self {
            backend,
            info: Info::default(),
            asking: None,
            _activated: activated,
        };
        this.refresh(cx);
        this
    }

    /// Whether there is something to choose: one runs, or it was chosen.
    #[must_use]
    pub fn is_offered(&self, cx: &App) -> bool {
        state::settings(cx).instant.everything || !matches!(self.info.state, State::Away)
    }

    /// Asks how Everything does, and again in a moment while it reads its index.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        let asked = self.backend.everything_status();
        self.asking = Some(cx.spawn(async move |this, cx| {
            // A question that fails keeps the last answer.
            let Ok(info) = asked.await else { return };
            let reads = matches!(info.state, State::Reading);
            this.update(cx, |this, cx| {
                this.info = info;
                cx.notify();
            })
            .ok();
            if reads {
                cx.background_executor().timer(READING_POLL).await;
                this.update(cx, Self::refresh).ok();
            }
        }));
    }
}

/// What the row says under its name, by how Everything does and whether it `is_on`.
pub(super) fn hint(info: &Info, is_on: bool) -> SharedString {
    let version = info.version.clone().unwrap_or_default();
    match &info.state {
        State::Away => t!("Everything isn't running. Until it is, Glint searches without it"),
        State::TooOld => {
            t!("Glint can ask Everything 1.5 and later, and the one that runs is older. Glint searches without it")
        }
        State::Reading => t!(
            "Everything {version} still reads its index. Until it has, Glint searches without it",
            version = version
        ),
        State::Failed(reason) => t!(
            "Everything can't be asked: {error}. Glint searches without it",
            error = reason
        ),
        State::Ready if info.drives.is_empty() => {
            t!("Everything {version} knows none of this PC's drives", version = version)
        }
        State::Ready if !is_on => t!(
            "Everything {version} is running. It can find names and tell folder sizes in place of Glint's own index",
            version = version
        ),
        State::Ready => {
            let drives = i18n::join(&info.drives, Separator::Comma);
            if info.knows_sizes {
                t!(
                    "Names and folder sizes on {drives} come from Everything {version}",
                    drives = drives,
                    version = version
                )
            } else {
                // For translators: "Index folder size" is a check box in Everything's own options, in its language.
                t!(
                    "Names on {drives} come from Everything {version}. It tells no folder sizes until “Index folder size” is on in its own options",
                    drives = drives,
                    version = version
                )
            }
        }
    }
}

impl Render for EverythingCard {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let is_on = state::settings(cx).instant.everything;
        let row = widgets::switch_row(
            "ask-everything",
            t!("Search with Everything"),
            Some(hint(&self.info, is_on)),
            is_on,
            false,
            |on, _, cx| state::update(cx, |settings| settings.instant.everything = on),
            &t,
        );
        let program = self.info.program.as_ref().filter(|_| is_on).map(|program| {
            let line = t!("It is asked at {path}", path = into_text(program));
            widgets::note(line, &t).id("settings-everything-program").test_support()
        });
        col().child(row).children(program)
    }
}
