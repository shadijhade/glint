//! Going to a line: the one whose number is typed in a small box (Ctrl+G, or a press on the count of lines), or what a
//! search found in one, however far along it is.

use super::{TextPreview, end_of};
use crate::components::preview::previewer::type_over;
use crate::components::preview::{FoundLine, Place, Spot};
use crate::kit::prelude::*;
use crate::kit::{EditorState, RopeExt as _};
use crate::t;
use glint_model::text::typed_number;
use gpui_kit::WeakFocusHandle;
use std::ops::Range;

/// What to go to.
#[derive(Clone, Debug)]
pub(super) struct Goal {
    /// The line (1 is the first).
    pub(super) line: usize,
    /// What is wanted of it, in bytes. None: all of it.
    pub(super) part: Option<Range<usize>>,
}

/// What the editor keeps free behind the longest line.
const MARGIN: Pixels = px(10.);

/// How much of a line is seen before what is gone to in it, where that is longer than the view.
const LEAD: Pixels = px(24.);

/// The box a line's number is typed in, while it is open.
pub(super) struct LineBox {
    input: Entity<InputState>,
    /// What had the keyboard when it opened.
    before: Option<WeakFocusHandle>,
    _events: Subscription,
}

impl TextPreview {
    /// Opens the box, in the place of the count of lines. It takes the keyboard.
    pub(super) fn ask_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = if let Some(open) = &self.line_box {
            open.input.clone()
        } else {
            let before = window.focused(cx).map(|focused| focused.downgrade());
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Go to line")));
            self.line_box = Some(LineBox {
                _events: cx.subscribe_in(&input, window, Self::on_line_box),
                input: input.clone(),
                before,
            });
            cx.notify();
            input
        };
        type_over(&input, window, cx);
    }

    fn on_line_box(
        &mut self,
        input: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => {
                if let Some(line) = line_in(&input.read(cx).value()) {
                    self.close_line_box(window, cx);
                    self.go_to(line, window, cx);
                }
            }
            // In another window, the number may be what is looked for there.
            InputEvent::Blur if window.is_window_active() => {
                self.line_box = None;
                cx.notify();
            }
            InputEvent::Blur | InputEvent::Change | InputEvent::Focus => {}
        }
    }

    /// Closes the box, and gives the keyboard back to what had it.
    fn close_line_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.line_box.take() else {
            return;
        };
        match open.before.and_then(|before| before.upgrade()) {
            Some(before) => window.focus(&before, cx),
            None => self.editor.update(cx, |editor, cx| editor.focus(window, cx)),
        }
        cx.notify();
    }

    /// The box, while it is open.
    pub(super) fn line_box(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let open = self.line_box.as_ref()?;
        let input = Input::new(&open.input).xsmall().aria_label(t!("Go to line"));
        let on_key = cx.listener(|this, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                this.close_line_box(window, cx);
                cx.stop_propagation();
            }
        });
        Some(div().w(space(24.)).on_key_down(on_key).child(input))
    }

    /// Goes to what a search found in a line, when it is one of this file and hasn't been shown in `place` yet. The
    /// keyboard stays where it is, in the list.
    pub(super) fn show_spot(&mut self, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        let Some(FoundLine { line, first, .. }) = Spot::waiting(&self.path(), place, cx).cloned() else {
            return;
        };
        // Marked first: marking it tells every previewer again, and this one must not answer twice.
        cx.global_mut::<Spot>().shown.push(place);
        let line = usize::try_from(line).unwrap_or(usize::MAX);
        self.go_on_to(Goal { line, part: first }, window, cx);
    }

    /// Scrolls to `goal` and selects it.
    pub(super) fn reveal(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.start.count;
        if goal.line > count && self.start.more {
            // It isn't shown, and no other line is the one that was asked for.
            return self.go_to_end(cx);
        }
        let row = goal.line.clamp(1, count.max(1)) - 1;
        let focused = window.focused(cx);
        let part = self.editor.update(cx, |editor, cx| {
            // What is selected is seen while the keyboard is in the list, too.
            editor.set_selection_focus(focused, cx);
            editor.reveal_line(row, cx);
            let line = editor.selected_range();
            // The file may have been written since: all of the line is what is left to show then.
            let part = goal.part.and_then(|part| {
                let part = line.start + part.start..line.end.min(line.start + part.end);
                (!part.is_empty()).then_some(part)
            })?;
            editor.set_selected_range(part, cx);
            Some(())
        });
        if part.is_some() {
            self.show_selected(cx);
        }
    }

    /// Scrolls on to what was just selected, where it isn't in sight yet. The editor goes to its line, and only once that
    /// is laid out is it known how far along the line it is, and on which of its rows. That may take a while: the preview
    /// of another file stays until this one has all that it shows.
    pub(super) fn show_selected(&mut self, cx: &mut Context<Self>) {
        self.unseen = Some(self.editor.read(cx).selected_range());
        cx.notify();
    }

    /// The text was laid out, in the frame before this one.
    pub(super) fn scroll_to_unseen(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let editor = self.editor.read(cx);
        // Something else may have been gone to since.
        let selected = self.unseen.take().filter(|place| *place == editor.selected_range());
        if let Some(offset) = selected.and_then(|place| offset_to_see(&place, editor)) {
            self.editor
                .update(cx, |editor, cx| editor.set_scroll_offset(offset, cx));
        }
    }

    /// Whether it is scrolled, and to its end.
    pub(super) fn is_at_end(&self, cx: &App) -> bool {
        let editor = self.editor.read(cx);
        let (y, end) = (editor.scroll_offset().y, end_of(editor));
        y < px(0.) && y - end < px(1.)
    }

    pub(super) fn go_to_end(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |editor, cx| {
            // The editor goes as far as its text does, once that is laid out.
            let offset = point(editor.scroll_offset().x, Pixels::MIN);
            editor.set_scroll_offset(offset, cx);
        });
    }
}

/// How `editor` has to be scrolled for `place` to be in sight. None when it is, or when its line isn't laid out.
fn offset_to_see(place: &Range<usize>, editor: &EditorState) -> Option<Point<Pixels>> {
    let text = editor.text();
    let row = text.offset_to_point(place.start).row;
    editor.visible_row_range().filter(|rows| rows.contains(&row))?;
    let at = |offset: usize| editor.range_to_bounds(&(offset..offset));
    let (first, last) = (at(place.start)?, at(place.end)?);
    // Every line is laid out from the left. One that is read from the right begins at its other end.
    let left = at(text.line_start_offset(row))?
        .left()
        .min(at(text.line_end_offset(row))?.left());
    let from = first.left().min(last.left()) - left;
    let to = first.left().max(last.left()) - left;
    let (view, offset) = (editor.input_bounds(), editor.scroll_offset());
    // The line numbers beside the text don't scroll.
    let room = view.right() - MARGIN - (left - offset.x);
    let x = if from >= -offset.x && to <= room - offset.x {
        offset.x
    } else if to <= room {
        px(0.)
    } else {
        -(((from + to - room) / 2.).min(from - LEAD).max(px(0.)))
    };
    let y = if first.top() >= view.top() && last.bottom() <= view.bottom() {
        offset.y
    } else {
        (offset.y + view.center().y - first.center().y).clamp(end_of(editor), px(0.))
    };
    let to = point(x, y);
    (to != offset).then_some(to)
}

/// The line that `typed` names: an editor's "120:5" is a line and a column.
fn line_in(typed: &str) -> Option<usize> {
    typed_number(typed.split_once(':').map_or(typed, |(line, _)| line))
}

#[cfg(test)]
mod tests {
    use super::line_in;

    #[test]
    fn a_line_is_a_number_or_an_editors_place() {
        assert_eq!(line_in("120"), Some(120));
        assert_eq!(line_in(" 120 "), Some(120));
        assert_eq!(line_in("120:5"), Some(120));
        assert_eq!(line_in("١٢٠"), Some(120));
        assert_eq!(line_in("1,200"), Some(1200), "as the status line writes it");
        assert_eq!(line_in("99999999999999999999999"), Some(usize::MAX));
        for typed in ["", " ", ":5", "ten", "-3"] {
            assert_eq!(line_in(typed), None, "{typed:?}");
        }
    }
}
