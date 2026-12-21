//! How a pane head is drawn: the name block, the chips and the end block. The line under them is `band.rs`.

use super::band::{Pointed, tone};
use super::head::{Head, LabelChip, label_query};
use super::lenses::Lens;
use super::{CHIPS, PaneHead};
use crate::components::menus::{MenuViewEvent, Opens};
use crate::components::places;
use crate::components::status_bar::summary::{Category, chip_active, chip_title};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::{format_count, plural, plural_sentence};
use glint_model::num::nearest_f32;

/// What is round a smart button's word, in rem: the button's padding and border, its icon and the gap after it.
const PILL_ROUND: f32 = 2.625;
/// How wide a smart button is with its icon alone, in rem.
const ICON_PILL: f32 = 2.;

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

    /// A kind's chip: its dot is the color of its part of the line. With the pointer on either, both answer.
    fn chip(&self, i: usize, head: &Head, kind: &Category, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let lit = chip_active(kind, &head.filter);
        let (name, color) = (kind.group.name, tone(kind));
        let pointed = matches!(self.pointed, Some(Pointed::Chip(at) | Pointed::Part(at)) if at == name);
        let (still, over) = if lit {
            (color.opacity(0.2), color.opacity(0.28))
        } else {
            (t.accent.opacity(0.6), t.pressed)
        };
        let title = chip_title(kind);
        let (tab, query) = (head.tab, kind.query.clone());
        let button = Button::new(("pane-head-chip", i))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(if pointed { over } else { still })
                    .foreground(if lit || pointed {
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
            .border_color(if lit { color.opacity(0.55) } else { t.stroke })
            .disabled(kind.query.is_empty())
            .tooltip(title)
            .accessibility_label(kind_words(kind))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(tab, &query, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.5))
                    .px(space(1.))
                    .text_size(theme::size::XS)
                    .child(div().size(px(8.)).flex_none().rounded_full().bg(color))
                    .child(t!(name))
                    .child(div().opacity(0.7).child(format_count(kind.count))),
            );
        // Around the button: an element has one hover listener, and the button's is its tooltip's.
        div()
            .id(("pane-head-chip-place", i))
            .flex_none()
            .on_hover(cx.listener(move |this, over: &bool, _, cx| this.point(Pointed::Chip(name), *over, cx)))
            .child(button)
            .into_any_element()
    }
}

/// What a kind's chip is read out as, and its row in the menu of the kinds with no chip: "Images: 2".
pub(super) fn kind_words(kind: &Category) -> SharedString {
    t!(
        "{name}: {count}",
        name = t!(kind.group.name),
        count = format_count(kind.count)
    )
}

/// The words of the chip for the `left` kinds with none of their own, after the `own` kinds that have one: "+3", or
/// "8 kinds" where it stands for them all.
pub(super) fn rest_words(own: usize, left: usize) -> SharedString {
    if own == 0 {
        plural(left, "kind").into()
    } else {
        t!("+{n}", n = left)
    }
}

/// How wide a chip of `words` is, in pixels: the words as they are drawn and what is round them (the button's own padding
/// and border, the dot, the gaps).
pub(super) fn chip_width(words: &[SharedString], window: &Window) -> f32 {
    let rem = window.rem_size();
    let style = window.text_style();
    let size = theme::size::XS.to_pixels(rem);
    let drawn = words.iter().map(|word| {
        let run = style.to_run(word.len());
        let line = window.text_system().shape_line(word.clone(), size, &[run], None);
        line.width.ceil() + space(1.5).to_pixels(rem)
    });
    let round = px(10.) + space(6.).to_pixels(rem);
    f32::from(drawn.fold(round, |sum, word| sum + word))
}

/// How many of the chips this wide stand in `room`, with `gap` between them.
fn standing(widths: &[f32], gap: f32, room: f32) -> usize {
    let mut end = -gap;
    let whole = widths.iter().take_while(|width| {
        end += gap + **width;
        end <= room
    });
    whole.count()
}

/// What has a chip in the room there is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Fit {
    /// How many of the kinds have one each: the commonest.
    pub kinds: usize,
    /// The kinds after those have one for them all ("+3"), which is the only one where not even the commonest fits
    /// beside it ("8 kinds").
    pub rest: bool,
    /// How many of the labels have one each.
    pub labels: usize,
}

/// What gets a chip in `room`, given how wide each would be: the kinds first (the commonest few), then one chip for the
/// kinds left out (`rest`, or `all` where that is every one of them), and the labels only take what is left once every
/// kind that gets a chip has it.
pub(super) fn split_room(kinds: &[f32], rest: f32, all: f32, labels: &[f32], gap: f32, room: f32) -> Fit {
    let most = &kinds[..kinds.len().min(CHIPS)];
    let mut fit = Fit {
        kinds: standing(most, gap, room),
        ..Fit::default()
    };
    let mut left = room;
    if fit.kinds < kinds.len() {
        // The chip for the rest takes its room before the others do. Alone, it is the whole legend: the commonest kind
        // has the room only where that doesn't fit.
        let beside = standing(most, gap, room - rest - gap);
        if beside == 0 {
            fit.rest = kinds.len() > 1 && all <= room;
            fit.kinds = if fit.rest { 0 } else { fit.kinds.min(1) };
            return fit;
        }
        (fit.kinds, fit.rest) = (beside, true);
        left -= rest + gap;
    }
    if fit.kinds == most.len() {
        left -= most.iter().map(|width| width + gap).sum::<f32>();
        fit.labels = standing(labels, gap, left);
    }
    fit
}

/// How the smart buttons stand in the room there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pills {
    /// Each with its icon and its word.
    Whole,
    /// Its icon alone: the word had no room (it is still the tooltip, and what a screen reader says).
    Icons,
    /// Not drawn: not even the icons have room.
    Gone,
}

/// How buttons that are `whole` wide with their words, and `icons` wide without, stand in `room`.
pub(super) fn pills_in(whole: f32, icons: f32, room: f32) -> Pills {
    if whole <= room {
        Pills::Whole
    } else if icons <= room {
        Pills::Icons
    } else {
        Pills::Gone
    }
}

impl PaneHead {
    /// The folder's picture, `across` pixels wide, with a small arrow: it opens the drives and places, and what is
    /// chosen opens in this pane, whichever one the keyboard is in.
    pub(super) fn picture_button(
        &self,
        head: &Head,
        across: Pixels,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let words = t!("Drives and places");
        let button = Button::new("pane-head-places")
            .ghost()
            .compact()
            .h_auto()
            .p(space(0.5))
            .tooltip(words.clone())
            .accessibility_label(words)
            .on_click(cx.listener(|this, _, window, cx| this.open_places(window, cx)))
            .child(
                row_start()
                    .items_center()
                    .gap(space(0.5))
                    .child(head.glyph.picture(across, true, cx))
                    .child(
                        icon(IconName::ChevronDown)
                            .size_3()
                            .text_color(t.muted_foreground.opacity(0.7)),
                    ),
            );
        div().relative().flex_none().child(button).child(self.places.place())
    }

    fn open_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(head) = self.head.as_ref() else { return };
        let nodes = places::nodes(self.explorer.read(cx), &head.location, cx);
        let label = t!("Drives and places");
        self.places.open(nodes, label, Opens::Down, window, cx, Self::on_places);
    }

    fn on_places(&mut self, event: MenuViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.places.heard(event, window, cx);
        places::chosen(&self.explorer, self.pane, run.as_ref(), cx);
        cx.notify();
    }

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
                // The facts give way first: a name is cut only where it doesn't fit on its own.
                .child(title.flex_shrink(1.))
                .child(facts.flex_shrink(1000.).min_w_0())
        } else {
            col().child(title).child(facts)
        }
        .flex_none()
        .max_w(relative(0.62))
        .min_w_0()
    }

    /// How the smart buttons stand in the width the end block was last drawn at: whole, until it has been
    /// drawn. A pane too narrow for a button's word shows its icon, and one too narrow for that leaves it out,
    /// so a button never runs out of its pane.
    pub(super) fn pills(&self, lenses: &[(Lens, bool)], window: &Window) -> Pills {
        let room = self.room.get();
        if room < 0. || lenses.is_empty() {
            return Pills::Whole;
        }
        let rem = window.rem_size();
        let style = window.text_style();
        let size = theme::size::SM.to_pixels(rem);
        let words: f32 = lenses
            .iter()
            .map(|(lens, _)| {
                let word = lens.label();
                let run = style.to_run(word.len());
                f32::from(window.text_system().shape_line(word, size, &[run], None).width.ceil())
            })
            .sum();
        let (rem, count) = (f32::from(rem), nearest_f32(lenses.len()));
        let between = rem * 0.375 * (count - 1.);
        pills_in(
            words + PILL_ROUND * rem * count + between,
            ICON_PILL * rem * count + between,
            room,
        )
    }

    /// What has a chip now: what fits beside the smart buttons in the width the end block was last drawn at.
    pub(super) fn fit(&self, head: &Head, lenses: &[(Lens, bool)], pills: Pills, window: &Window) -> Fit {
        let rem = f32::from(window.rem_size());
        let gap = rem * 0.375;
        let pills_room: f32 = match pills {
            Pills::Whole => lenses.iter().map(|(lens, _)| lens.width_rems() * rem + gap).sum(),
            Pills::Icons => (ICON_PILL * rem + gap) * nearest_f32(lenses.len()),
            Pills::Gone => 0.,
        };
        // Never measured: the whole window is the most there can be (what doesn't fit wraps out of sight).
        let room = match self.room.get() {
            measured if measured >= 0. => measured,
            _ => f32::from(window.viewport_size().width),
        };
        let width = |name: SharedString, count: usize| chip_width(&[name, format_count(count).into()], window);
        let kinds: Vec<f32> = head
            .kinds
            .iter()
            .map(|kind| width(t!(kind.group.name), kind.count))
            .collect();
        let labels: Vec<f32> = head
            .labels
            .iter()
            .map(|label| width(label.name.clone().into(), label.count))
            .collect();
        // Reckoned for every kind, which is as wide as it gets.
        let rest = chip_width(&[rest_words(1, kinds.len())], window);
        let all = chip_width(&[rest_words(0, kinds.len())], window);
        split_room(&kinds, rest, all, &labels, gap, room - pills_room)
    }

    /// The smart buttons at the very end, then the chips before them. The room for both is the width of one box
    /// that doesn't depend on what is in it, so a button coming or going changes how many chips fit in the same
    /// frame; the chips that don't fit go to a second line, which isn't shown: a pane too narrow for all of
    /// them shows the commonest whole, never half of one, and counts the others in one more.
    pub(super) fn end_block(
        &self,
        head: &Head,
        fit: Fit,
        lenses: &[(Lens, bool)],
        pills: Pills,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (measure, id) = (self.room.clone(), cx.entity_id());
        let chips = row_start()
            .id("pane-head-kinds")
            .flex_1()
            .min_w_0()
            .h(rems(2.))
            .flex_wrap()
            .pack_end()
            .gap_x(space(1.5))
            .gap_y(space(4.))
            .overflow_hidden()
            .children(
                head.kinds
                    .iter()
                    .take(fit.kinds)
                    .enumerate()
                    .map(|(i, kind)| self.chip(i, head, kind, t, cx)),
            )
            .children(self.rest_chip(head, fit, t, cx))
            .children(
                head.labels
                    .iter()
                    .take(fit.labels)
                    .enumerate()
                    .map(|(i, label)| Self::label_chip(i, head, label, t, cx)),
            );
        let pills = lenses
            .iter()
            .filter(|_| pills != Pills::Gone)
            .map(|&(lens, open)| self.lens_pill(lens, open, pills == Pills::Whole, head, cx))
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

    /// Arriving: the name comes the last pixels to the start edge as it clears, and the band grows to its width.
    pub(super) fn arrive(&self, name_row: Div, band: Div, cx: &App) -> (AnyElement, AnyElement) {
        use gpui_kit::{Animation, AnimationExt as _};
        if cx.reduce_motion() {
            // New for each folder, as the animations are: a chip or a part that comes under a still pointer is told
            // of it, where one that only changed its kind would not be.
            return (
                name_row.id(("pane-head-in", self.arrivals)).into_any_element(),
                band.id(("pane-head-band", self.arrivals)).into_any_element(),
            );
        }
        let away = if crate::i18n::is_rtl() { -10. } else { 10. };
        let arriving = Animation::new(theme::motion::SLOW).with_easing(theme::motion::enter);
        (
            // The name is drawn off its place, not laid out there: its letters keep their pixels as it comes.
            arrives(
                ("pane-head-in", self.arrivals),
                name_row,
                Arrival::from(away, 0.).over(theme::motion::SLOW),
            ),
            band.with_animation(("pane-head-band", self.arrivals), arriving, |band, delta| {
                band.w(relative(0.25 + 0.75 * delta))
                    .opacity(theme::motion::DIM + (1. - theme::motion::DIM) * delta)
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
                .child(plural_sentence(
                    usize::try_from(n).unwrap_or(usize::MAX),
                    "{n} mark here is beside its file",
                    "{n} marks here are beside the files",
                    &[],
                ))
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
