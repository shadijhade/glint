//! Finding words in the PDF's text: which pages have them. A page is drawn as a picture, so they aren't marked on it.

use super::{PdfView, State, Texts};
use crate::components::preview::find::FindStatus;
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use glint_model::find::Words;
use glint_model::format::plural_sentence;

/// The words looked for, and the pages they are on.
pub(super) struct Search {
    /// None when that is more than can be looked for.
    words: Option<Words>,
    /// The pages that have them (0 is the first), in order, once the text has been looked through.
    pages: Option<Vec<usize>>,
    /// Which way to go as soon as the pages are known: the next match was asked for before.
    step: Option<bool>,
    looking: Keep<Task<()>>,
}

/// Where the text looked for is: "On 1 page", "On 3 pages".
pub(super) fn on_pages(pages: usize) -> SharedString {
    plural_sentence(pages, "On {n} page", "On {n} pages", &[]).into()
}

impl PdfView {
    /// Looks for what is typed in the pages' text, which is read first. The pages stay where they are. Blanks alone end
    /// the search.
    pub(super) fn look_for(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let begins = self.search.is_none();
        self.search = (!typed.trim().is_empty()).then(|| Search {
            words: Words::across_lines(typed),
            pages: None,
            step: None,
            looking: Keep::default(),
        });
        // A text that can't be read isn't read again for each letter typed.
        if begins || !matches!(self.texts, Texts::Failed(_)) {
            self.begin_search(window, cx);
        }
        cx.notify();
    }

    /// Has the text read for what is looked for, once the PDF is open.
    pub(super) fn begin_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.is_some() && self.state == State::Ready {
            self.read_text(window, cx);
        }
    }

    /// Looks through the text, now that it is read.
    pub(super) fn search_text(&mut self, cx: &mut Context<Self>) {
        let (Some(search), Texts::Ready(texts)) = (&mut self.search, &self.texts) else {
            return;
        };
        let (words, texts) = (search.words.clone(), texts.clone());
        let looked = cx.background_spawn(async move {
            let on = |words: &Words| (0..texts.len()).filter(|&page| words.are_in(&texts[page])).collect();
            words.as_ref().map(on).unwrap_or_default()
        });
        search.looking.hold(cx.spawn(async move |this, cx| {
            let pages = looked.await;
            this.update(cx, |this, cx| {
                if let Some(search) = &mut this.search {
                    search.pages = Some(pages);
                    if let Some(forward) = search.step.take() {
                        this.step_match(forward, cx);
                    }
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Goes to the next page that has the words, or to the one before, from the page in view and round the ends.
    pub(super) fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let here = self.current_page().unwrap_or(1) - 1;
        let Some(search) = &mut self.search else {
            return;
        };
        let Some(pages) = &search.pages else {
            search.step = Some(forward);
            return;
        };
        let page = if forward {
            pages.iter().find(|&&page| page > here).or_else(|| pages.first())
        } else {
            pages.iter().rfind(|&&page| page < here).or_else(|| pages.last())
        };
        if let Some(&page) = page {
            self.go_to_page(page + 1, cx);
        }
    }

    pub(super) fn search_status(&self) -> Option<FindStatus> {
        let search = self.search.as_ref()?;
        let found = search.pages.as_ref().map(Vec::len);
        let text = match (&self.texts, found) {
            (Texts::Unread | Texts::Reading, _) => t!("Reading the text…"),
            (Texts::Failed(error), _) => error.to_string().into(),
            (Texts::Ready(_), None) => t!("Searching…"),
            (Texts::Ready(_), Some(0)) => t!("No matches"),
            (Texts::Ready(_), Some(pages)) => on_pages(pages),
        };
        Some(FindStatus {
            text,
            any: found.is_some_and(|pages| pages > 0),
            searching: found.is_none() && !matches!(self.texts, Texts::Failed(_)),
        })
    }
}
