//! The chip of the kinds that have none of their own ("+3", or "8 kinds" in a pane with room for no other), and the menu
//! it opens: each with its color, how many there are and what they weigh. With it the head has words for every part of
//! the line under it, however narrow the pane. The labels and the tags that have no chip have one like it.

use super::PaneHead;
use super::band::{Pointed, tone};
use super::draw::{Fit, kind_words, rest_words};
use super::head::{Head, LabelChip};
use crate::components::menus::{Dropdown, Entry, MenuViewEvent, Node, Opens, Run};
use crate::components::status_bar::summary::{Category, chip_active};
use crate::explorer::TabId;
use crate::kit::prelude::*;
use crate::kit::{label_and_value, ltr_unit};
use crate::{i18n, t, theme};
use glint_model::format::format_size;
use gpui_kit::Rgba;
use std::cell::Cell;
use std::rc::Rc;

/// The chip's menu.
#[derive(Default)]
pub(super) struct Rest {
    menu: Dropdown,
}

impl Rest {
    /// How far down the line under the chips answers the pointer: the menu opens below that too, as the line's colors
    /// are what its rows explain.
    pub(super) fn line(&self) -> &Rc<Cell<Pixels>> {
        &self.menu.below
    }

    /// Closes the menu without choosing anything.
    pub(super) fn close(&mut self) {
        self.menu.close();
    }

    /// The menu, in a layer over the window.
    pub(super) fn layer(&self) -> Option<impl IntoElement + use<>> {
        self.menu.layer()
    }

    /// The menu on screen, for tests.
    #[cfg(test)]
    pub(super) fn menu(&self) -> Option<&crate::components::menus::OpenMenu> {
        self.menu.menu()
    }
}

/// What a row of a menu chooses: the filter that shows only its kind, or what has its label or its tag, in this tab.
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

/// A row for each of these `labels` and tags, the one that is shown alone checked.
fn label_rows(tab: TabId, labels: &[LabelChip], filter: &str) -> Vec<Node> {
    let row = |label: &LabelChip| {
        let query = label.query();
        let is_lit = filter.trim() == query;
        let mut row = Entry::new(label.said(), IconName::Check, Run::pick(OnlyKind { tab, query }))
            .toned(u32::from(Rgba::from(label.color)) >> 8)
            .checked(is_lit);
        row.icon = None;
        row.node()
    };
    labels.iter().map(row).collect()
}

impl PaneHead {
    /// The chip for the labels and the tags with none of their own, where there are any: a tag and how many they are. It is
    /// lit while one of them is shown alone.
    pub(super) fn more_labels_chip(
        &self,
        head: &Head,
        fit: Fit,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let labels = head.labels.get(fit.labels..).filter(|_| fit.more_labels)?;
        let lit = labels.iter().any(|label| head.filter.trim() == label.query());
        let names: Vec<&str> = labels.iter().map(|label| label.name.as_str()).collect();
        let (names, from) = (SharedString::from(i18n::list(&names)), fit.labels);
        let words = rest_words(1, labels.len());
        let (still, over) = if lit {
            (t.selected, t.selected_hover)
        } else {
            (t.accent.opacity(0.6), t.pressed)
        };
        let button = Button::new("pane-head-more-labels")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(still)
                    .foreground(if lit { t.foreground } else { t.muted_foreground })
                    .hover(over)
                    .active(over),
            )
            .compact()
            .rounded(theme::size::RADIUS_PILL)
            .border_1()
            .border_color(t.stroke)
            .tooltip(names.clone())
            .accessibility_label(label_and_value(&t!("Labels and tags"), &names))
            .on_click(cx.listener(move |this, _, window, cx| this.open_labels(from, window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .px(space(1.))
                    .text_size(theme::size::XS)
                    .child(icon(IconName::Tags).size_3().flex_none())
                    .child(words),
            );
        let place = div().relative().flex_none();
        Some(
            place
                .child(button)
                .child(self.more_labels.menu.place())
                .into_any_element(),
        )
    }

    /// Shows the labels and tags from `from` on in a menu under their chip, taking the keyboard.
    fn open_labels(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref() else { return };
        let nodes = label_rows(head.tab, head.labels.get(from..).unwrap_or_default(), &head.filter);
        let label = t!("Labels and tags");
        let menu = &mut self.more_labels.menu;
        menu.open(nodes, label, Opens::DownToStart, window, cx, Self::on_labels_menu);
    }

    fn on_labels_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.more_labels.menu.heard(event, window, cx);
        if let Some(only) = run.as_ref().and_then(Run::picked::<OnlyKind>) {
            self.toggle(only.tab, &only.query, cx);
        }
        cx.notify();
    }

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
            .rounded(theme::size::RADIUS_PILL)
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
        Some(
            div()
                .id("pane-head-rest-place")
                .relative()
                .flex_none()
                .on_hover(cx.listener(|this, over: &bool, _, cx| this.point(Pointed::Rest, *over, cx)))
                .child(button)
                .child(self.rest.menu.place())
                .into_any_element(),
        )
    }

    /// Shows the kinds from `from` on in a menu under their chip, taking the keyboard.
    fn open_rest(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref() else { return };
        let nodes = rows(head.tab, head.kinds.get(from..).unwrap_or_default(), &head.filter);
        let label = t!("What's in this folder");
        // The chip is near the end of its line: the menu hangs from its end edge, toward the start.
        self.rest
            .menu
            .open(nodes, label, Opens::DownToStart, window, cx, Self::on_rest_menu);
    }

    fn on_rest_menu(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.rest.menu.heard(event, window, cx);
        if let Some(only) = run.as_ref().and_then(Run::picked::<OnlyKind>) {
            self.toggle(only.tab, &only.query, cx);
        }
        cx.notify();
    }
}
