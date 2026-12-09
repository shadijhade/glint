//! How a pane head is drawn: the name block, the chips, the band and the end block.

use super::head::{Head, LabelChip, label_query};
use super::lenses::Lens;
use super::{BAND_STRENGTH, CHIPS, PaneHead};
use crate::components::status_bar::summary::{Category, chip_active, chip_title};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::{format_count, plural};

impl PaneHead {
    /// A label's chip: its color is its dot's alone; lit (the box holds its filter) is the kit's own state.
    fn label_chip(i: usize, head: &Head, label: &LabelChip, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let query = label_query(&label.name);
        let lit = head.filter.trim() == query;
        let said = t!(
            "Label {name}: {n}",
            name = label.name.clone(),
            n = format_count(label.count)
        );
        let tab = head.tab;
        Button::new(("pane-head-label", i))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if lit { t.selected } else { t.accent.opacity(0.6) })
                    .foreground(if lit { t.foreground } else { t.muted_foreground })
                    .hover(if lit { t.selected_hover } else { t.pressed })
                    .active(if lit { t.selected_hover } else { t.pressed }),
            )
            .compact()
            .rounded(px(999.))
            .border_1()
            .border_color(t.stroke)
            .tooltip(said.clone())
            .accessibility_label(said)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(tab, &query, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .px(space(1.))
                    .text_size(theme::size::XS)
                    .child(div().size(px(8.)).flex_none().rounded_full().bg(label.color))
                    .child(isolate(label.name.clone()))
                    .child(div().opacity(0.7).child(format_count(label.count))),
            )
            .into_any_element()
    }

    fn chip(i: usize, head: &Head, kind: &Category, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let lit = chip_active(kind, &head.filter);
        let color = theme::hsl(
            glint_model::num::nearest_f32(kind.group.hue),
            glint_model::num::nearest_f32(kind.group.sat),
            54.,
        );
        let title = chip_title(kind);
        // Read out as what it is and how many: "Images: 2".
        let said = t!(
            "{name}: {count}",
            name = t!(kind.group.name),
            count = format_count(kind.count)
        );
        let (tab, query) = (head.tab, kind.query.clone());
        Button::new(("pane-head-chip", i))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if lit { color.opacity(0.2) } else { t.accent.opacity(0.6) })
                    .foreground(if lit { t.foreground } else { t.muted_foreground })
                    .hover(if lit { color.opacity(0.28) } else { t.pressed })
                    .active(if lit { color.opacity(0.28) } else { t.pressed }),
            )
            .compact()
            .rounded(px(999.))
            .border_1()
            .border_color(if lit { color.opacity(0.55) } else { t.stroke })
            .disabled(kind.query.is_empty())
            .tooltip(title)
            .accessibility_label(said)
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(tab, &query, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .px(space(1.))
                    .text_size(theme::size::XS)
                    .child(div().size(px(8.)).flex_none().rounded_full().bg(color))
                    .child(t!(kind.group.name))
                    .child(div().opacity(0.7).child(format_count(kind.count))),
            )
            .into_any_element()
    }
}

/// A chip's width, reckoned from its `letters` (name, count and the space between), a little over what it draws at.
fn chip_width(letters: usize, first: bool, rem: f32) -> f32 {
    (glint_model::num::nearest_f32(letters) * 0.42 + 3.2) * rem + if first { 0. } else { rem * 0.375 }
}

fn kind_letters(kind: &Category) -> usize {
    t!(kind.group.name).chars().count() + format_count(kind.count).chars().count() + 1
}

/// How many of the first chips fit `room` pixels. A chip's width is reckoned from its words, a little over what it
/// draws at, so one that is counted in is whole on screen (and the row hides any that still doesn't fit).
pub(super) fn fitting(kinds: &[Category], room: f32, rem: f32) -> usize {
    let mut used = 0.;
    for (i, kind) in kinds.iter().take(CHIPS).enumerate() {
        used += chip_width(kind_letters(kind), i == 0, rem);
        if used > room {
            return i;
        }
    }
    kinds.len().min(CHIPS)
}

/// How many kinds' chips and then how many labels' chips fit `room`: the kinds first, and the labels only take
/// what is left once every kind that gets a chip has it.
pub(super) fn split_room(kinds: &[Category], labels: &[LabelChip], room: f32, rem: f32) -> (usize, usize) {
    let kinds_fit = fitting(kinds, room, rem);
    if kinds_fit < kinds.len().min(CHIPS) {
        return (kinds_fit, 0);
    }
    let mut used: f32 = kinds
        .iter()
        .take(kinds_fit)
        .enumerate()
        .map(|(i, kind)| chip_width(kind_letters(kind), i == 0, rem))
        .sum();
    for (i, label) in labels.iter().enumerate() {
        let letters = label.name.chars().count() + format_count(label.count).chars().count() + 1;
        used += chip_width(letters, kinds_fit == 0 && i == 0, rem);
        if used > room {
            return (kinds_fit, i);
        }
    }
    (kinds_fit, labels.len())
}

/// The band's parts: each kind's share of the items, none so thin it can't be seen, together the whole width.
#[must_use]
pub fn shares(kinds: &[Category]) -> Vec<f32> {
    let total = glint_model::num::nearest_f32(kinds.iter().map(|kind| kind.count).sum::<usize>().max(1));
    let raw: Vec<f32> = kinds
        .iter()
        .map(|kind| (glint_model::num::nearest_f32(kind.count) / total).max(0.015))
        .collect();
    let sum: f32 = raw.iter().sum();
    raw.into_iter().map(|share| share / sum).collect()
}

impl PaneHead {
    /// The name over the facts; in a short window, beside them (the name whole, the facts giving way).
    pub(super) fn name_block(head: &Head, short: bool, t: &theme::Tokens) -> Div {
        let title = div()
            .id("pane-head-title")
            .role(Role::Heading)
            .aria_level(1)
            .aria_label(head.title.clone())
            .test_support()
            .min_w_0()
            .truncate()
            .text_size(rems(if short { 1.0625 } else { 1.375 }))
            .line_height(rems(if short { 1.5 } else { 1.75 }))
            .font_weight(FontWeight::SEMIBOLD)
            .child(isolate(head.title.clone()));
        let facts = div()
            .id("pane-head-facts")
            .test_support()
            .truncate()
            .text_size(theme::size::XS)
            // A line high even when empty (before the listing is in), so the head doesn't grow when words arrive.
            .h(rems(1.))
            .line_height(rems(1.))
            .text_color(t.muted_foreground)
            // Counts, words and a size: in Arabic the line reads from the right, numbers and "MB" in their places.
            .child(crate::kit::rtl_line(head.facts.clone()));
        if short {
            row_start()
                .items_center()
                .gap(space(2.5))
                .child(title.flex_none().max_w(relative(0.7)))
                .child(facts.flex_shrink(1.).min_w_0())
        } else {
            col().child(title).child(facts)
        }
        .flex_none()
        .max_w(relative(0.62))
        .min_w_0()
    }

    /// The smart buttons at the very end, then the chips before them. The room for both is the width of one box
    /// that doesn't depend on what is in it, so a button coming or going changes how many chips fit in the same
    /// frame; the chips that don't fit go to a second line, which isn't shown: a pane too narrow for all of
    /// them shows the commonest whole, never half of one.
    pub(super) fn end_block(
        &self,
        head: &Head,
        lenses: &[(Lens, bool)],
        window: &Window,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let rem = theme::rem_size(cx);
        let gap = f32::from(rem) * 0.375;
        let pills_room: f32 = lenses
            .iter()
            .map(|(lens, _)| (lens.width_rems() * f32::from(rem)) + gap)
            .sum();
        // Never measured: the whole window is the most there can be (what doesn't fit wraps out of sight).
        let room = match self.room.get() {
            measured if measured > 0. => measured,
            _ => f32::from(window.viewport_size().width),
        };
        let (fit, label_fit) = split_room(&head.kinds, &head.labels, (room - pills_room).max(0.), f32::from(rem));
        let (measure, id) = (self.room.clone(), cx.entity_id());
        let chips = row_start()
            .id("pane-head-kinds")
            .flex_1()
            .min_w_0()
            .h(rems(2.))
            .flex_wrap()
            .justify_end()
            .gap_x(space(1.5))
            .gap_y(space(4.))
            .overflow_hidden()
            .children(
                head.kinds
                    .iter()
                    .take(fit)
                    .enumerate()
                    .map(|(i, kind)| Self::chip(i, head, kind, t, cx)),
            )
            .children(
                head.labels
                    .iter()
                    .take(label_fit)
                    .enumerate()
                    .map(|(i, label)| Self::label_chip(i, head, label, t, cx)),
            );
        let pills = lenses
            .iter()
            .map(|&(lens, open)| self.lens_pill(lens, open, head, cx))
            .collect::<Vec<_>>();
        row_start()
            .id("pane-head-end")
            .relative()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(space(1.5))
            .child(chips)
            .children(pills)
            // The box's width, for the next frame (asked for when it changed: a redraw asked for while drawing is
            // dropped).
            .child(
                canvas(
                    move |bounds, window, _| {
                        let width = f32::from(bounds.size.width);
                        if (measure.get() - width).abs() > 0.5 {
                            measure.set(width);
                            window.on_next_frame(move |_, cx| cx.notify(id));
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    /// The folder's make-up, each kind in its color. A hairline of them, quiet enough to be the line under the
    /// head as well: the chips above it carry the colors and the counts.
    pub(super) fn band(head: &Head) -> Div {
        let band = row_start()
            .id("pane-head-band")
            .w_full()
            .h(px(2.))
            .gap(px(2.))
            .children(head.kinds.iter().zip(shares(&head.kinds)).map(|(kind, share)| {
                div()
                    .h_full()
                    .flex_shrink(1.)
                    .w(relative(share))
                    .rounded_full()
                    .bg(theme::hsl(
                        glint_model::num::nearest_f32(kind.group.hue),
                        glint_model::num::nearest_f32(kind.group.sat),
                        54.,
                    )
                    .opacity(BAND_STRENGTH))
            }));
        div().w_full().child(band)
    }

    /// Arriving: the name comes in from the start edge as it clears, and the band grows to its width.
    pub(super) fn arrive(&self, name_row: Div, band: Div, cx: &App) -> (AnyElement, AnyElement) {
        use gpui_kit::{Animation, AnimationExt as _};
        if cx.reduce_motion() {
            return (name_row.into_any_element(), band.into_any_element());
        }
        let rtl = crate::i18n::is_rtl();
        let arriving = Animation::new(theme::motion::SLOW).with_easing(theme::motion::enter);
        (
            name_row
                .relative()
                .with_animation(("pane-head-in", self.arrivals), arriving.clone(), move |row, delta| {
                    let away = px(12. * (1. - delta));
                    let row = row.opacity(0.35 + 0.65 * delta);
                    if rtl { row.right(away) } else { row.left(away) }
                })
                .into_any_element(),
            band.with_animation(("pane-head-band", self.arrivals), arriving, |band, delta| {
                band.w(relative(0.25 + 0.75 * delta)).opacity(delta)
            })
            .into_any_element(),
        )
    }

    /// Under the chips, when marks are kept beside the files on a drive that could keep them in them.
    pub(super) fn beside_note(&self, head: &Head, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let n = self
            .beside
            .get(&head.location)
            .copied()
            .filter(|&n| n > 0 && head.real)?;
        Some(
            row_start()
                .id("pane-head-beside")
                .test_support()
                .items_center()
                .gap(space(2.))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                // One mark is, two marks are: the verb and the button follow the count.
                .child(if n == 1 {
                    t!("1 mark here is beside its file")
                } else {
                    t!(
                        "{n} here are beside the files",
                        n = plural(usize::try_from(n).unwrap_or(usize::MAX), "mark")
                    )
                })
                .child(
                    Button::new(("pane-head-move-in", self.pane))
                        .ghost()
                        .compact()
                        .label(if n == 1 {
                            t!("Move it into the file")
                        } else {
                            t!("Move them into the files")
                        })
                        .accessibility_label(if n == 1 {
                            t!("Move it into the file")
                        } else {
                            t!("Move them into the files")
                        })
                        .disabled(self.moving)
                        .on_click(cx.listener(|this, _, window, cx| this.move_in(window, cx))),
                )
                .into_any_element(),
        )
    }
}
