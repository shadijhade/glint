//! What the window has of its own while it answers another program's Open, Save As or folder dialog
//! (`platform::file_dialog`): the strip in the dock's place, the program and its dialog's title where every other window
//! has Glint's mark, the name box that has the keyboard first, and the key of the dialog's main button. Its start, its
//! end and its place on the screen are the start-up's (`startup::dialog`).

use super::Workspace;
use crate::components::answer_bar::{AnswerBar, AnswerBarEvent, Asking};
use crate::components::menus;
use crate::kit::prelude::*;
use crate::platform::file_dialog;

/// The section of Settings that the strip's menu opens.
pub(crate) const SETTINGS: &str = "file-dialogs";

/// The window's parts for the dialog it answers.
pub(super) struct ForDialog {
    /// The strip at the foot of the sheet.
    pub(super) strip: Entity<AnswerBar>,
    /// The program and its dialog's title, at the start of the bar.
    pub(super) asking: Entity<Asking>,
    _subscriptions: Vec<Subscription>,
}

impl ForDialog {
    /// The parts for the dialog that this window answers. `None` in every other window.
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Option<Self> {
        let asked = file_dialog::asked(cx)?.clone();
        let asking = cx.new(|cx| Asking::new(&asked, window, cx));
        let strip = cx.new(|cx| AnswerBar::new(asked, window, cx));
        let subscriptions = vec![
            cx.subscribe_in(&strip, window, Workspace::on_answer_bar_event),
            Self::take_the_buttons_key(&strip, window, cx),
        ];
        Some(Self {
            strip,
            asking,
            _subscriptions: subscriptions,
        })
    }

    /// Alt with the underlined letter of the dialog's main button presses it, as in Windows' dialog: "&Save" is Alt+S. The
    /// letter is the program's, in its language, so it can be one that a key of Glint's has too: in this window the
    /// button comes first, before any binding.
    fn take_the_buttons_key(strip: &Entity<AnswerBar>, window: &Window, cx: &mut Context<Workspace>) -> Subscription {
        let (strip, this_window) = (strip.downgrade(), window.window_handle());
        cx.intercept_keystrokes(move |event, window, cx| {
            // A question or a menu over the window has the keys.
            if window.window_handle() != this_window || window.has_active_dialog(cx) || menus::showing(cx) {
                return;
            }
            let Some(strip) = strip.upgrade() else {
                return;
            };
            if strip.update(cx, |strip, cx| strip.takes_key(&event.keystroke, window, cx)) {
                cx.stop_propagation();
            }
        })
    }
}

impl Workspace {
    /// The strip, while this window answers a dialog. How the dialog ends is heard from it.
    pub(crate) fn answer_bar(&self) -> Option<Entity<AnswerBar>> {
        self.dialog.as_ref().map(|dialog| dialog.strip.clone())
    }

    /// What the strip asks of the window. How the dialog ends is for the start-up, which closes the window.
    fn on_answer_bar_event(
        &mut self,
        _: &Entity<AnswerBar>,
        event: &AnswerBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // Down from the name box: onto the first item, when none is selected.
            AnswerBarEvent::FocusFiles => {
                Self::explorer(cx, |e, cx| {
                    let first = e
                        .active_tab()
                        .filter(|tab| tab.selection.is_empty())
                        .and_then(|tab| tab.rows.get(0))
                        .map(|entry| entry.path.clone());
                    if let Some(first) = first {
                        e.select_only(Some(&first), cx);
                    }
                });
                self.focus_files(window, cx);
            }
            AnswerBarEvent::Settings => Self::open_settings_at(Some(SETTINGS), window, cx),
            AnswerBarEvent::Done(_) => {}
        }
    }

    /// The keyboard at the start: in the name box of a dialog, which takes a name at once, and else in the files, so the
    /// arrows work at once.
    pub(super) fn focus_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus_name(window, cx) {
            self.focus_files(window, cx);
        }
    }

    /// Gives the keyboard to the dialog's name box (Alt+N). False in a window that answers no dialog.
    pub(super) fn focus_name(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(strip) = self.answer_bar() else {
            return false;
        };
        strip.update(cx, |strip, cx| strip.focus_name(window, cx));
        true
    }

    /// Escape with nothing left to back out of: from the question whether to replace a file back to the name, and else
    /// nothing is chosen. False in a window that answers no dialog.
    pub(super) fn give_up_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(strip) = self.answer_bar() else {
            return false;
        };
        strip.update(cx, |strip, cx| strip.give_up(window, cx));
        true
    }

    /// Closes the dialog without an answer (Ctrl+W, as for a tab). False in a window that answers no dialog.
    pub(super) fn cancel_dialog(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(strip) = self.answer_bar() else {
            return false;
        };
        strip.update(cx, AnswerBar::cancel);
        true
    }
}

#[cfg(test)]
mod tests;
