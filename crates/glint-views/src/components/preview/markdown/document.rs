//! A document and the view that draws it.

use super::links::Links;
use super::outline::{self, Heading};
use super::pictures::{Pictures, StandIn};
use super::properties::{Front, Mark};
use super::{MarkdownPreview, alerts, copy};
use crate::components::menus::Node;
use crate::components::preview::Quoted;
use crate::components::preview::find::Matches;
use crate::kit::prelude::*;
use crate::kit::{MarkdownExtensions, RangeHighlight, RenderedText, TextView, TextViewState};
use crate::{i18n, theme};
use glint_core::doctext::Reading;
use glint_core::fsx::TextPreview as TextRead;
use glint_model::entries::FileEntry;
use glint_model::paths::{into_text, parent_path, volume_of};
use glint_model::text::is_rtl_letter;
use gpui_kit::{ListOffset, WeakEntity};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The most lines of a document that are drawn. The view takes memory by the block, and the parser's time for tables
/// grows with the square of their number: the 33,000 short lines that fit in what is read of a file took 340 MB,
/// and 8,700 small tables 17 seconds of a processor. This many lines take 65 MB and 0.4 seconds at most.
pub(super) const MOST_LINES: usize = 4_000;

/// The first [`MOST_LINES`] lines of `text`, and whether it goes on past them.
fn start_of(mut text: String) -> (String, bool) {
    let Some((end, _)) = text.match_indices('\n').nth(MOST_LINES - 1) else {
        return (text, false);
    };
    let more = end + 1 < text.len();
    text.truncate(end + 1);
    (text, more)
}

/// The start of a Markdown file, or of a document as Markdown, ready to show.
#[derive(Clone)]
pub struct Document {
    text: SharedString,
    front: Front,
    headings: Arc<Vec<Heading>>,
    /// The file goes on past `text`.
    more: bool,
    /// The file that has its pictures in it, if it is a document made into Markdown.
    holder: Option<Arc<Path>>,
    /// Where in `text` each slide begins, if it is a presentation.
    slides: Arc<[usize]>,
}

impl Document {
    /// Readies what was read. It goes over the whole text, which isn't work for the UI thread.
    #[must_use]
    pub fn of(read: TextRead) -> Self {
        let (mut text, more) = start_of(read.text);
        let (front, mut start) = Front::of(&text);
        if matches!(front, Front::Nothing) {
            // Two marks with nothing between them.
            text.drain(..start);
            start = 0;
        }
        Self {
            headings: Arc::new(outline::headings(&text, start)),
            text: text.into(),
            front,
            more: read.truncated || more,
            holder: None,
            slides: Arc::default(),
        }
    }

    /// Readies the document in `file`, which was read as Markdown. None when nothing was found in it.
    #[must_use]
    pub fn converted(file: PathBuf, reading: Reading) -> Option<Self> {
        let (text, more) = start_of(reading.text);
        let slides = reading.slides.into_iter().filter(|start| *start < text.len());
        let slides = slides.collect();
        (!text.is_empty()).then(|| Self {
            slides,
            headings: Arc::new(outline::headings(&text, 0)),
            text: text.into(),
            front: Front::Nothing,
            more: reading.more || more,
            holder: Some(file.into()),
        })
    }
}

/// A document in the view that draws it, with its pictures and its links.
pub(super) struct Opened {
    /// Its file's name.
    pub(super) name: SharedString,
    pub(super) links: Arc<Links>,
    /// The file goes on past what is shown.
    pub(super) more: bool,
    front: Front,
    slides: Arc<[usize]>,
    /// The words that the list's search found, in its [`text`](Self::text), until something else is gone to.
    found: Option<Range<usize>>,
    /// How the view draws what isn't plain Markdown.
    extensions: MarkdownExtensions,
    state: Entity<TextViewState>,
    pictures: Entity<Pictures>,
    /// Draws the document again when one of its pictures has been read.
    _picture_read: Subscription,
}

impl Opened {
    /// Opens `document`, the start of `entry`'s file. `preview` follows its links. There is nothing to draw until it has
    /// been [`parsed`](Self::parsed), off the UI thread.
    pub(super) fn new(
        entry: &FileEntry,
        document: &Document,
        preview: WeakEntity<MarkdownPreview>,
        cx: &mut App,
    ) -> Self {
        let extensions = extensions(&document.front, std::iter::empty());
        let state =
            cx.new(|cx| TextViewState::markdown_in_background(&document.text, extensions.clone(), cx).selectable(true));
        // Links are told apart as text.
        let path = into_text(entry.path.clone());
        let links = Arc::new(Links {
            folder: parent_path(&path),
            root: format!("{}\\", volume_of(&path)),
            path,
            headings: document.headings.clone(),
            preview,
        });
        let pictures = cx.new(|cx| Pictures::new(links.clone(), document.holder.clone(), cx));
        // The document is a view of its own.
        let view = state.downgrade();
        let picture_read = cx.observe(&pictures, move |_, cx| {
            view.update(cx, |_, cx| cx.notify()).ok();
        });
        Self {
            name: entry.name.clone().into(),
            links,
            more: document.more,
            front: document.front.clone(),
            slides: document.slides.clone(),
            found: None,
            extensions,
            state,
            pictures,
            _picture_read: picture_read,
        }
    }

    pub(super) fn is_parsed(&self, cx: &App) -> bool {
        self.state.read(cx).is_parsed()
    }

    /// Ends once the document has been parsed.
    pub(super) fn parsed(&self, cx: &mut App) -> impl Future<Output = ()> + use<> {
        let (tell, told) = async_channel::bounded(1);
        let parsed = self.is_parsed(cx);
        let watching = cx.observe(&self.state, move |state, cx| {
            if state.read(cx).is_parsed() {
                // It is full when it has been told before.
                tell.try_send(()).ok();
            }
        });
        async move {
            if !parsed {
                told.recv().await.ok();
            }
            drop(watching);
        }
    }

    /// The view that draws it.
    pub(super) fn view(&self) -> TextView {
        let (pictures, words, links) = (self.pictures.clone(), self.links.clone(), self.links.clone());
        TextView::new(&self.state)
            .selectable(true)
            .scrollable(true)
            .markdown_extensions(self.extensions.clone())
            .code_block_actions(copy::code)
            .table_actions(copy::table)
            .image_source(move |address| Pictures::source(&pictures, address))
            .image_fallback(move |missing| StandIn::new(missing, &words).into_any_element())
            .on_link_click(move |address, _, window, cx| links.follow(&links.action(address), window, cx))
    }

    /// The text as the view draws it.
    pub(super) fn text(&self, cx: &App) -> RenderedText {
        self.state.read(cx).rendered_text()
    }

    /// What is selected of it.
    pub(super) fn selected_text(&self, cx: &App) -> String {
        self.state.read(cx).selected_text()
    }

    /// The place of what is selected in its [`text`](Self::text).
    pub(super) fn selection(&self, cx: &App) -> Option<Range<usize>> {
        let state = self.state.read(cx);
        state.rendered_text().range_for_source(state.selected_source_range()?)
    }

    pub(super) fn select_all(&self, cx: &mut App) {
        self.state.update(cx, TextViewState::select_all);
    }

    pub(super) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.read(cx).focus_handle().clone()
    }

    /// Scrolls it a page. Returns whether it moved.
    pub(super) fn page(&self, page: Page, cx: &mut App) -> bool {
        self.state.update(cx, |state, cx| {
            let step = state.bounds().size.height * 0.85;
            let blocks = state.list_state();
            let before = blocks.logical_scroll_top();
            blocks.scroll_by(match page {
                Page::Down => step,
                Page::Up => -step,
            });
            cx.notify();
            blocks.logical_scroll_top() != before
        })
    }

    /// Scrolls to where it begins.
    pub(super) fn go_to_start(&self, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            state.list_state().scroll_to(ListOffset::default());
            cx.notify();
        });
    }

    /// Scrolls to the block that the bytes at `place` of its source are in.
    pub(super) fn go_to(&self, place: Range<usize>, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            if let Some(shown) = state.rendered_text().range_for_source(place)
                && let Err(e) = state.scroll_to_block(shown, cx)
            {
                glint_core::crash::note(format_args!("couldn't scroll to a heading: {e}"));
            }
        });
    }

    /// Looks for the line that the list's search found, and gives where the words found in it are, to be marked. A slide
    /// has lines that aren't shown, those of its notes: it is scrolled to instead.
    pub(super) fn find(&mut self, wanted: &Quoted, cx: &mut App) -> Option<Range<usize>> {
        let text = self.text(cx);
        let mut pieces = text.pieces();
        let mut slide = None;
        if let Some(number) = wanted.slide {
            slide = self.slide(number, text.source().len());
            let shown = slide.clone().and_then(|slide| text.range_for_source(slide));
            let shown = shown.unwrap_or_default();
            pieces.retain(|piece| shown.contains(&piece.start));
        }
        self.found = wanted.line.place_in(text.as_str(), &pieces, self.more);
        if let (None, Some(slide)) = (&self.found, slide) {
            self.go_to(slide, cx);
        }
        self.found.clone()
    }

    /// Where the slide `number` (1 is the first) is in its source, which has `length` bytes.
    fn slide(&self, number: usize, length: usize) -> Option<Range<usize>> {
        let mut from = self.slides.iter().copied().skip(number.checked_sub(1)?);
        Some(from.next()?..from.next().unwrap_or(length))
    }

    /// Something else is gone to than the words that the list's search found. Gives where those are.
    pub(super) fn leave_found(&mut self) -> Option<Range<usize>> {
        self.found.take()
    }

    /// Marks `matches`, places in its [`text`](Self::text), and over them the one gone to, or what the list's search
    /// found. That is scrolled to if it is to be `revealed`.
    pub(super) fn mark(&mut self, matches: Option<&Matches<usize>>, revealed: bool, cx: &mut App) {
        let t = theme::tokens(cx);
        let (others, found) = (theme::match_tone(t), theme::found_tone(t));
        let is_found = self.found.is_some();
        let current = self.found.clone().or_else(|| matches.and_then(Matches::current));
        let places = || matches.into_iter().flat_map(Matches::places).cloned();
        // The kit draws no marks in the properties.
        let each = places().map(|place| {
            let tone = if current.as_ref() == Some(&place) {
                found
            } else {
                others
            };
            (place, tone)
        });
        self.extensions = extensions(&self.front, each);
        let marks = places().map(|place| RangeHighlight::new(place, others));
        let mark = current.iter().map(|place| RangeHighlight::new(place.clone(), found));
        let marked = self.state.update(cx, |state, cx| {
            state.set_range_highlights(marks.chain(mark), cx)?;
            match &current {
                Some(place) if revealed && is_found => state.reveal_range_in_middle(place.clone(), cx),
                Some(place) if revealed => state.reveal_range(place.clone(), cx),
                _ => Ok(()),
            }
        });
        if let Err(e) = marked {
            glint_core::crash::note(format_args!("couldn't show what was found in a document: {e}"));
        }
    }

    /// Readies it to take the place of `before`, the same document before it was written again: it is scrolled to where
    /// that is, and has its pictures until they have been read again.
    pub(super) fn follow(&self, before: &Self, cx: &mut App) {
        let shown = before.state.read(cx);
        let (text, top) = (shown.rendered_text(), shown.list_state().logical_scroll_top());
        self.state
            .update(cx, |state, cx| state.scroll_to_same_place(&text, top, cx));
        let pictures = before.pictures.update(cx, |pictures, _| pictures.hand_over());
        self.pictures.update(cx, |own, _| own.show_before(pictures));
    }

    /// Readies it to be kept out of sight, as it is and where it is. Its pictures, the most of it, are read again when
    /// it is back.
    pub(super) fn rest(&mut self, cx: &mut App) {
        self.leave_found();
        self.mark(None, false, cx);
        self.pictures.update(cx, |pictures, _| pictures.let_go());
    }

    /// The outline's rows.
    pub(super) fn outline(&self, cx: &App) -> Vec<Node> {
        outline::rows(&self.links.headings, &self.text(cx))
    }

    /// Whether there is more than a title to go to.
    pub(super) fn has_outline(&self) -> bool {
        self.links.headings.len() > 1
    }

    /// Whether its lines start at the right, as its title does: a line starts where its own letters do, in a window of
    /// any language.
    pub(super) fn starts_at_the_right(&self) -> bool {
        let mut letters = self.links.headings.iter().flat_map(|heading| heading.slug.chars());
        letters
            .find(|c| c.is_alphabetic())
            .map_or_else(i18n::is_rtl, is_rtl_letter)
    }
}

/// How the view draws what isn't plain Markdown: what is before the text, with `marks` in it, and the alerts.
fn extensions(front: &Front, marks: impl Iterator<Item = Mark>) -> MarkdownExtensions {
    front.drawn(alerts::alerts(MarkdownExtensions::default()), marks)
}

#[cfg(test)]
impl Opened {
    pub(super) fn found(&self) -> Option<Range<usize>> {
        self.found.clone()
    }

    pub(super) fn state(&self) -> &Entity<TextViewState> {
        &self.state
    }

    pub(super) fn pictures(&self) -> &Entity<Pictures> {
        &self.pictures
    }
}
