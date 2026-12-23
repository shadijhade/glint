//! The drawings that the community's list leaves out of its themes: they are asked for once a theme is seen, and before
//! anything is done that all of it is needed for.

use super::Gallery;
use super::works::Work;
use crate::components::settings::widgets;
use crate::components::studio::keep;
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Tokens};
use glint_core::themes;
use glint_model::style::ThemeFile;
use gpui_kit::accesskit::Live;

/// The most that are asked for at once of the themes that are seen.
const AT_ONCE: usize = 4;

/// What is done with the gallery then.
type Then = Box<dyn FnOnce(&mut Gallery, &mut Window, &mut Context<Gallery>)>;

/// Something that was asked for, and that all of a theme is needed for.
pub(super) struct Waits {
    of: Work,
    then: Then,
}

impl Gallery {
    /// Asks for the drawings of `work`, which is seen, where the list left them out.
    pub(super) fn make_whole(&mut self, work: &Work, window: &Window, cx: &mut Context<Self>) {
        let busy = self.fetching.len() >= AT_ONCE || self.without.contains(&work.key());
        if !busy && self.looks.lacks(work) {
            self.fetch(work, window, cx);
        }
    }

    /// Asks for the drawings of `work`, unless they are on their way.
    fn fetch(&mut self, work: &Work, window: &Window, cx: &mut Context<Self>) {
        let Some(listed) = work.entry().cloned() else {
            return;
        };
        if !self.fetching.insert(work.key()) {
            return;
        }
        let (whole, work) = (self.backend.whole_theme(listed), work.clone());
        cx.spawn_in(window, async move |this, cx| {
            let whole = whole.await;
            this.update_in(cx, |this, window, cx| this.came(&work, whole, window, cx))
                .ok();
        })
        .detach();
    }

    /// The drawings of `work` are here, or can't be had: then what waits for them isn't done, which is said.
    fn came(
        &mut self,
        work: &Work,
        whole: Result<ThemeFile, themes::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = work.key();
        self.fetching.remove(&key);
        // Where a newer list has another theme in that file, they are not that one's.
        if self.newest(work).theme() == work.theme() {
            match whole {
                Ok(theme) => {
                    self.looks.is_whole(work, theme);
                    self.mix_again(cx);
                }
                Err(error) => {
                    let waits = self.doing.as_ref();
                    if waits.is_some_and(|waits| self.lacking(&waits.of).iter().any(|lacks| lacks.key() == key)) {
                        self.doing = None;
                        let said = t!("Couldn't get the drawings of {name}", name = keep::title(work.theme()));
                        widgets::bad(window, cx, said, error.to_string());
                    }
                    // It hangs there without them until the list is asked for again.
                    self.without.insert(key);
                }
            }
        }
        self.go_on(window, cx);
        cx.notify();
    }

    /// `work` as the list has it that there is now.
    pub(super) fn newest(&self, work: &Work) -> Work {
        let nth = self.shelf.place(work.file());
        nth.map_or_else(|| work.clone(), |nth| Work::listed(self.shelf.themes(), nth))
    }

    /// The themes without whose drawings `work` isn't all there yet: itself, or of the room's mix those it has such
    /// parts of.
    fn lacking(&self, work: &Work) -> Vec<Work> {
        let room = self.room.as_ref().filter(|_| work.is_mixed());
        let of = room.and_then(|room| Some(room.mix.drawn_from(room.own()?)));
        let of = of.unwrap_or_else(|| vec![work.clone()]);
        let of = of.iter().map(|work| self.newest(work));
        of.filter(|work| self.looks.lacks(work)).collect()
    }

    /// Does something once all of `work` is here. Where its drawings can't be had that is said, and nothing is done.
    /// Whoever goes on to something else meanwhile doesn't want it any more.
    pub(super) fn once_whole(
        &mut self,
        work: Work,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let then = Box::new(then);
        self.doing = Some(Waits { of: work, then });
        self.go_on(window, cx);
        cx.notify();
    }

    /// Does what waits for drawings once none are lacking. Until then it asks for those that aren't on their way yet.
    pub(super) fn go_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(waits) = &self.doing else {
            return;
        };
        let lacking = self.lacking(&waits.of);
        for work in &lacking {
            self.fetch(work, window, cx);
        }
        if lacking.is_empty()
            && let Some(waits) = self.doing.take()
        {
            (waits.then)(self, window, cx);
        }
    }

    /// The sign that something waits for drawings, in words where there is room for them.
    pub(super) fn waits(&self, has_words: bool, t: &Tokens) -> Option<AnyElement> {
        self.doing.as_ref()?;
        let words = t!("Getting its drawings…");
        let waits = row_start()
            .id("gallery-waits")
            .role(Role::Status)
            .aria_live(Live::Polite)
            .aria_label(words.clone())
            .test_support()
            .flex_none()
            .gap(space(1.5))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(Spinner::new().xsmall().color(t.muted_foreground))
            .children(has_words.then_some(words));
        Some(waits.into_any_element())
    }
}
