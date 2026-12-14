//! The find bar between the header and the previewer: Ctrl+F opens it, and Escape takes it away. A previewer with a box
//! of its own to look for words in has the keyboard sent there instead.

use super::{EntryView, Place};
#[cfg(test)]
use crate::components::preview::find::FindStatus;
use crate::components::preview::find::{FindCommand, Searched};
use crate::components::preview::previewer::Copyable;
use crate::components::preview::toolbar::tool_button;
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::{t, theme};
use gpui_kit::WeakFocusHandle;
use gpui_kit::accesskit::Live;

/// The longest text selected that the bar opens with, in bytes: longer, it is a passage and not words to look for.
const MOST_WORDS: usize = 200;

/// The words looked for last, in any preview.
struct LastWords(SharedString);

impl Global for LastWords {}

/// The find bar while it is open.
pub(super) struct FindBar {
    input: Entity<InputState>,
    /// On the bar as a whole, to tell whether the keyboard is in it.
    focus: FocusHandle,
    /// What had the keyboard when it opened.
    before: Option<WeakFocusHandle>,
    _events: Subscription,
}

impl FindBar {
    fn new(words: SharedString, window: &mut Window, cx: &mut Context<EntryView>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Find")).default_value(words));
        let events = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| {
            let command = match event {
                InputEvent::Change => {
                    let words = input.read(cx).value();
                    if !words.is_empty() {
                        cx.set_global(LastWords(words.clone()));
                    }
                    FindCommand::Look(words)
                }
                InputEvent::PressEnter { shift: false, .. } => FindCommand::Next,
                InputEvent::PressEnter { shift: true, .. } => FindCommand::Previous,
                InputEvent::Focus | InputEvent::Blur => return,
            };
            this.built.previewer.find_with(command, window, cx);
        });
        Self {
            input,
            focus: cx.focus_handle(),
            before: window.focused(cx).map(|focused| focused.downgrade()),
            _events: events,
        }
    }
}

impl EntryView {
    /// Ctrl+F: opens the find bar, or sends the keyboard to the previewer's own box. Either has its words selected, to
    /// be typed over. Returns false where no words can be looked for.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let input = match (self.built.previewer.searched(cx), &self.find) {
            (None, _) => return false,
            (Some(Searched::ByBox(input)), _) => input,
            (Some(Searched::ByBar), Some(bar)) => bar.input.clone(),
            (Some(Searched::ByBar), None) => self.open_find(window, cx),
        };
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        true
    }

    /// Opens the bar, looking for the words selected in the previewer, or else for the ones looked for last.
    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let words = match self.built.previewer.copyable(window, cx) {
            Some(Copyable::Text(text)) if are_words(&text) => text,
            _ => cx
                .try_global::<LastWords>()
                .map_or_else(SharedString::default, |last| last.0.clone()),
        };
        let bar = FindBar::new(words, window, cx);
        let input = bar.input.clone();
        self.find = Some(bar);
        self.begin_find(window, cx);
        cx.notify();
        input
    }

    /// Has the previewer look for the bar's words, which it hasn't heard yet. One that isn't searched with the bar takes
    /// it away.
    pub(super) fn begin_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shows_find(cx) {
            self.find = None;
            return;
        }
        let words = self.find.as_ref().map(|bar| bar.input.read(cx).value());
        if let Some(words) = words.filter(|words| !words.is_empty()) {
            let look = FindCommand::Look(words);
            self.built.previewer.find_with(look, window, cx);
        }
    }

    /// Takes the bar away and ends its search. The keyboard goes back to where it was if the bar has it. Returns
    /// whether there was a bar to take away.
    pub fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.shows_find(cx) {
            return false;
        }
        let Some(bar) = self.find.take() else {
            return false;
        };
        let nothing = FindCommand::Look(SharedString::default());
        self.built.previewer.find_with(nothing, window, cx);
        if bar.focus.contains_focused(window, cx)
            && let Some(before) = bar.before.and_then(|before| before.upgrade())
        {
            window.focus(&before, cx);
        }
        cx.notify();
        true
    }

    /// What the bar says of the words looked for.
    #[cfg(test)]
    #[must_use]
    pub fn find_status(&self, cx: &App) -> Option<FindStatus> {
        self.built.previewer.find_status(cx)
    }

    /// Whether the bar is on screen: it isn't while the previewer says why it can't show the file, for one.
    fn shows_find(&self, cx: &App) -> bool {
        self.find.is_some() && matches!(self.built.previewer.searched(cx), Some(Searched::ByBar))
    }

    /// The bar: the box, what was found, the buttons to the matches and the one that closes it.
    pub(super) fn find_bar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let bar = self.find.as_ref().filter(|_| self.shows_find(cx))?;
        let prefix = self.place.prefix();
        let found = self.built.previewer.find_status(cx);
        let any = found.as_ref().is_some_and(|found| found.any);
        let (text, searching) = found.map_or_else(Default::default, |found| (found.text, found.searching));
        let step = |id, glyph, name, hint, command: FindCommand| {
            tool_button(format!("{prefix}-find-{id}"), glyph, name, hint)
                .disabled(!any)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.built.previewer.find_with(command.clone(), window, cx);
                }))
        };
        let previous = step(
            "previous",
            IconName::ChevronUp,
            t!("Previous match"),
            t!("Previous match (Shift+Enter)"),
            FindCommand::Previous,
        );
        let next = step(
            "next",
            IconName::ChevronDown,
            t!("Next match"),
            t!("Next match (Enter)"),
            FindCommand::Next,
        );
        let close = tool_button(
            format!("{prefix}-find-close"),
            IconName::X,
            t!("Close find"),
            t!("Close find bar (Esc)"),
        )
        .on_click(cx.listener(|this, _, window, cx| {
            this.close_find(window, cx);
        }));
        // It has its place before there is anything to say, so that the buttons stay where they are, and a screen
        // reader is told what changes in it.
        let status = div()
            .id(format!("{prefix}-find-status"))
            .role(Role::Status)
            .aria_label(text.clone())
            .when(!searching, |status| status.aria_live(Live::Polite))
            .test_support()
            .min_w(space(18.))
            .truncate()
            .text_color(t.muted_foreground)
            .tooltip({
                let text = text.clone();
                move |window, cx| tooltip(text.clone(), window, cx)
            })
            .child(rtl_line(text));
        Some(
            row_start()
                .id(format!("{prefix}-find"))
                .role(Role::Search)
                .aria_label(t!("Find in preview"))
                .test_support()
                .track_focus(&bar.focus)
                // A press beside the box leaves the keyboard where it is.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .flex_none()
                .gap(space(1.5))
                .ps(3.)
                .pe(1.5)
                .py(space(1.5))
                .border_b_1()
                .border_color(t.border)
                .text_size(theme::size::XS)
                .child(
                    div()
                        .flex_1()
                        .min_w(space(16.))
                        .when(self.place == Place::QuickLook, |input| input.max_w(space(80.)))
                        .child(Input::new(&bar.input).small().aria_label(t!("Find"))),
                )
                .child(status)
                .child(row_start().flex_none().child(previous).child(next).child(close)),
        )
    }
}

/// Whether a text that is selected is words to look for: some, on one line.
fn are_words(text: &str) -> bool {
    text.len() <= MOST_WORDS && !text.trim().is_empty() && !text.contains(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_words_on_one_line_are_looked_for_and_a_passage_is_not() {
        assert!(are_words("a word or two"));
        assert!(are_words(" المكتبة "));
        assert!(!are_words(""));
        assert!(!are_words(" \t"));
        assert!(!are_words("one line\nand another"));
        assert!(!are_words(&"long ".repeat(50)));
    }
}
