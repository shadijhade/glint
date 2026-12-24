//! The words in a picture, once Windows' OCR read them for Copy text: they are selected with the pointer, as a PDF's are.

use super::PictureView;
use super::moves::Drag;
use crate::components::preview::on_page::{Grain, Selection, lines_of, marked, selected_tone};
use crate::components::preview::previewer::copy_text;
use crate::kit::prelude::*;
use crate::theme;
use glint_model::cut::Cut;
use glint_model::page_text::PageText;
use gpui_kit::{Keystroke, Modifiers};
use std::ops::Range;

/// Where something is in a picture, from its top left corner, or how large that is drawn.
type Extent = (f32, f32);

impl PictureView {
    /// What was read in the picture, if there are words in it.
    fn words(&self) -> Option<&PageText> {
        self.text.get().filter(|text| !text.is_empty())
    }

    /// Where `at` in the window is in the picture, and how large the picture is drawn.
    fn in_picture(&self, at: Point<Pixels>) -> Option<(Extent, Extent)> {
        let placed = self.placed()?;
        let at = at - placed.origin;
        Some((
            (at.x.into(), at.y.into()),
            (placed.size.width.into(), placed.size.height.into()),
        ))
    }

    /// Whether a word stands at `at` in the window, as far as the picture was read.
    pub(super) fn is_over_text(&self, at: Point<Pixels>) -> bool {
        let over = |text: &PageText| self.in_picture(at).is_some_and(|(at, size)| text.is_at(at, size));
        self.space.get().contains(&at) && self.words().is_some_and(over)
    }

    /// The place in the text nearest to `at` in the window, and what `grain` takes around it.
    fn around(&self, at: Point<Pixels>, grain: Grain) -> Option<Range<usize>> {
        let (text, (at, size)) = (self.words()?, self.in_picture(at)?);
        Some(grain.around(text.nearest(at, size)?, text))
    }

    /// A press on a word begins to select, or with Shift goes on from where that was begun. The picture takes the
    /// keyboard, for Ctrl+C.
    pub(super) fn press_on_text(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let grain = Grain::of(window.clicks_on("preview-picture-text", event.click_count));
        if !event.modifiers.shift || self.selection.is_none() {
            let begun = self.around(event.position, grain);
            self.selection = begun.map(|begun| Selection::new(begun, grain));
        }
        self.drag = Some(Drag::Text);
        self.select_to(event.position, cx);
    }

    pub(super) fn select_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let grain = self.selection.as_ref().map(|selection| selection.grain);
        let to = grain.and_then(|grain| self.around(at, grain));
        if let (Some(to), Some(selection)) = (to, &mut self.selection) {
            selection.draw_to(to);
            cx.notify();
        }
    }

    pub(super) fn select_everything(&mut self, cx: &mut Context<Self>) {
        self.selection = self.words().map(|text| Selection::from_to(0, text.as_str().len()));
        cx.notify();
    }

    /// The words selected, which can be none. None before the picture was read, and when it has no words.
    pub(super) fn selected(&self) -> Option<SharedString> {
        let text = self.words()?.as_str();
        let part = self.selection.as_ref().map(|selection| text.cut(selection.range()));
        Some(part.unwrap_or_default().to_owned().into())
    }

    /// The keys of a text: Ctrl+A, Ctrl+C, and Escape, which lets go of the selection. Returns whether it was one.
    pub(super) fn text_key(&mut self, key: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(selected) = self.selected() else {
            return false;
        };
        let ctrl = key.modifiers == Modifiers::control();
        match key.key.as_str() {
            "a" if ctrl => self.select_everything(cx),
            "c" if ctrl && !selected.is_empty() => copy_text(&selected, window, cx),
            "escape" if !selected.is_empty() => {
                self.selection = None;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// What is selected, marked over the picture where that is `placed`, and its lines for a screen reader.
    pub(super) fn text_layer(&self, placed: Bounds<Pixels>, window: &Window, t: &theme::Tokens) -> Option<Div> {
        let text = self.words()?;
        let selected = self.selection.as_ref().map(Selection::range);
        let areas = text.areas_of(selected).flatten();
        let (width, height) = (placed.size.width, placed.size.height);
        let layer = div()
            .absolute()
            .left(placed.left())
            .top(placed.top())
            .w(width)
            .h(height)
            .children(marked(areas.map(|area| (area, selected_tone(t))).collect()))
            .children(lines_of(text, width.into(), height.into(), window));
        Some(layer)
    }
}
