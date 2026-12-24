//! The text on what is shown as a picture, a PDF's page or a photo of one: selecting it with the pointer, by letters,
//! words or lines, what is marked over the picture, and its lines for a screen reader.

use crate::kit::prelude::*;
use crate::theme;
use glint_model::cut::Cut;
use glint_model::page_text::{Area, PageText};
use gpui_kit::{CursorStyle, DispatchPhase, MouseButton, MouseMoveEvent, MouseUpEvent, canvas, fill};
use std::ops::Range;

/// What a press of the button takes at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Grain {
    Sign,
    Word,
    Line,
}

impl Grain {
    /// A second press takes the word, and a third one the line.
    pub(super) fn of(presses: usize) -> Self {
        match presses {
            0 | 1 => Grain::Sign,
            2 => Grain::Word,
            _ => Grain::Line,
        }
    }

    /// What it takes around the place `at`.
    pub(super) fn around(self, at: usize, text: &PageText) -> Range<usize> {
        match self {
            Grain::Sign => at..at,
            Grain::Word => text.word(at),
            Grain::Line => text.line(at),
        }
    }
}

/// The text selected: all from where it was begun to where it was drawn to, whichever comes first. `T` is a place in the
/// text.
#[derive(Clone, Debug)]
pub(super) struct Selection<T> {
    begun: Range<T>,
    drawn_to: Range<T>,
    pub(super) grain: Grain,
}

impl<T: Copy + Ord> Selection<T> {
    /// What a press took: `begun`.
    pub(super) fn new(begun: Range<T>, grain: Grain) -> Self {
        Self {
            drawn_to: begun.clone(),
            begun,
            grain,
        }
    }

    /// All from `start` to `end`, as if it was drawn from there to here: Shift and a press move its end.
    pub(super) fn from_to(start: T, end: T) -> Self {
        Self {
            begun: start..start,
            drawn_to: end..end,
            grain: Grain::Sign,
        }
    }

    pub(super) fn draw_to(&mut self, to: Range<T>) {
        self.drawn_to = to;
    }

    pub(super) fn range(&self) -> Range<T> {
        self.begun.start.min(self.drawn_to.start)..self.begun.end.max(self.drawn_to.end)
    }
}

/// What the text selected is marked with.
pub(super) fn selected_tone(t: &theme::Tokens) -> Hsla {
    t.primary.opacity(0.3)
}

/// `marks` on a page, each in its color.
pub(super) fn marked(marks: Vec<(Area, Hsla)>) -> Option<impl IntoElement> {
    (!marks.is_empty()).then(|| {
        canvas(
            |_, _, _| {},
            move |page, (), window, _| {
                for (area, tone) in marks {
                    let [left, top, right, bottom] = area.on_page(page.size.width.into(), page.size.height.into());
                    let corner = |x: f32, y: f32| page.origin + point(px(x), px(y));
                    window.paint_quad(fill(
                        Bounds::from_corners(corner(left, top), corner(right, bottom)),
                        tone,
                    ));
                }
            },
        )
        .absolute()
        .inset_0()
    })
}

/// The lines of `text` where they stand on a page this wide and high, while a screen reader listens: the page is a
/// picture.
pub(super) fn lines_of(text: &PageText, width: f32, height: f32, window: &Window) -> Option<impl IntoElement + use<>> {
    if !window.is_a11y_active() && !cfg!(any(test, feature = "test-support")) {
        return None;
    }
    let lines = text.lines().zip(text.areas_of(text.lines())).enumerate();
    let lines = lines.filter_map(|(n, (line, areas))| {
        let [left, top, right, bottom] = areas
            .into_iter()
            .map(|area| area.on_page(width, height))
            .reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])?;
        Some(
            div()
                .id(("page-line", n))
                .role(Role::Label)
                .aria_label(text.as_str().cut(line).to_owned())
                .test_support()
                .absolute()
                .left(px(left))
                .top(px(top))
                .w(px(right - left))
                .h(px(bottom - top)),
        )
    });
    Some(div().absolute().inset_0().children(lines))
}

/// Tells the view where the pointer goes in the window (`moved`) and that its button came up (`let_go`), also outside
/// of what was pressed. While it is `held`, it shows as that cursor.
pub(super) fn following<V: 'static>(
    held: Option<CursorStyle>,
    moved: fn(&mut V, &MouseMoveEvent, &mut Context<V>),
    let_go: fn(&mut V, &mut Context<V>),
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let view = cx.weak_entity();
    canvas(
        |_, _, _| {},
        move |_, (), window, _| {
            if let Some(cursor) = held {
                window.set_window_cursor_style(cursor);
            }
            window.on_mouse_event({
                let view = view.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture {
                        view.update(cx, |view, cx| moved(view, event, cx)).ok();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    view.update(cx, let_go).ok();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_by_words_keeps_the_word_it_was_begun_with() {
        let mut selection = Selection::new(10..14, Grain::Word);
        selection.draw_to(20..23);
        assert_eq!(selection.range(), 10..23);
        selection.draw_to(2..5);
        assert_eq!(selection.range(), 2..14);
    }
}
