//! The back, forward and up buttons, the history list, and refresh.

use super::{
    AddressBar, App, Button, Context, Entity, Explorer, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Place, SharedString, StatefulInteractiveElement, Styled, Window, div, flyout, t,
};
use crate::components::cursor::asks_for_menu;

impl AddressBar {
    pub(super) fn go_back(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.go_back(cx).detach());
    }

    pub(super) fn go_forward(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.go_forward(cx).detach());
    }

    /// What Back's (or Forward's) button says: where it goes.
    pub(super) fn history_tip(&self, place: Option<&Place>, back: bool, cx: &App) -> SharedString {
        let Some(place) = place else {
            return if back {
                t!("Back (Alt+Left)")
            } else {
                t!("Forward (Alt+Right)")
            };
        };
        // The folder by the name its tab would have ("Local Disk (C:)", "Documents", "This PC").
        let name = || self.explorer.read(cx).tab_name(&place.location);
        match (&place.query, back) {
            // No words: the flat view of the folder.
            (Some(query), true) if query.is_empty() => t!("Back to every file in {place} (Alt+Left)", place = name()),
            (Some(query), false) if query.is_empty() => {
                t!("Forward to every file in {place} (Alt+Right)", place = name())
            }
            (Some(query), true) => t!("Back to the results for “{query}” (Alt+Left)", query = query),
            (Some(query), false) => t!("Forward to the results for “{query}” (Alt+Right)", query = query),
            (None, true) => t!("Back to {place} (Alt+Left)", place = name()),
            (None, false) => t!("Forward to {place} (Alt+Right)", place = name()),
        }
    }

    /// Right-click on Back (or Forward), or the menu key: the places it can go to, nearest first; choosing one goes straight
    /// there.
    pub(super) fn open_history(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.history_items(back, cx);
        if items.is_empty() {
            return;
        }
        self.open_flyout(flyout::At::History(back), flyout::Items::Given(items), None, window, cx);
    }

    /// Back's (or Forward's) button with what hangs on it: the folder it goes to read ahead while the pointer is on
    /// it, and its menu of places when that is open.
    pub(super) fn history_button(
        &mut self,
        button: Button,
        back: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let explorer = self.explorer.clone();
        div()
            .id(if back {
                "address-back-place"
            } else {
                "address-forward-place"
            })
            .relative()
            .flex_none()
            .on_hover(move |hovered, _, cx| {
                if *hovered {
                    Self::read_ahead_history(&explorer, back, cx);
                }
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                // The open menu is in here too.
                if asks_for_menu(&event.keystroke) && this.flyout.is_none() {
                    this.open_history(back, window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(button)
            .children(self.flyout_menu(flyout::At::History(back), cx))
    }

    /// The pointer is on Back (or Forward): the folder it goes to is read ahead, so the click shows it at once.
    fn read_ahead_history(explorer: &Entity<Explorer>, back: bool, cx: &mut App) {
        explorer.update(cx, |explorer, cx| {
            let Some(tab) = explorer.active_tab() else {
                return;
            };
            let next = if back { tab.back.last() } else { tab.forward.first() };
            let location = next
                .map(|visit| visit.location.clone())
                .filter(|location| !location.same(&tab.location));
            if let Some(location) = location {
                explorer.prefetch_folder(location.os_text(), cx);
            }
        });
    }

    pub(super) fn go_up(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
    }
}
