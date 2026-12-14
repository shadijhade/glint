//! Selecting the text on the pages. A page whose text isn't known, such as a scanned one, is selected as a whole: it is
//! read when it is copied.

use super::PdfView;
use crate::keep::Keep;
use crate::kit::prelude::*;
use glint_model::page_text::PageText;
use gpui_kit::MouseMoveEvent;
use std::cmp::Ordering;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

/// How often the pages scroll on while the pointer, selecting text, is above or below them: each frame at 60 Hz.
const TICK: Duration = Duration::from_millis(16);
/// How far they scroll each time, for every pixel that the pointer is away from them.
const PULL: f32 = 0.16;

/// A place in the PDF's text: a byte of the text of a page (0 is the first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Spot {
    pub(super) page: usize,
    pub(super) at: usize,
}

/// What a press of the button takes at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grain {
    Sign,
    Word,
    Line,
}

impl Grain {
    /// A second press takes the word, and a third one the line.
    fn of(presses: usize) -> Self {
        match presses {
            0 | 1 => Grain::Sign,
            2 => Grain::Word,
            _ => Grain::Line,
        }
    }

    fn around(self, at: usize, text: &PageText) -> Range<usize> {
        match self {
            Grain::Sign => at..at,
            Grain::Word => text.word(at),
            Grain::Line => text.line(at),
        }
    }
}

/// The text selected: all from where it was begun to where it was drawn to, whichever comes first.
#[derive(Clone, Debug)]
pub(super) struct Selection {
    begun: Range<Spot>,
    drawn_to: Range<Spot>,
    grain: Grain,
}

impl Selection {
    /// All of `pages`.
    pub(super) fn of(pages: Range<usize>) -> Self {
        let start = Spot {
            page: pages.start,
            at: 0,
        };
        let end = Spot {
            page: pages.end.saturating_sub(1),
            at: usize::MAX,
        };
        Selection {
            begun: start..start,
            drawn_to: end..end,
            grain: Grain::Sign,
        }
    }

    pub(super) fn range(&self) -> Range<Spot> {
        self.begun.start.min(self.drawn_to.start)..self.begun.end.max(self.drawn_to.end)
    }

    /// The pages it is on.
    pub(super) fn pages(&self) -> Range<usize> {
        let Range { start, end } = self.range();
        start.page..end.page + 1
    }

    /// The part of page `page` in it, whose text is `len` bytes long.
    pub(super) fn on_page(&self, page: usize, len: usize) -> Range<usize> {
        let Range { start, end } = self.range();
        // Where on this page `spot` is: one on another page is before its text or after it.
        let place = |spot: Spot| match spot.page.cmp(&page) {
            Ordering::Less => 0,
            Ordering::Equal => spot.at.min(len),
            Ordering::Greater => len,
        };
        place(start)..place(end)
    }
}

/// What the pointer does while its button is held.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Drag {
    /// It moves the pages: where it went down, and where they were then.
    Pages { from: Point<Pixels>, scrolled: (f32, f32) },
    /// It selects text.
    Text,
}

/// A point in the window as the page nearest to it has it.
struct OnPage {
    page: usize,
    at: (f32, f32),
    size: (f32, f32),
}

impl PdfView {
    /// The text of page `page`, if it is known by now.
    pub(super) fn known_text(&self, page: usize) -> Option<Arc<PageText>> {
        self.texts.as_ref()?.known_text(page)
    }

    fn on_page(&self, at: Point<Pixels>) -> Option<OnPage> {
        let layout = self.layout.as_ref()?;
        let scroll = self.scroll.get();
        let (across, down) = (
            f32::from(at.x - scroll.viewport.left()) + scroll.x,
            f32::from(at.y - scroll.viewport.top()) + scroll.y,
        );
        let page = layout.page_at(down);
        let size = layout.extent(page);
        let left = (layout.width(f32::from(scroll.viewport.size.width)) - size.0) / 2.;
        Some(OnPage {
            page,
            at: (across - left, down - layout.top(page)),
            size,
        })
    }

    /// Whether text is written at `at` in the window, as far as it is known.
    pub(super) fn is_over_text(&self, at: Point<Pixels>) -> bool {
        self.scroll.get().viewport.contains(&at)
            && self
                .on_page(at)
                .is_some_and(|OnPage { page, at, size }| self.known_text(page).is_some_and(|text| text.is_at(at, size)))
    }

    /// The place in the text nearest to `at` in the window, and what `grain` takes around it.
    fn around(&self, at: Point<Pixels>, grain: Grain) -> Option<Range<Spot>> {
        let OnPage { page, at, size } = self.on_page(at)?;
        let near = |text: Arc<PageText>| Some(grain.around(text.nearest(at, size)?, &text));
        let place = self.known_text(page).and_then(near).unwrap_or_else(|| {
            // Without its text, a page is before what is selected or in it, by its middle.
            let end = if at.1 < size.1 / 2. { 0 } else { usize::MAX };
            end..end
        });
        Some(Spot { page, at: place.start }..Spot { page, at: place.end })
    }

    /// A press of the left button. On text it begins to select it, with Shift it selects from where that was begun, and
    /// anywhere else it takes hold of the pages.
    pub(super) fn pointer_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let begun = self.selection.take().filter(|_| event.modifiers.shift);
        if let Some(begun) = begun {
            let drawn_to = self.around(event.position, begun.grain);
            self.selection = Some(Selection {
                drawn_to: drawn_to.unwrap_or_else(|| begun.drawn_to.clone()),
                ..begun
            });
            self.draw_selection(window, cx);
        } else if self.is_over_text(event.position) {
            let grain = Grain::of(event.click_count);
            self.selection = self.around(event.position, grain).map(|begun| Selection {
                drawn_to: begun.clone(),
                begun,
                grain,
            });
            self.draw_selection(window, cx);
        } else {
            let scroll = self.scroll.get();
            self.drag = Some(Drag::Pages {
                from: event.position,
                scrolled: (scroll.x, scroll.y),
            });
        }
        cx.notify();
    }

    /// The pointer selects text until the button comes up. The pages scroll on while it is above or below them.
    fn draw_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drag = Some(Drag::Text);
        self.pulling.hold(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if this.update_in(cx, Self::pull).is_err() {
                    return;
                }
            }
        }));
    }

    /// Scrolls toward the pointer when it is past an edge of the pages, and selects as far as it is.
    fn pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = window.mouse_position();
        let pages = self.scroll.get().viewport;
        let past = |at: Pixels, from: Pixels, to: Pixels| f32::from(at - at.clamp(from, to)) * PULL;
        let (across, down) = (
            past(at.x, pages.left(), pages.right()),
            past(at.y, pages.top(), pages.bottom()),
        );
        if self.scroll.by(across, down) {
            self.select_to(at, cx);
        }
    }

    fn select_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(grain) = self.selection.as_ref().map(|selection| selection.grain) else {
            return;
        };
        if let (Some(drawn_to), Some(selection)) = (self.around(at, grain), &mut self.selection) {
            selection.drawn_to = drawn_to;
            cx.notify();
        }
    }

    /// The pointer moved over the pages. Their text is wanted from now on, to know where there is some under it.
    pub(super) fn pointer_over(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if !self.reads || self.is_over_text(event.position) != self.over_text {
            self.reads = true;
            cx.notify();
        }
    }

    /// The pointer moved somewhere in the window: it moves the pages or selects text while the button is held.
    pub(super) fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        match self.drag {
            None => {}
            // The button came up where the window didn't hear it.
            Some(_) if !event.dragging() => self.let_go(cx),
            Some(Drag::Text) => self.select_to(event.position, cx),
            Some(Drag::Pages { from, scrolled: (x, y) }) => {
                let moved = event.position - from;
                if self.scroll.set(x - f32::from(moved.x), y - f32::from(moved.y)) {
                    cx.notify();
                }
            }
        }
    }

    /// The button came up.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        if self.drag.take().is_some() {
            self.pulling = Keep::default();
            cx.notify();
        }
    }

    /// Selects the text of all pages.
    pub(super) fn select_everything(&mut self, cx: &mut Context<Self>) {
        if let Some(count) = self.page_count() {
            self.selection = Some(Selection::of(0..count));
            cx.notify();
        }
    }

    /// What is selected, if anything is.
    pub(super) fn selected(&self) -> Option<&Selection> {
        self.selection
            .as_ref()
            .filter(|selection| !selection.range().is_empty())
    }

    /// Stops what is being copied, or else lets go of the selection. Returns whether there was one of them.
    pub(super) fn give_up(&mut self, cx: &mut Context<Self>) -> bool {
        if self.copying.take().is_none() {
            if self.selected().is_none() {
                return false;
            }
            self.selection = None;
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from_to(begun: (usize, usize), drawn_to: (usize, usize)) -> Selection {
        let spot = |(page, at)| Spot { page, at };
        Selection {
            begun: spot(begun)..spot(begun),
            drawn_to: spot(drawn_to)..spot(drawn_to),
            grain: Grain::Sign,
        }
    }

    #[test]
    fn a_selection_has_the_end_of_its_first_page_all_between_and_the_start_of_its_last() {
        for selection in [from_to((1, 4), (3, 2)), from_to((3, 2), (1, 4))] {
            assert_eq!(selection.pages(), 1..4);
            let parts = (0..5).map(|page| selection.on_page(page, 10)).collect::<Vec<_>>();
            assert_eq!(parts, [10..10, 4..10, 0..10, 0..2, 0..0], "none of the pages beside it");
        }
    }

    #[test]
    fn all_of_a_pdf_goes_to_the_end_of_its_last_page_however_long_that_is() {
        let all = Selection::of(0..3);
        assert_eq!((all.on_page(0, 7), all.on_page(2, 5)), (0..7, 0..5));
        // A page without text is in it as a whole.
        assert_eq!(all.on_page(2, 0), 0..0);
        assert!(!all.range().is_empty());
        assert!(from_to((2, 3), (2, 3)).range().is_empty());
    }

    #[test]
    fn a_selection_by_words_keeps_the_word_it_was_begun_with() {
        let spot = |at| Spot { page: 0, at };
        let mut selection = from_to((0, 0), (0, 0));
        (selection.begun, selection.grain) = (spot(10)..spot(14), Grain::Word);
        selection.drawn_to = spot(20)..spot(23);
        assert_eq!(selection.range(), spot(10)..spot(23));
        selection.drawn_to = spot(2)..spot(5);
        assert_eq!(selection.range(), spot(2)..spot(14));
    }
}
