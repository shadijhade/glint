//! The chip of the kinds that have none of their own ("+3", or "8 kinds" in a pane with room for no other), and the menu
//! it opens: each with its color, how many there are and what they weigh. With it the head has words for every part of
//! the line under it, however narrow the pane.

use super::PaneHead;
use super::band::{Pointed, tone};
use super::draw::{Fit, kind_words, rest_words};
use super::head::Head;
use crate::components::menus::{Entry, MenuViewEvent, Node, OpenMenu, Opens, Run};
use crate::components::status_bar::summary::{Category, chip_active};
use crate::explorer::TabId;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, ltr_unit};
use crate::{i18n, t, theme};
use glint_model::format::format_size;
use gpui_kit::Rgba;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// A press that closed the menu is the press of the chip that opened it if it comes this soon after.
const SAME_PRESS: Duration = Duration::from_millis(300);

/// The chip's menu.
#[derive(Default)]
pub(super) struct Rest {
    menu: Option<OpenMenu>,
    /// Where the chip was painted, for the menu to open under it.
    chip: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// How far down the line under the chips answers the pointer: the menu opens below that too, as the line's colors
    /// are what its rows explain.
    pub(super) line: Rc<Cell<Pixels>>,
    /// When a press on the chip closed its menu.
    dismissed: Option<Instant>,
}

impl Rest {
    /// Closes the menu without choosing anything.
    pub(super) fn close(&mut self) {
        self.menu = None;
        self.dismissed = None;
    }

    /// The menu, in a layer over the window.
    pub(super) fn layer(&self) -> Option<impl IntoElement + use<>> {
        self.menu.as_ref().map(OpenMenu::layer)
    }

    /// The menu on screen, for tests.
    #[cfg(test)]
    pub(super) fn menu(&self) -> Option<&OpenMenu> {
        self.menu.as_ref()
    }
}

/// What a row of the menu chooses: the filter that shows only its kind, in this tab.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OnlyKind {
    tab: TabId,
    query: String,
}

/// A row for each of `kinds`, the one that is shown alone checked.
fn rows(tab: TabId, kinds: &[Category], filter: &str) -> Vec<Node> {
    kinds
        .iter()
        .map(|kind| {
            let only = OnlyKind {
                tab,
                query: kind.query.clone(),
            };
            let mut row = Entry::new(kind_words(kind), IconName::Check, Run::pick(only))
                .toned(u32::from(Rgba::from(tone(kind))) >> 8)
                .checked(chip_active(kind, filter))
                .disabled(kind.query.is_empty());
            row.icon = None;
            row.hint = (kind.bytes > 0).then(|| ltr_unit(format_size(kind.bytes)));
            row.node()
        })
        .collect()
}

impl PaneHead {
    /// The chip that counts the kinds with none of their own; none when there are none. It is lit, with the kind's
    /// color, while one of them is shown alone.
    pub(super) fn rest_chip(
        &self,
        head: &Head,
        fit: Fit,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let kinds = head.kinds.get(fit.kinds..).filter(|_| fit.rest)?;
        let lit = kinds.iter().find(|kind| chip_active(kind, &head.filter)).map(tone);
        let pointed = match self.pointed {
            Some(Pointed::Rest) => true,
            Some(Pointed::Part(name)) => kinds.iter().any(|kind| kind.group.name == name),
            Some(Pointed::Chip(_)) | None => false,
        };
        let names: Vec<SharedString> = kinds.iter().map(|kind| t!(kind.group.name)).collect();
        let names: SharedString = i18n::list(&names).into();
        let words = rest_words(fit.kinds, kinds.len());
        let (still, over) = match lit {
            Some(color) => (color.opacity(0.2), color.opacity(0.28)),
            None => (t.accent.opacity(0.6), t.pressed),
        };
        let from = fit.kinds;
        let button = Button::new("pane-head-rest")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if pointed { over } else { still })
                    .foreground(if pointed || lit.is_some() {
                        t.foreground
                    } else {
                        t.muted_foreground
                    })
                    .hover(over)
                    .active(over),
            )
            .compact()
            .rounded(px(999.))
            .border_1()
            .border_color(lit.map_or(t.stroke, |color| color.opacity(0.55)))
            .tooltip(names.clone())
            .accessibility_label(label_and_value(&words, &names))
            .on_click(cx.listener(move |this, _, window, cx| this.open_rest(from, window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .px(space(1.))
                    .text_size(theme::size::XS)
                    .children(lit.map(|color| div().size(px(8.)).flex_none().rounded_full().bg(color)))
                    .child(words),
            );
        let chip = self.rest.chip.clone();
        Some(
            div()
                .id("pane-head-rest-place")
                .relative()
                .flex_none()
                .on_hover(cx.listener(|this, over: &bool, _, cx| this.point(Pointed::Rest, *over, cx)))
                .child(button)
                .child(
                    canvas(move |bounds, _, _| chip.set(Some(bounds)), |_, (), _, _| {})
                        .absolute()
                        .inset_0(),
                )
                .into_any_element(),
        )
    }

    /// Shows the kinds from `from` on in a menu under their chip, taking the keyboard.
    fn open_rest(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        // The press that closed this menu is this click's own: it closes the menu, not opens it again.
        let pressed = cx.background_executor().now();
        if self
            .rest
            .dismissed
            .take()
            .is_some_and(|at| pressed.saturating_duration_since(at) < SAME_PRESS)
        {
            return;
        }
        let Some(head) = self.head.as_ref() else { return };
        let nodes = rows(head.tab, head.kinds.get(from..).unwrap_or_default(), &head.filter);
        // The chip is near the end of its line: the menu hangs from its end edge, toward the start.
        let at = self.rest.chip.get().map_or_else(
            || window.mouse_position(),
            |chip| {
                let end = if i18n::is_rtl() { chip.left() } else { chip.right() };
                point(end, (chip.bottom() + px(4.)).max(self.rest.line.get()))
            },
        );
        let label = t!("What's in this folder");
        let menu = OpenMenu::open(nodes, label, at, Opens::DownToStart, window, cx, Self::on_rest_menu);
        self.rest.menu = Some(menu);
        cx.notify();
    }

    fn on_rest_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.rest.menu = None;
        cx.notify();
        match event {
            MenuViewEvent::Chose(run) => {
                if let Some(only) = run.picked::<OnlyKind>() {
                    self.toggle(only.tab, &only.query, cx);
                }
            }
            MenuViewEvent::Dismissed => {
                // A press on the chip closed the menu: that chip's click is the same press.
                let on_chip = self
                    .rest
                    .chip
                    .get()
                    .is_some_and(|chip| chip.contains(&window.mouse_position()));
                self.rest.dismissed = on_chip.then(|| cx.background_executor().now());
            }
        }
    }
}
