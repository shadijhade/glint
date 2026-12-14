//! Going to a line: the one whose number is typed in a small box (Ctrl+G, or a press on the count of lines), or the one
//! a search found.

use super::{TextPreview, end_of};
use crate::components::preview::Spot;
use crate::kit::prelude::*;
use crate::t;
use glint_model::paths::same_path;
use glint_model::text::typed_number;
use gpui_kit::WeakFocusHandle;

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
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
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

    /// Goes to the line that a search found, when it is one of this file and nobody has shown it yet. The keyboard stays
    /// where it is, in the list.
    pub(super) fn show_spot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let line = match cx.try_global::<Spot>() {
            Some(spot) if !spot.shown && same_path(&spot.path, &self.path()) => spot.line,
            _ => return,
        };
        // Marked first: marking it tells every previewer again, and this one must not answer twice.
        cx.global_mut::<Spot>().shown = true;
        self.go_to(usize::try_from(line).unwrap_or(usize::MAX), window, cx);
    }

    /// Scrolls to `line` (1 is the first) and selects it.
    pub(super) fn reveal(&mut self, line: usize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.start.count;
        if line > count && self.start.more {
            // It isn't shown, and no other line is the one that was asked for.
            return self.go_to_end(cx);
        }
        let focused = window.focused(cx);
        self.editor.update(cx, |editor, cx| {
            // What is selected is seen while the keyboard is in the list, too.
            editor.set_selection_focus(focused, cx);
            editor.reveal_line(line.clamp(1, count.max(1)) - 1, cx);
        });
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
