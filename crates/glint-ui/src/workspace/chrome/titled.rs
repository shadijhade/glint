//! A window that has its tabs in the title bar, as those of Windows 11 have them. Under it the address has a row of its own
//! from one side of the window to the other, and so has the toolbar where it is at the top and doesn't float. The tab that is
//! shown is a part of these rows. Everything else is under them.

use super::layout::FLAT_BAR_HEIGHT;
use crate::components::command_bar::beside::bar_at;
use crate::components::pane_head;
use crate::components::tab_strip::{self, TabStrip};
use crate::kit::joined::rows_fill;
use crate::kit::parts::{Part, probe};
use crate::kit::prelude::*;
use crate::state;
use crate::theme::{self, Region, region};
use crate::workspace::{TITLE_BAR_HEIGHT, Workspace};
use glint_model::style::{BarAt, SheetShape, TabsAt};

/// The room over the tabs, which moves the window.
const OVER_TABS: Pixels = px(10.);
/// The same where the rows are low.
const OVER_LOW_TABS: Pixels = px(4.);
/// The room after them that no tab takes, however many there are: it moves the window too (#24).
const AFTER_TABS: Pixels = px(64.);
/// The room over and under the address in its row, the lines round the rows among it.
const ROUND_ADDRESS: Pixels = px(12.);
/// The same in a low row, and round the toolbar beside it.
const ROUND_LOW: Pixels = px(8.);
/// The least height of a low title bar without tabs, which has the window's buttons in it.
const LOW_TITLE: Pixels = px(40.);

/// The room before the address in its row, and after what is at the row's end.
const AT_ENDS: Rems = rems(0.5);

impl Workspace {
    /// Whether this window has its tabs in the title bar. One that answers a dialog has none.
    pub(super) fn has_tabs_in_title(&self, cx: &App) -> bool {
        self.dialog.is_none() && state::settings(cx).style.tabs == TabsAt::Title
    }

    /// Whether the rows under the title bar are a part of the window, which the tab that is shown goes on into. In one of
    /// glass the address stands on the window itself.
    pub(super) fn has_rows(&self, cx: &App) -> bool {
        self.has_tabs_in_title(cx) && state::settings(cx).style.tabs_are_joined()
    }

    /// How high the title bar is.
    pub(super) fn title_high(&self, cx: &App) -> Pixels {
        if self.has_tabs_in_title(cx) {
            tab_strip::row_height(cx) + if self.is_low(cx) { OVER_LOW_TABS } else { OVER_TABS }
        } else if self.is_low(cx) {
            (space(8.).to_pixels(theme::rem_size(cx)) + ROUND_LOW).max(LOW_TITLE)
        } else {
            TITLE_BAR_HEIGHT
        }
    }

    /// How high the rows under it are, without what is between them and the rest where they are a card.
    fn rows_high(&self, cx: &App) -> Pixels {
        let (field, round) = if self.is_low(cx) {
            (space(7.5), ROUND_LOW)
        } else {
            (space(8.5), ROUND_ADDRESS)
        };
        let address = field.to_pixels(theme::rem_size(cx)) + round;
        if bar_at(cx) == Some(BarAt::Rows) {
            address + FLAT_BAR_HEIGHT
        } else {
            address
        }
    }

    /// The room at each side of what is in the rows.
    pub(super) fn beside_rows(&self, cx: &App) -> Pixels {
        AT_ENDS.to_pixels(theme::rem_size(cx)) + self.under_rows(cx)
    }

    /// The room between the rows and what is under them.
    fn under_rows(&self, cx: &App) -> Pixels {
        match self.sheet(cx).shape {
            SheetShape::Card | SheetShape::Islands if self.has_rows(cx) => theme::card_gap(cx),
            _ => px(0.),
        }
    }

    /// Whether the rows have a line at their foot right over what is under them.
    pub(super) fn has_line_over_body(&self, cx: &App) -> bool {
        self.has_rows(cx) && self.under_rows(cx) == px(0.)
    }

    /// How much of the window is over the sidebar and the files.
    pub(super) fn over_body(&self, cx: &App) -> Pixels {
        let rows = if self.has_tabs_in_title(cx) {
            self.rows_high(cx) + self.under_rows(cx)
        } else {
            px(0.)
        };
        self.title_high(cx) + rows
    }

    /// Keeps the notices that are at the top of the window clear of all that it has over its files.
    pub(in crate::workspace) fn keep_notices_clear(&self, cx: &mut App) {
        let rows = self.over_body(cx) - TITLE_BAR_HEIGHT;
        theme::set_rows_over_notices(cx, rows.max(px(0.)));
    }

    /// The tabs in the title bar, at the foot of it where the one that is shown goes on into the row under it.
    pub(super) fn tabs_in_title(&self, cx: &App) -> impl IntoElement + use<> {
        let joined = self.has_rows(cx);
        let tabs = TabStrip::takes_panes(&self.tabs, div().id("tabs-in-title"))
            .test_support()
            .relative()
            .flex_1()
            .min_w_0()
            .when(joined, Styled::self_end)
            .text_color(theme::tokens(cx).foreground)
            .child(probe(Part::Tabs))
            .child(self.tabs.clone());
        row_start()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(tabs)
            .child(div().flex_none().w(AFTER_TABS))
    }

    /// The rows under the title bar: the address, and the toolbar where it is one of them.
    pub(super) fn rows_under_title(&self, cx: &App) -> Option<AnyElement> {
        if !self.has_tabs_in_title(cx) {
            return None;
        }
        let settings = state::settings(cx);
        let (style, at) = (&settings.style, bar_at(cx));
        let bar = (at == Some(BarAt::Rows)).then(|| {
            region::on(Region::of_bar(style, cx), || {
                div()
                    .id("bar-under-address")
                    .test_support()
                    .flex_none()
                    .w_full()
                    .h(FLAT_BAR_HEIGHT)
                    .text_color(theme::tokens(cx).foreground)
                    .child(self.command_bar.clone())
            })
        });
        let (sheet, gap) = (self.sheet(cx), self.under_rows(cx));
        let rows = region::on(pane_head::rows_region(style, at, cx), || {
            let address = row_start()
                .flex_1()
                .min_h_0()
                .w_full()
                .px(AT_ENDS)
                .child(self.address.clone())
                .children(self.bar_beside(cx));
            let rows = col()
                .id("rows-under-title")
                .test_support()
                .window_control_area(WindowControlArea::Drag)
                .size_full()
                .text_color(theme::tokens(cx).foreground)
                .child(address)
                .children(bar);
            match self.tabs.read(cx).joined(cx) {
                Some(tabs) => {
                    let fill = rows_fill(pane_head::has_strip(style, at), cx);
                    sheet.rows(rows, fill, tabs, cx).into_any_element()
                }
                None => rows.into_any_element(),
            }
        });
        let place = div().flex_none().w_full().h(self.rows_high(cx) + gap);
        Some(place.px(gap).pb(gap).child(rows).into_any_element())
    }
}
