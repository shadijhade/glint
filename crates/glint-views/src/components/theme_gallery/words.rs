//! What the themes say of themselves, to press: under the box while something is looked for.

use super::{Gallery, Section};
use crate::components::settings::widgets;
use crate::kit::prelude::*;
use crate::t;
use crate::theme::{self, Tokens};
use glint_model::format::format_count;

/// How high the row is, and the room between two words, in units of [`space`].
const HIGH: Pixels = px(36.);
const GAP: f32 = 1.5;
/// How many words are offered at most.
const MOST: usize = 16;

impl Gallery {
    /// Whether they are seen: while something is typed or chosen, or is about to be. Among the ideas it is the one that was
    /// chosen before, which they are of too.
    fn has_words(&self, window: &Window, cx: &App) -> bool {
        let has_keyboard =
            || self.search.focus_handle(cx).is_focused(window) || self.words.contains_focused(window, cx);
        match self.section {
            Section::Community => !self.shelf.themes().is_empty() && (!self.sought.is_nothing() || has_keyboard()),
            Section::Ideas => self.sought.tag.is_some(),
            Section::Yours => false,
        }
    }

    /// How much of the window they take.
    pub(super) fn words_high(&self, window: &Window, cx: &App) -> Pixels {
        if self.has_words(window, cx) { HIGH } else { px(0.) }
    }

    /// The words that those that were found have, the commonest first, each with how many have it: as many as there is
    /// room for.
    pub(super) fn words(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_words(window, cx) {
            return None;
        }
        let counts = self.section == Section::Community;
        let mut tags = if counts { self.offers.tags.clone() } else { Vec::new() };
        // The one that is chosen is always there, to be let go of again.
        if let Some(chosen) = &self.sought.tag {
            let at = tags.iter().position(|(tag, _)| tag == chosen);
            let chosen = at.map_or_else(|| (chosen.clone(), 0), |at| tags.remove(at));
            tags.insert(0, chosen);
        }
        let clear = |cx: &mut Context<Self>| {
            widgets::quiet_button("gallery-clear", t!("Clear")).on_click(cx.listener(|this, _, window, cx| {
                this.presses.begin_anew();
                this.forget_sought(window, cx);
            }))
        };
        let has_clear = !self.sought.is_nothing();
        let gap = space(GAP).to_pixels(window.rem_size());
        let mut room = window.viewport_size().width - px(super::PAD * 2.);
        if has_clear {
            room -= width_of(clear(cx), window, cx) + gap;
        }
        let mut words = Vec::new();
        for (tag, many) in tags.into_iter().take(MOST) {
            let many = counts.then_some(many);
            let wide = width_of(self.word(&tag, many, t, cx), window, cx);
            // The first is there in any window: it may be the one that is chosen.
            if wide > room && !words.is_empty() {
                break;
            }
            room -= wide + gap;
            words.push(self.word(&tag, many, t, cx));
        }
        let row = row_start()
            .track_focus(&self.words)
            // A press beside the words gives the keyboard to the wall, as it does anywhere else. They go with that.
            .on_any_mouse_down(cx.listener(|this, _, window, cx| {
                if !window.default_prevented() {
                    this.presses.begin_anew();
                    this.focus.focus(window, cx);
                    window.prevent_default();
                }
            }))
            .flex_none()
            .w_full()
            .h(HIGH)
            .px(px(super::PAD))
            .gap(space(GAP))
            .child(
                row_start()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .gap(space(GAP))
                    .overflow_hidden()
                    .children(words),
            )
            .children(has_clear.then(|| clear(cx)));
        Some(arrives("gallery-words", row, Arrival::from(0., -6.).over(theme::motion::FAST)).into_any_element())
    }

    /// The word `tag`, which so `many` have where that is counted. A press leaves only those, or lets go of them again.
    fn word(&self, tag: &str, many: Option<usize>, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let on = self.sought.tag.as_deref() == Some(tag);
        let many = many.map(format_count);
        let said = match &many {
            Some(many) => format!("{tag} ({many})").into(),
            None => SharedString::from(tag.to_owned()),
        };
        let (word, hover, ring) = (tag.to_owned(), t.accent, t.ring);
        row_start()
            .id(widgets::id(&["gallery-word", tag]))
            .role(Role::Button)
            .aria_label(said)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .test_support()
            .tab_index(0)
            .flex_none()
            .h(px(24.))
            .px(px(8.))
            .gap(px(5.))
            .rounded_full()
            .border_1()
            .border_color(transparent_black())
            .focus_visible(move |word| word.border_color(ring))
            .text_size(theme::size::XS)
            .bg(if on { t.selected } else { t.foreground.opacity(0.05) })
            .when(on, |word| word.font_weight(FontWeight::MEDIUM))
            .when(!on, |word| word.hover(move |word| word.bg(hover)))
            .cursor_pointer()
            .on_any_mouse_down(|_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sought.tag = (!on).then(|| word.clone());
                // The words are in other places then.
                this.presses.begin_anew();
                this.seek(cx);
            }))
            .child(isolate(tag.to_owned()))
            .children(many.map(|many| div().text_color(t.muted_foreground).child(many)))
            .into_any_element()
    }
}

/// How wide `part` is in the gallery's letters when it has all the room it wants.
fn width_of(part: impl IntoElement, window: &mut Window, cx: &mut App) -> Pixels {
    let room = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
    let part = div().font_family(theme::ui_font(cx)).child(part);
    part.into_any_element().layout_as_root(room, window, cx).width.ceil()
}
