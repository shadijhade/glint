//! The button that shows how the panes are laid out, at the start of the bar while there are several, and its menu: other
//! ways to lay them out, and what is done with all of them at once.

use super::AddressBar;
use crate::actions::{ArrangePanes, ZoomPane};
use crate::components::command_bar::{keyed, keys_of};
use crate::components::menus::{Entry, Node};
use crate::components::mosaic::miniature::as_icon;
use crate::components::sidebar;
use crate::components::tab_strip::menu;
use crate::explorer::{Explorer, TabId};
use crate::kit::prelude::*;
use crate::{i18n, t};
use glint_model::mosaic::Arrangement;

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panes {
    /// Lays all of them out this way.
    Arrange(Arrangement),
    /// Gives them the same room.
    Even,
    /// Gives the active one the whole room, or puts it back.
    Zoom,
    /// Keeps the group of this tab in the sidebar.
    Pin(TabId),
    /// Takes it off the sidebar.
    Unpin(TabId),
    /// Gives each of its folders a tab of its own.
    Ungroup(TabId),
}

/// What an arrangement is called.
fn name_of(how: Arrangement) -> SharedString {
    match how {
        Arrangement::Columns => t!("Side by side"),
        Arrangement::Rows => t!("One above the other"),
        Arrangement::Grid => t!("Grid"),
        Arrangement::MainAndStack => t!("One large, the others beside it"),
        Arrangement::Spiral => t!("Spiral"),
    }
}

/// The menu's rows for the panes on screen.
pub(super) fn rows(explorer: &Explorer) -> Vec<Node> {
    let mosaic = explorer.mosaic();
    let (count, now) = (mosaic.count(), mosaic.arrangement());
    let ways = Arrangement::for_count(count).into_iter().map(|how| {
        Entry::pick(name_of(how), IconName::LayoutGrid, Panes::Arrange(how))
            .arranged(how, count)
            .active(now == Some(how))
            .node()
    });
    let mut rows: Vec<Node> = ways.collect();
    rows.push(Node::Separator);
    if explorer.is_uneven() {
        rows.push(Entry::pick(t!("Even out the panes"), IconName::Columns2, Panes::Even).node());
    }
    let zoomed = mosaic.zoomed().is_some();
    let (words, picture) = if zoomed {
        (t!("Show all the panes"), IconName::Minimize2)
    } else {
        (t!("Zoom this pane"), IconName::Maximize2)
    };
    let mut zoom = Entry::pick(words, picture, Panes::Zoom);
    zoom.hint = keys_of(&ZoomPane).map(SharedString::from);
    rows.push(zoom.node());
    let lead = explorer.lead_of(explorer.active_tab_id());
    if let Some(group) = explorer.set_of(lead) {
        rows.push(Node::Separator);
        rows.push(if group.pin.is_some() {
            Entry::pick(t!("Unpin group"), IconName::PinOff, Panes::Unpin(lead)).node()
        } else {
            Entry::pick(t!("Pin group"), IconName::Pin, Panes::Pin(lead)).node()
        });
        rows.push(Entry::pick(t!("Ungroup"), IconName::Rows3, Panes::Ungroup(lead)).node());
    }
    rows
}

impl AddressBar {
    /// While there are several panes: how they are laid out, with the one the bar is about lit. A click opens the menu.
    pub(super) fn panes_button(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let across = crate::theme::rem_size(cx);
        let picture = {
            let explorer = self.explorer.read(cx);
            as_icon(explorer.mosaic(), Some(explorer.active_pane()), across, true, cx)
        };
        let measured = self.panes_at.clone();
        let label = keyed("Arrange the panes ({0})", &[&ArrangePanes]);
        div()
            .relative()
            .flex_none()
            .map(|place| {
                if i18n::is_rtl() {
                    place.mr(space(1.))
                } else {
                    place.ml(space(1.))
                }
            })
            .child(
                canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(
                Button::new("address-panes")
                    .ghost()
                    .xsmall()
                    .child(picture)
                    .accessibility_label(t!("Arrange the panes"))
                    .tooltip(label)
                    .on_click(cx.listener(|this, _, window, cx| this.open_panes_menu(window, cx))),
            )
    }

    /// Opens the menu under the button.
    fn open_panes_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let button = self.panes_at.get();
        let corner = if i18n::is_rtl() { button.right() } else { button.left() };
        let at = point(corner, button.bottom() + px(4.));
        let nodes = rows(self.explorer.read(cx));
        let before = window.focused(cx);
        let done = move |this: &mut Self, chose: Option<Panes>, window: &mut Window, cx: &mut Context<Self>| {
            this.panes_menu = None;
            if let Some(focus) = &before {
                window.focus(focus, cx);
            }
            if let Some(chose) = chose {
                this.run(chose, cx);
            }
            cx.notify();
        };
        self.panes_menu = menu::Popup::show(nodes, t!("Panes"), at, window, cx, done);
        cx.notify();
    }

    /// Does what a row of the menu says.
    fn run(&mut self, chose: Panes, cx: &mut Context<Self>) {
        if let Panes::Pin(lead) = chose {
            sidebar::groups::pin(lead, cx);
            return;
        }
        self.explorer.update(cx, |e, cx| match chose {
            Panes::Arrange(how) => e.arrange(how, cx),
            Panes::Even => e.even_out(cx),
            Panes::Zoom => e.zoom_pane(e.active_pane(), cx),
            Panes::Ungroup(lead) => e.split_up(lead, cx),
            Panes::Unpin(lead) => {
                if let Some(pin) = e.set_of(lead).and_then(|set| set.pin.clone()) {
                    e.unpin_set(&pin, cx);
                }
            }
            Panes::Pin(_) => {}
        });
    }
}
