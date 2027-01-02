//! What a pane's head has while there are several panes: the arrow that goes up in the pane, the buttons that give it the
//! whole room and close it, and a line to carry it by where it has no head of its own.

use super::{PaneHead, SHORT_WINDOW};
use crate::actions::{Up, ZoomPane};
use crate::components::keyed::keyed;
use crate::components::shown::{Shown, shown_in};
use crate::components::tab_strip::{glyph_of, name_of};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::mosaic::{Rect, Room};

/// A room to ask in how much of it a pane has.
const WHOLE: f32 = 1000.;

impl PaneHead {
    /// Whether the pane is too low for a head of two lines: in a low window, or as one of several over each other.
    pub(super) fn is_low(&self, window: &Window, cx: &App) -> bool {
        let explorer = self.explorer.read(cx);
        // The places are to the pixel, so the room has enough of them to tell the parts of it.
        let whole = Room {
            rect: Rect::new(0., 0., WHOLE, WHOLE),
            gap: 0.,
            least: 0.,
            rtl: false,
        };
        let mosaic = explorer.mosaic();
        let part = if mosaic.zoomed() == Some(self.pane) {
            1.
        } else {
            mosaic.laid(&whole).rect_of(self.pane).map_or(1., |rect| rect.h / WHOLE)
        };
        window.viewport_size().height * part < SHORT_WINDOW
    }

    /// The name that the head's buttons go by to know that the pointer is on it.
    pub(super) fn group(&self) -> SharedString {
        SharedString::from(format!("pane-head-{}", self.pane))
    }

    /// `name`, the words of the head: while there are several panes, a double-click on them gives the pane the whole room or
    /// puts it back.
    pub(super) fn zooms(&self, name: Div, cx: &mut Context<Self>) -> AnyElement {
        if !self.explorer.read(cx).is_split() {
            return name.into_any_element();
        }
        let pane = self.pane;
        let id = ("pane-head-name", pane);
        // It gives way to the buttons in a narrow pane.
        name.id(id)
            .test_support()
            .flex_shrink(1.)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if window.clicks_on(id, event.click_count()) == 2 {
                    this.explorer.update(cx, |explorer, cx| explorer.zoom_pane(pane, cx));
                }
            }))
            .into_any_element()
    }

    /// While there are several panes, the arrow at the head's start. It goes up in this pane, which takes the keyboard; the
    /// one in the title bar goes up in the pane that has it.
    pub(super) fn up_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane;
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(pane).filter(|_| explorer.is_split())?;
        // Up from a search's results is the place that was searched.
        let at_the_top = tab.find.is_none() && tab.location.is_this_pc();
        let words = keyed("Up ({0})", &[&Up]);
        let button = Button::new(("pane-up", pane))
            .ghost()
            .xsmall()
            .icon(IconName::ArrowUp)
            .disabled(at_the_top)
            .accessibility_label(words.clone())
            .tooltip(words)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.explorer.update(cx, |explorer, cx| {
                    explorer.focus_pane(pane, cx);
                    explorer.go_up(cx).detach();
                });
            }));
        Some(div().flex_none().child(button).into_any_element())
    }

    /// While there are several panes, the buttons at the head's end: always there on the pane with the keyboard, and on
    /// another while the pointer is on its head, or Tab has come to one of them. In a `narrow` pane the name has the room of
    /// the ones that aren't always there, and they come over its end.
    pub(super) fn tile_buttons(&self, narrow: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pane = self.pane;
        let (active, zoomed) = {
            let explorer = self.explorer.read(cx);
            if !explorer.is_split() {
                return None;
            }
            (explorer.active_pane() == pane, explorer.mosaic().zoomed() == Some(pane))
        };
        let (picture, words, tip) = if zoomed {
            (
                IconName::Minimize2,
                t!("Show all the panes"),
                keyed("Show all the panes ({0})", &[&ZoomPane]),
            )
        } else {
            (
                IconName::Maximize2,
                t!("Zoom this pane"),
                keyed("Zoom this pane ({0})", &[&ZoomPane]),
            )
        };
        let zoom = Button::new(("pane-zoom", pane))
            .ghost()
            .xsmall()
            .icon(picture)
            .accessibility_label(words)
            .tooltip(tip)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.explorer.update(cx, |explorer, cx| explorer.zoom_pane(pane, cx));
            }));
        let close = Button::new(("pane-close", pane))
            .ghost()
            .xsmall()
            .icon(IconName::X)
            .accessibility_label(t!("Close this pane"))
            .tooltip(t!("Close this pane"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.explorer.update(cx, |explorer, cx| explorer.close_pane(pane, cx));
            }));
        let buttons = row_start()
            .id(("pane-tile-buttons", pane))
            .flex_none()
            .gap(space(0.5))
            .opacity(if active { 1. } else { 0. })
            .group_hover(self.group(), |buttons| buttons.opacity(1.))
            .focus_within(|buttons| buttons.opacity(1.))
            .when(narrow && !active, |buttons| {
                let over = theme::tokens(cx).popover;
                let buttons = buttons.absolute().rounded(theme::size::RADIUS).bg(over);
                if crate::i18n::is_rtl() {
                    buttons.left_0()
                } else {
                    buttons.right_0()
                }
            })
            .child(zoom)
            .child(close);
        Some(buttons.into_any_element())
    }

    /// The line over a pane that has no head of its own, while there are several: This PC, a search's results, the map.
    /// None for the only pane.
    pub(super) fn line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let buttons = self.tile_buttons(false, cx)?;
        let up = self.up_button(cx);
        let t = theme::tokens(cx);
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane);
        let active = explorer.active_pane() == self.pane;
        let (name, place) = (name_of(explorer, tab), tab.map(|tab| &tab.location));
        let signs = self.head.as_ref().map(|head| Self::signs(head, t, cx));
        let has_menu = matches!(
            shown_in(self.pane, cx),
            Some(Shown::List | Shown::Grid | Shown::Columns | Shown::DiskUsage)
        );
        let line = row_start()
            .id(("pane-line", self.pane))
            .group(self.group())
            .role(Role::Group)
            .aria_label(name.clone())
            .test_support()
            .w_full()
            .h(space(9.))
            // As far in as in a head: the arrow stays under a pointer that goes up with it as far as This PC.
            .px(space(3.))
            .gap(space(2.))
            .text_size(theme::size::SM)
            .text_color(if active { t.foreground } else { t.muted_foreground })
            .children(up)
            .child(glyph_of(explorer, tab).picture(place, theme::rem_size(cx) * 1.125, active, cx))
            .child(
                self.zooms(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(isolate(name)),
                    cx,
                ),
            )
            .children(signs.into_iter().flatten())
            .child(buttons);
        let line = if has_menu { Self::with_menu(line, cx) } else { line };
        Some(line.into_any_element())
    }
}
