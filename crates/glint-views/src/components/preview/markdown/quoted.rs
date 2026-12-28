//! What the list's search found in the document: the line is looked for in the text that is drawn, marked and scrolled to.

use super::MarkdownPreview;
use crate::components::preview::find::TextSearch;
use crate::components::preview::{FoundAt, Place, Spot};
use crate::kit::prelude::*;

impl MarkdownPreview {
    /// Shows what the list's search found in the document, now and whenever one of its lines is pressed there: once in
    /// `place`. The keyboard stays where it is, in the list.
    pub(super) fn show_quoted(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.pressed
            .hold(cx.observe_global_in::<Spot>(window, move |this, window, cx| this.want(place, window, cx)));
        self.want(place, window, cx);
    }

    fn want(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = Spot::take(self.previewed(), place, cx, |found| match found {
            FoundAt::Quote(quoted) => Some(quoted.clone()),
            _ => None,
        });
        if wanted.is_some() {
            self.wanted = wanted;
            self.go_back_to_first(window, cx);
            self.show_wanted(cx);
        }
    }

    /// Marks what is wanted and scrolls to it, once there is a text to look in. The search in the document goes on from
    /// there.
    pub(super) fn show_wanted(&mut self, cx: &mut Context<Self>) {
        if !self.shown.is_parsed(cx) {
            return;
        }
        let Some(wanted) = self.wanted.take() else { return };
        let found = self.shown.find(&wanted, cx);
        if let Some(found) = &found
            && let Some(search) = self.search.take()
        {
            self.search = TextSearch::new(search.typed, self.shown.text(cx).as_str(), found.start);
        }
        self.show_matches(found.is_some(), cx);
    }
}
