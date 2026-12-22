//! The line under a head: the folder's make-up, each kind in its color. The chips over it are its legend, so the two
//! answer the pointer together: a part of the line lights its chip, and a chip its part.

use super::PaneHead;
use super::draw::Fit;
use super::head::Head;
use crate::components::status_bar::summary::{Category, chip_active, segment_title};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::num::nearest_f32;

/// How thick the line is at rest.
const THIN: Pixels = px(2.);
/// How thick the part is whose kind is the only one shown.
const LIT: Pixels = px(4.);
/// How thick the part is that the pointer is on, or on whose chip it is.
const THICK: Pixels = px(6.);
/// How tall the strip is that answers the pointer: the line, and the air over and under it that even a short window's
/// head has. The strip is laid over that air, so the line stays a hairline in its place.
const REACH: Pixels = px(12.);
/// How strong the line's colors are: it runs across the whole pane, so it is told quietly.
const STRENGTH: f32 = 0.6;
/// How strong the others' are while one kind is shown alone.
const STEPPED_BACK: f32 = 0.2;
/// The group of a part, for what it draws to answer the pointer anywhere on its strip.
const PART: &str = "pane-head-part";

/// What the pointer is on. A kind goes by its name in the table of kinds, which no other has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pointed {
    /// A kind's chip.
    Chip(&'static str),
    /// A kind's part of the line.
    Part(&'static str),
    /// The chip of the kinds that have none of their own.
    Rest,
}

/// The color of a kind, on its chip and in the line.
pub(super) fn tone(kind: &Category) -> Hsla {
    theme::hsl(nearest_f32(kind.group.hue), nearest_f32(kind.group.sat), 54.)
}

/// The line's parts: each kind's share of the items, none so thin it can't be seen, together the whole width.
#[must_use]
pub fn shares(kinds: &[Category]) -> Vec<f32> {
    let total = nearest_f32(kinds.iter().map(|kind| kind.count).sum::<usize>().max(1));
    let raw: Vec<f32> = kinds
        .iter()
        .map(|kind| (nearest_f32(kind.count) / total).max(0.015))
        .collect();
    let sum: f32 = raw.iter().sum();
    raw.into_iter().map(|share| share / sum).collect()
}

impl PaneHead {
    /// The pointer came onto `at`, or left it.
    pub(super) fn point(&mut self, at: Pointed, over: bool, cx: &mut Context<Self>) {
        let now = if over {
            Some(at)
        } else {
            self.pointed.filter(|now| *now != at)
        };
        if now != self.pointed {
            self.pointed = now;
            cx.notify();
        }
    }

    /// The folder's make-up, each kind in its color. A hairline of them, quiet enough to be the line under the
    /// head as well: the chips above it carry the colors and the counts.
    pub(super) fn band(&self, head: &Head, fit: Fit, cx: &mut Context<Self>) -> Div {
        let alone = head.kinds.iter().any(|kind| chip_active(kind, &head.filter));
        let parts: Vec<AnyElement> = shares(&head.kinds)
            .into_iter()
            .enumerate()
            .map(|(i, share)| self.part(i, share, alone, head, fit, cx))
            .collect();
        let band = row_start()
            .id("pane-head-band")
            .role(Role::Group)
            .aria_label(t!("What's in this folder"))
            .test_support()
            .w_full()
            .h(REACH)
            .gap(px(2.))
            .children(parts);
        let line = self.rest.line().clone();
        let probe = canvas(move |bounds, _, _| line.set(bounds.bottom()), |_, (), _, _| {});
        div()
            .relative()
            .w_full()
            .my((THIN - REACH) / 2.)
            .child(band)
            .child(probe.absolute().inset_0())
    }

    /// The part of kind `i`, `share` of the line's width. Under the pointer it swells and says what it stands for, and
    /// a press shows only that kind, or everything again, as its chip's does. `alone` is whether one kind is shown
    /// alone now: its part stands out, and the others step back.
    fn part(&self, i: usize, share: f32, alone: bool, head: &Head, fit: Fit, cx: &mut Context<Self>) -> AnyElement {
        let kind = &head.kinds[i];
        let (name, color) = (kind.group.name, tone(kind));
        let lit = chip_active(kind, &head.filter);
        let strength = match (alone, lit) {
            (false, _) => STRENGTH,
            (true, true) => 1.,
            (true, false) => STEPPED_BACK,
        };
        // The pointer on the part itself is the hover style's, which eases in and out.
        let by_chip = match self.pointed {
            Some(Pointed::Chip(pointed)) => pointed == name,
            Some(Pointed::Rest) => fit.rest && i >= fit.kinds,
            Some(Pointed::Part(_)) | None => false,
        };
        let title = segment_title(kind);
        let said = crate::kit::spoken(title.clone());
        let (tab, query) = (head.tab, kind.query.clone());
        // The kinds no filter names ("Other files") only say what they are.
        let pressable = !query.is_empty();
        div()
            .id(("pane-head-part", i))
            .group(PART)
            .role(if pressable { Role::Button } else { Role::Label })
            .aria_label(said)
            .when(pressable, |part| {
                part.aria_toggled(if lit { Toggled::True } else { Toggled::False })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle(tab, &query, cx)))
            })
            .test_support()
            .tooltip(move |window, cx| tooltip(title.clone(), window, cx))
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.point(Pointed::Part(name), *over, cx)))
            .relative()
            .flex()
            .items_center()
            .h_full()
            .flex_shrink(1.)
            .w(relative(share))
            .child(
                div()
                    .w_full()
                    .h(if lit { LIT } else { THIN })
                    .rounded_full()
                    .bg(color.opacity(strength)),
            )
            .child(
                div()
                    .id(("pane-head-part-thick", i))
                    .absolute()
                    .left_0()
                    .right_0()
                    .top((REACH - THICK) / 2.)
                    .h(THICK)
                    .rounded_full()
                    .bg(color)
                    .opacity(if by_chip { 1. } else { 0. })
                    .group_hover(PART, |thick| thick.opacity(1.)),
            )
            .into_any_element()
    }
}
