//! What the list's search found on a page: its page is gone to, and it is selected once the page's text is read.

use super::PdfView;
use super::select::{Selection, Spot};
use super::texts::Written;
use crate::components::preview::{self, FoundAt, Passage, Place};
use crate::kit::prelude::*;
use glint_model::page_text::PageText;
use glint_model::paths::into_text;
use std::iter;
use std::ops::Range;

/// What is to be shown.
pub(super) struct Wanted {
    passage: Passage,
    /// Its page was gone to. From then on the pages are where they are scrolled to.
    is_there: bool,
}

/// Where `passage` is in `text`, that of its page. None when something else is written there: a line that is very long
/// was found in a part of it, or the file has changed.
fn place_in(text: &PageText, passage: &Passage) -> Option<Range<usize>> {
    let above = usize::try_from(passage.line).ok()?.checked_sub(1)?;
    let start = text.lines().nth(above)?.start;
    let place = start + passage.first.start..start + passage.first.end;
    (text.as_str().get(place.clone()) == Some(&passage.words)).then_some(place)
}

impl PdfView {
    /// Shows what the list's search found in this PDF, now and whenever one of its lines is pressed there: once in
    /// `place`. The keyboard stays where it is, in the list.
    pub(super) fn show_passages(&mut self, place: Place, cx: &mut Context<Self>) {
        let pressed = cx.observe_global::<preview::Spot>(move |this, cx| this.want_passage(place, cx));
        self.subscriptions.push(pressed);
        self.want_passage(place, cx);
    }

    fn want_passage(&mut self, place: Place, cx: &mut Context<Self>) {
        let path = into_text(self.entry.path.clone());
        let Some(FoundAt::Page(passage)) = preview::Spot::waiting(&path, place, cx).cloned() else {
            return;
        };
        // Marked first: marking it tells every previewer again, and this one must not answer twice.
        cx.global_mut::<preview::Spot>().shown.push(place);
        self.wanted = Some(Wanted {
            passage,
            is_there: false,
        });
        self.selection = None;
        self.reads = true;
        cx.notify();
    }

    /// Goes to what is wanted and selects it, as the pages are about to be drawn. Until the text of its page is read the
    /// page alone is gone to.
    pub(super) fn show_wanted(&mut self) {
        let Some(Wanted { passage, is_there }) = self.wanted.take() else {
            return;
        };
        let count = self.page_count().unwrap_or(0);
        let Some(page) = passage.page.checked_sub(1).filter(|&page| page < count) else {
            return;
        };
        let known = self.texts.as_ref().and_then(|texts| texts.known(page));
        let is_read = known.is_some();
        let found = known.and_then(|written| match written {
            Written::Text(text) => {
                let place = place_in(&text, &passage)?;
                let area = text.areas_of(iter::once(place.clone())).next()?.first().copied();
                Some((place, area))
            }
            Written::Bare => None,
        });
        match &found {
            Some((_, Some(area))) if !is_there || self.pages_in_view().contains(&page) => self.reveal(page, *area),
            None if !is_there => self.put_at_top(page),
            _ => {}
        }
        if let Some((place, _)) = found {
            let spot = |at| Spot { page, at };
            self.selection = Some(Selection::from_to(spot(place.start), spot(place.end)));
        } else if !is_read {
            self.wanted = Some(Wanted {
                passage,
                is_there: true,
            });
        }
    }
}
