//! Finding words on the pages. The pages that the file has text for come first, from the one in view to the last and
//! then from the first. The words are looked for in the pictures of the others after that, as it takes Windows a while to
//! recognize those.

use super::select::Spot;
use super::texts::{Texts, Written};
use super::{PdfView, State};
use crate::components::preview::find::{FindStatus, Matches};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::t;
use glint_core::ocr;
use glint_model::find::Words;
use glint_model::page_text::PageText;
use gpui_kit::AsyncApp;
use std::iter;
use std::ops::Range;

/// The most matches that are gone through.
const MOST_MATCHES: usize = 10_000;

/// What is looked for, and where it was found so far.
pub(super) struct Search {
    /// What was typed, to look for it once the PDF is open.
    typed: SharedString,
    matches: Matches<Spot>,
    /// The match gone to is still to be brought into view.
    pub(super) unseen: bool,
    /// The page whose words are being recognized (0 is the first).
    recognizing: Option<usize>,
    /// Why Windows can't look for words in pictures.
    failed: Option<ocr::Error>,
    looking: Keep<Task<()>>,
}

impl Search {
    /// The matches on page `page`.
    pub(super) fn on_page(&self, page: usize) -> &[Range<Spot>] {
        let places = self.matches.places();
        let from = places.partition_point(|place| place.start.page < page);
        let to = places.partition_point(|place| place.start.page <= page);
        &places[from..to]
    }

    /// The match gone to.
    pub(super) fn current(&self) -> Option<Range<Spot>> {
        self.matches.current()
    }
}

/// Which page is being read, where that takes a while.
pub(super) fn reading_page(page: usize, count: usize) -> SharedString {
    // For translators: Windows is recognizing the words in the picture of a page: "Reading page 3 of 120…".
    t!("Reading page {n} of {count}…", n = page + 1, count = count)
}

/// Where `words` are in `text`, the text of page `page`.
fn places(words: &Words, text: &PageText, page: usize) -> Vec<Range<Spot>> {
    let spot = |at| Spot { page, at };
    let places = words.places(text.as_str());
    places.map(|place| spot(place.start)..spot(place.end)).collect()
}

/// Looks for `words` on all of the `count` pages, from page `from` on, and tells `view` what it finds. It ends early when
/// the view has as many matches as it takes, which is None.
async fn look_through(
    view: &WeakEntity<PdfView>,
    texts: &Texts,
    words: &Words,
    from: usize,
    count: usize,
    cx: &mut AsyncApp,
) -> Option<()> {
    let mut pictures = Vec::new();
    for pages in [from..count, 0..from] {
        for page in pages {
            let (texts, words) = (texts.clone(), words.clone());
            let found = cx.background_spawn(async move {
                match texts.written(page).await {
                    Written::Text(text) => Some(places(&words, &text, page)),
                    Written::Bare => None,
                }
            });
            match found.await {
                Some(found) => add_matches(view, found, cx)?,
                None => pictures.push(page),
            }
        }
        view.update(cx, |view, cx| view.change_matches(Matches::go_round, cx))
            .ok()?;
    }
    for page in pictures {
        view.update(cx, |view, cx| view.recognizing(page, cx)).ok()?;
        let (texts, words) = (texts.clone(), words.clone());
        let found = cx.background_spawn(async move {
            let text = texts.read(page).await?;
            Ok(places(&words, &text, page))
        });
        match found.await {
            Ok(found) => add_matches(view, found, cx)?,
            Err(error) => {
                view.update(cx, |view, _| view.cant_recognize(error)).ok()?;
                break;
            }
        }
    }
    view.update(cx, |view, cx| view.change_matches(|matches| matches.add([], true), cx))
        .ok()?
}

/// Gives `view` the matches on a page. None when it takes no more.
fn add_matches(view: &WeakEntity<PdfView>, found: Vec<Range<Spot>>, cx: &mut AsyncApp) -> Option<()> {
    if found.is_empty() {
        return Some(());
    }
    view.update(cx, |view, cx| {
        view.change_matches(|matches| matches.add(found, false), cx)
    })
    .ok()?
}

impl PdfView {
    /// Looks for what is typed on the pages. Blanks alone end the search.
    pub(super) fn look_for(&mut self, typed: SharedString, cx: &mut Context<Self>) {
        let from = self.look_from();
        self.search = (!typed.trim().is_empty()).then(|| Search {
            typed,
            matches: Matches::new(from, MOST_MATCHES),
            unseen: false,
            recognizing: None,
            failed: None,
            looking: Keep::default(),
        });
        cx.notify();
        let (Some(search), Some(texts), Some(layout)) = (&mut self.search, &self.texts, &self.layout) else {
            return;
        };
        if self.state != State::Ready {
            return;
        }
        let Some(words) = Words::across_lines(&search.typed) else {
            search.matches.add([], true);
            return;
        };
        let (texts, count) = (texts.clone(), layout.len());
        search.looking.hold(cx.spawn(async move |view, cx| {
            look_through(&view, &texts, &words, from.page, count, cx).await;
        }));
    }

    /// Looks for what was typed while the PDF was being opened.
    pub(super) fn begin_search(&mut self, cx: &mut Context<Self>) {
        if let Some(search) = self.search.take() {
            self.look_for(search.typed, cx);
        }
    }

    /// Where a search begins: at the match gone to or the selected text while that is on a page in view, or else at the
    /// first line in view.
    fn look_from(&self) -> Spot {
        let current = self.search.as_ref().and_then(Search::current).map(|place| place.start);
        let selected = self.selection.as_ref().map(|selection| selection.range().start);
        let in_view = self.pages_in_view();
        [current, selected]
            .into_iter()
            .flatten()
            .find(|spot| in_view.contains(&spot.page))
            .unwrap_or_else(|| self.first_in_view())
    }

    /// Takes in what is new about the matches, and goes to the first once it is known. None when no more are wanted.
    fn change_matches(&mut self, change: impl FnOnce(&mut Matches<Spot>), cx: &mut Context<Self>) -> Option<()> {
        let search = self.search.as_mut()?;
        let waited = search.matches.current().is_none();
        change(&mut search.matches);
        search.unseen |= waited && search.matches.current().is_some();
        if search.matches.is_over() {
            search.recognizing = None;
        }
        cx.notify();
        (!search.matches.is_over()).then_some(())
    }

    fn recognizing(&mut self, page: usize, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.recognizing = Some(page);
            cx.notify();
        }
    }

    fn cant_recognize(&mut self, error: ocr::Error) {
        if let Some(search) = &mut self.search {
            search.failed = Some(error);
        }
    }

    /// Goes to the match after the one gone to, or to the one before.
    pub(super) fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.search {
            search.matches.step(forward);
            search.unseen = search.matches.current().is_some();
            cx.notify();
        }
    }

    /// Brings the match gone to into view, as the pages are about to be drawn. When the text of its page is no longer in
    /// memory that is done once it was read again, and the page alone is gone to until then.
    pub(super) fn show_match(&mut self) {
        let Some(search) = self.search.as_mut().filter(|search| search.unseen) else {
            return;
        };
        let Some(Range { start, end }) = search.matches.current() else {
            return;
        };
        let text = self.texts.as_ref().and_then(|texts| texts.known_text(start.page));
        search.unseen = text.is_none();
        let place = |text: &PageText| text.areas_of(iter::once(start.at..end.at)).next()?.first().copied();
        match text.as_deref().and_then(place) {
            Some(area) => self.reveal(start.page, area),
            None => self.put_at_top(start.page),
        }
    }

    pub(super) fn search_status(&self) -> Option<FindStatus> {
        let search = self.search.as_ref()?;
        let mut status = search.matches.status(false);
        if !status.any {
            if let Some(error) = &search.failed {
                status.text = error.to_string().into();
            } else if let Some(page) = search.recognizing {
                status.text = reading_page(page, self.page_count().unwrap_or(0));
            }
        }
        Some(status)
    }
}
