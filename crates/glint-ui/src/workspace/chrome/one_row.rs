//! The address and the toolbar in one low row, for whoever wants more room for the files (Settings → Layout). With the tabs
//! in the title bar that is the row under them, and else the title bar itself. Where the window is too narrow for both, the
//! rows are as low and the toolbar is in its own place ([`beside`]).

use super::{bar_start_width, title_bar_ends};
use crate::components::address_bar::AddressRow;
use crate::components::command_bar::beside;
use crate::kit::prelude::*;
use crate::state;
use crate::theme::{self, Region, region};
use crate::workspace::{BAR_START_LEAST, Workspace};
use glint_model::style::{BarShape, SidebarAt};
use std::cell::Cell;
use std::rc::Rc;

/// What the workspace keeps of it from one frame for the next.
#[derive(Default)]
pub(in crate::workspace) struct OneRow {
    /// Whether the toolbar was beside the address, once somebody wants it there.
    was: Option<bool>,
    /// What of the title bar goes to the toolbar at least and to the bar's end, in pixels, while both are in it with the
    /// address.
    taken: f32,
    /// How wide the bar's end was drawn: Update and the switch for light and dark come and go.
    end: Rc<Cell<Pixels>>,
}

impl Workspace {
    /// Whether the rows with the address and the tabs are low. The window that answers a dialog has no toolbar, and its own
    /// height.
    pub(super) fn is_low(&self, cx: &App) -> bool {
        self.dialog.is_none() && state::settings(cx).title_bar.one_row
    }

    /// Works out where the toolbar is in this frame, and what of its row the address has.
    pub(super) fn place_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_low = self.is_low(cx);
        let wanted = is_low && !state::settings(cx).hides.toolbar;
        let mut taken = 0.;
        let room = wanted.then(|| {
            let need = self.command_bar.update(cx, |bar, cx| bar.need_beside(window, cx));
            let (wide, rem) = (f32::from(window.viewport_size().width), f32::from(theme::rem_size(cx)));
            // How wide the row is, and how wide it is at the most: the start of the title bar gives way to both.
            let (row, most) = if self.has_tabs_in_title(cx) {
                let row = wide - f32::from(self.beside_rows(cx)) * 2.;
                (row, row)
            } else {
                let end = f32::from(self.one_row.end.get());
                taken = need.least + end;
                let (left, right) = title_bar_ends(window);
                let bar = wide - left - right - end;
                (bar - self.start_width(taken, window, cx), bar - BAR_START_LEAST)
            };
            beside::fits(most, need, rem, self.one_row.was).then(|| beside::place(row, need, rem))
        });
        self.one_row.was = room.map(|room| room.is_some());
        let room = room.flatten().map(px);
        self.one_row.taken = if room.is_some() { taken } else { 0. };
        beside::set(room, cx);
        self.address.update(cx, |address, cx| {
            address.stand_in(AddressRow { is_low, beside: room }, cx);
        });
    }

    /// How wide the title bar's start is, over the rail, in this frame.
    pub(super) fn bar_start_wide(&self, window: &Window, cx: &App) -> f32 {
        self.start_width(self.one_row.taken, window, cx)
    }

    /// How wide it is where `taken` of the bar goes to others than the address.
    fn start_width(&self, taken: f32, window: &Window, cx: &App) -> f32 {
        // The address begins where the sheet does. With the rail at the other side that is where the window does.
        let at_start = state::settings(cx).style.sidebar == SidebarAt::Start;
        let rail = if at_start { self.rail_room() } else { px(0.) };
        bar_start_width(
            f32::from(window.viewport_size().width) - taken,
            f32::from(rail),
            f32::from(theme::rem_size(cx)),
            crate::i18n::is_rtl(),
            title_bar_ends(window),
        )
    }

    /// Notes how wide the bar's end is, which the row goes without.
    pub(super) fn end_probe(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (end, id) = (self.one_row.end.clone(), cx.entity_id());
        canvas(
            move |bounds, window, _| {
                let wide = bounds.size.width;
                if (end.replace(wide) - wide).abs() > px(0.5) {
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The toolbar in its place beside the address, while it is there. One that has no ground of its own has the colors of
    /// what it stands on.
    pub(super) fn bar_beside(&self, cx: &App) -> Option<AnyElement> {
        let room = beside::room(cx)?;
        let style = &state::settings(cx).style;
        let on = match Region::of_bar(style, cx) {
            Region::Bar => Region::Bar,
            own if style.bar.shape == BarShape::Floating => own,
            _ => Region::now(),
        };
        let bar = region::on(on, || {
            div()
                .id("bar-beside-address")
                .test_support()
                .flex_none()
                .w(room)
                .h_full()
                .text_color(theme::tokens(cx).foreground)
                .child(self.command_bar.clone())
        });
        Some(bar.into_any_element())
    }
}
