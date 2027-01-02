//! How a pane head is drawn: the name block, the chips and the end block. The line under them is `band.rs`.

use super::band::{Pointed, tone};
use super::head::{Head, LabelChip};
use super::lenses::Lens;
use super::{CHIPS, PaneHead, cover};
use crate::components::file_grid::open_folder;
use crate::components::mark_sign::mark_sign;
use crate::components::menus::{MenuViewEvent, Opens};
use crate::components::places;
use crate::components::status_bar::summary::{Category, chip_active, chip_title};
use crate::components::tab_strip::Glyph;
use crate::kit::prelude::*;
use crate::plugins::draw::sign;
use crate::{state, t, theme};
use glint_model::format::{format_count, plural, plural_sentence};
use glint_model::num::nearest_f32;
use glint_model::plugins::Mark;
use glint_model::style::{HeadAlign, HeadCase, HeadCover, HeadSize, HeadWeight};
use gpui_kit::{TextRun, font};

/// What is round a smart button's word, in rem: the button's padding and border, its icon and the gap after it.
const PILL_ROUND: f32 = 2.625;
/// How wide a smart button is with its icon alone, in rem.
const ICON_PILL: f32 = 2.;
/// How wide a pane is, in rem, whose smart buttons have their words in the corner of a head with its name in the middle.
const WORDS_FROM: f32 = 44.;

/// How large the head's parts are. All but the padding and the gap, which are in [`space`]'s units, in rem.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Looks {
    /// How wide the folder's picture is.
    pub(crate) picture: f32,
    /// The size of the name, and of the line it is on.
    pub(crate) title: f32,
    pub(crate) line: f32,
    /// The size of the facts.
    pub(crate) facts: Rems,
    /// The facts are beside the name, and not under it.
    pub(crate) one_line: bool,
    /// The air over the head and under it, and between its rows.
    pub(crate) over: f32,
    pub(crate) under: f32,
    pub(crate) gap: f32,
}

impl Looks {
    /// The looks of a head of `size`. In a `short` window or a narrow pane it has one line, whatever was chosen, so that
    /// the files keep their room.
    pub(crate) fn of(size: HeadSize, short: bool) -> Self {
        let regular = Self {
            picture: 2.5,
            title: 1.375,
            line: 1.75,
            facts: theme::size::XS,
            one_line: false,
            over: 3.5,
            under: 2.,
            gap: 2.5,
        };
        match size {
            _ if short => Self {
                picture: 1.5,
                title: 1.0625,
                line: 1.5,
                one_line: true,
                over: 2.,
                under: 1.5,
                gap: 1.5,
                ..regular
            },
            HeadSize::Hidden | HeadSize::Small | HeadSize::Regular => regular,
            HeadSize::Large => Self {
                picture: 3.25,
                title: 1.875,
                line: 2.25,
                over: 4.5,
                under: 2.5,
                gap: 3.,
                ..regular
            },
            HeadSize::Huge => Self {
                picture: 4.5,
                title: 2.75,
                line: 3.25,
                facts: theme::size::SM,
                over: 6.5,
                under: 3.,
                gap: 4.,
                ..regular
            },
            HeadSize::Poster => Self {
                picture: 6.,
                title: 4.5,
                line: 5.,
                facts: theme::size::SM,
                over: 6.5,
                under: 3.5,
                gap: 4.,
                ..regular
            },
        }
    }

    /// How large the name's letters are, and how high its line is.
    pub(crate) fn name(self) -> (Rems, Rems) {
        (rems(self.title), rems(self.line))
    }

    /// How heavy the name is written: as it was chosen, but not thin where it is as small as on one line.
    pub(crate) fn heft(self, cx: &App) -> FontWeight {
        let chosen = heft(theme::head(cx).weight);
        if self.one_line && chosen < FontWeight::NORMAL {
            FontWeight::NORMAL
        } else {
            chosen
        }
    }

    /// These with the `title` as large as it can be whole in a head `across` pixels wide: a long one is smaller, down to the
    /// size it has in Glint's own head, before any of it is left out. The head is as high for all of them, and higher for a
    /// font whose letters are.
    pub(crate) fn with_room_for(self, title: &SharedString, across: f32, window: &Window, cx: &App) -> Self {
        const LEAST: f32 = 1.375;
        /// How much of what a font keeps for the highest and the lowest of its letters a name needs.
        const OF_LETTERS: f32 = 0.82;
        if self.title <= LEAST || across <= 0. {
            return self;
        }
        let style = theme::head(cx);
        let text = cased(title, style.case);
        let font = Font {
            weight: heft(style.weight),
            features: theme::head_tracking(&text, cx).unwrap_or_default(),
            ..font(theme::head_font(cx))
        };
        let size = rems(self.title).to_pixels(window.rem_size());
        let run = TextRun {
            len: text.len(),
            font,
            color: theme::tokens(cx).foreground,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(text, size, &[run], None);
        let wide = f32::from(shaped.width);
        let beside = if style.picture { self.picture + 2.5 } else { 1.5 } * f32::from(window.rem_size());
        let room = (across - beside).max(1.) * name_share(cx);
        let title = (self.title * (room / wide.max(1.)).min(1.)).max(LEAST);
        let letters = (shaped.ascent + shaped.descent) / window.rem_size();
        let line = self.line.max(letters * OF_LETTERS);
        Self { title, line, ..self }
    }
}

/// How much of a head's width its name has at most. Where a picture is behind the head, words can be read on a part of it.
fn name_share(cx: &App) -> f32 {
    let middle = theme::head(cx).align == HeadAlign::Center;
    match theme::head_cover(cx) {
        HeadCover::Scene if middle => 0.58,
        _ if middle => 0.8,
        _ => 0.62,
    }
}

/// How heavy the letters of a name are.
const fn heft(weight: HeadWeight) -> FontWeight {
    match weight {
        HeadWeight::Thin => FontWeight::LIGHT,
        HeadWeight::Regular => FontWeight::NORMAL,
        HeadWeight::Semibold => FontWeight::SEMIBOLD,
        HeadWeight::Heavy => FontWeight::BLACK,
    }
}

impl PaneHead {
    /// A label's chip or a tag's: its color is its dot's alone; lit (the box holds its filter) is the kit's own state.
    fn label_chip(i: usize, head: &Head, label: &LabelChip, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let query = label.query();
        let lit = head.filter.trim() == query;
        let said = label.said();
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
            .rounded(theme::size::RADIUS_PILL)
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
                    .child(mark_sign(label.color, space(2.), cx))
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
            .rounded(theme::size::RADIUS_PILL)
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

/// `title` as names are written in the head.
pub(crate) fn cased(title: &SharedString, case: HeadCase) -> SharedString {
    match case {
        HeadCase::Plain => title.clone(),
        HeadCase::Upper => title.to_uppercase().into(),
        HeadCase::Lower => title.to_lowercase().into(),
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

/// How wide the pills with these `signs` of plugins are behind the name, in pixels, with the gaps before them.
pub(super) fn signs_width(signs: &[Mark], window: &Window) -> f32 {
    let rem = window.rem_size();
    let mut style = window.text_style();
    style.font_weight = FontWeight::MEDIUM;
    let size = theme::size::XS.to_pixels(rem);
    let widths = signs.iter().map(|mark| {
        let run = style.to_run(mark.text.len());
        let line = window
            .text_system()
            .shape_line(mark.text.clone().into(), size, &[run], None);
        line.width.ceil() + space(6.).to_pixels(rem)
    });
    f32::from(widths.fold(px(0.), |sum, width| sum + width))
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
    /// How many of the labels and tags have one each.
    pub labels: usize,
    /// The labels and tags after those have one for them all.
    pub more_labels: bool,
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
                    .child(match head.glyph {
                        Glyph::Folder => open_folder(&head.location, across, cx),
                        glyph => glyph.picture(Some(&head.location), across, true, cx),
                    })
                    .child(
                        icon(IconName::ChevronDown)
                            .size_3()
                            .text_color(t.muted_foreground.opacity(0.7)),
                    ),
            );
        // Out by the button's own padding, so that the picture and not the button starts where the rows do.
        let place = div().relative().flex_none();
        let place = if crate::i18n::is_rtl() {
            place.mr(-px(2.))
        } else {
            place.ml(-px(2.))
        };
        place.child(button).child(self.places.place())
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

    /// The picture and the name on one line, the chips and the buttons at its end. In a `narrow` pane the name has all of
    /// it, and in the `middle` it stands between as much room as they have.
    pub(super) fn in_a_row(
        &self,
        head: &Head,
        looks: Looks,
        narrow: bool,
        middle: bool,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let across = (theme::rem_size(cx) * looks.picture).round();
        let up = self.up_button(cx).map(|up| cover::grounded(up, cx));
        let picture = theme::head(cx)
            .picture
            .then(|| self.picture_button(head, across, t, cx).into_any_element());
        let start = (up.is_some() || picture.is_some()).then(|| {
            row_start()
                .flex_none()
                .items_center()
                .gap(space(1.5))
                .children(up)
                .children(picture)
        });
        let name = self.name_noted(Self::name_block(head, looks, false, t, cx), cx);
        // In a narrow pane it has all the room. In the middle of one it is only as wide as it is.
        let name = match (narrow, middle) {
            (true, false) => name.flex_1().max_w(relative(1.)),
            (true, true) => name.flex_shrink(1.).max_w(relative(1.)),
            (false, _) => name,
        };
        let end = (!narrow).then(|| Self::end_block(false, cx));
        row_start()
            .relative()
            .w_full()
            .items_center()
            .gap(space(if narrow { 2. } else { 3. }))
            .when(middle, |row| row.child(div().flex_1().min_w_0()))
            .children(start)
            .child(self.zooms(name, cx))
            .when(middle && narrow, |row| row.child(div().flex_1().min_w_0()))
            .children(end)
            .children(
                self.tile_buttons(narrow, cx)
                    .map(|buttons| cover::grounded(buttons, cx)),
            )
    }

    /// The picture over the name, its facts and the chips, all in the middle of the pane, which is `rems` wide. The buttons
    /// are in the corner at the end.
    pub(super) fn in_the_middle(
        &self,
        head: &Head,
        looks: Looks,
        rems_wide: f32,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let style = theme::head(cx);
        let across = (theme::rem_size(cx) * looks.picture).round();
        // The arrow beside the picture has as much room on the other side, for the picture to be in the middle.
        let picture = style.picture.then(|| {
            row_start()
                .child(div().flex_none().w(space(3.)))
                .child(self.picture_button(head, across, t, cx))
        });
        let name = self.name_noted(Self::name_block(head, looks, true, t, cx), cx);
        let pills = self
            .lenses_now(head, cx)
            .into_iter()
            .map(|(lens, open)| {
                let pill = self.lens_pill(lens, open, rems_wide >= WORDS_FROM, head, cx);
                cover::grounded(pill, cx)
            })
            .collect::<Vec<_>>();
        let corner = row_start()
            .absolute()
            .top_0()
            .items_center()
            .gap(space(1.5))
            .children(pills)
            .children(self.tile_buttons(false, cx).map(|buttons| cover::grounded(buttons, cx)));
        let corner = if crate::i18n::is_rtl() {
            corner.left_0()
        } else {
            corner.right_0()
        };
        let up = self.up_button(cx).map(|up| {
            let place = div().absolute().top_0().child(cover::grounded(up, cx));
            if crate::i18n::is_rtl() {
                place.right_0()
            } else {
                place.left_0()
            }
        });
        col()
            .relative()
            .w_full()
            .items_center()
            .gap(space(1.))
            .children(picture)
            .child(self.zooms(name, cx))
            .when(style.chips, |all| {
                all.child(div().w_full().pt(space(1.)).flex().child(Self::end_block(true, cx)))
            })
            .children(up)
            .child(corner)
    }

    /// `name`, which takes note of where it is where something behind it is to give way to it.
    fn name_noted(&self, name: Div, cx: &App) -> Div {
        if cover::gives_way(cx) {
            name.relative().child(self.written.over_name())
        } else {
            name
        }
    }

    /// The name over the facts; in a short window, beside them (the name whole, the facts giving way). In the `middle` both
    /// are written to the middle of the pane.
    fn name_block(head: &Head, looks: Looks, middle: bool, t: &theme::Tokens, cx: &App) -> Div {
        let title = div()
            .id("pane-head-title")
            .role(Role::Heading)
            .aria_level(0)
            .aria_label(head.title.clone())
            .test_support()
            .min_w_0()
            .max_w_full()
            .truncate()
            .font_family(theme::head_font(cx))
            .text_size(rems(looks.title))
            .line_height(rems(looks.line))
            .font_weight(looks.heft(cx));
        let name = isolate(cased(&head.title, theme::head(cx).case));
        let title = title.when_some(theme::head_tracking(&name, cx), Styled::font_features);
        let title = super::title::written(title, &name, t, cx);
        // What plugins say of the folder stands behind its name.
        let title = row_start()
            .min_w_0()
            .max_w_full()
            .items_center()
            .gap(space(2.))
            .child(title.flex_shrink(1.))
            .children(Self::signs(head, t, cx));
        // Counts, words and a size: in Arabic the line reads from the right, numbers and "MB" in their places.
        let line = head.facts.line();
        let facts = div()
            .id("pane-head-facts")
            .tooltip(line.tooltip())
            .test_support()
            .max_w_full()
            .truncate()
            .numbers(cx)
            .text_size(looks.facts)
            // A line high even when empty (before the listing is in), so the head doesn't grow when words arrive.
            .h(looks.facts + rems(0.25))
            .line_height(looks.facts + rems(0.25))
            .text_color(t.muted_foreground)
            .child(line);
        if looks.one_line {
            row_start()
                .items_center()
                .gap(space(2.5))
                // The facts give way first: a name is cut only where it doesn't fit on its own.
                .child(title.flex_shrink(1.))
                .child(facts.flex_shrink(1000.).min_w_0())
        } else {
            col()
                .when(middle, |block| block.items_center().text_center())
                .child(title)
                .child(facts)
        }
        .flex_none()
        .max_w(relative(name_share(cx)))
        .min_w_0()
    }

    /// The pills with what plugins say of the folder.
    pub(super) fn signs(head: &Head, t: &theme::Tokens, cx: &App) -> Vec<AnyElement> {
        let pill = |(nth, mark): (usize, &Mark)| {
            let sign = sign(("pane-head-sign", nth).into(), mark, theme::size::XS, t);
            cover::grounded(sign.px(space(2.)).rounded(theme::size::RADIUS_PILL), cx)
        };
        head.signs.iter().enumerate().map(pill).collect()
    }

    /// How the smart buttons stand in `room`, the end block's width. A pane too narrow for a button's word
    /// shows its icon, and one too narrow for that leaves it out, so a button never runs out of its pane.
    fn pills(lenses: &[(Lens, bool)], room: f32, window: &Window) -> Pills {
        if lenses.is_empty() {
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
        // A gap before each: the chips' box stands before the first, however little is left of it.
        let gaps = rem * 0.375 * count;
        pills_in(
            words + PILL_ROUND * rem * count + gaps,
            ICON_PILL * rem * count + gaps,
            room,
        )
    }

    /// What has a chip: what fits beside the smart buttons in `room`, the end block's width.
    fn fit(head: &Head, lenses: &[(Lens, bool)], pills: Pills, room: f32, window: &Window) -> Fit {
        let rem = f32::from(window.rem_size());
        let gap = rem * 0.375;
        let pills_room: f32 = match pills {
            Pills::Whole => lenses.iter().map(|(lens, _)| lens.width_rems() * rem + gap).sum(),
            Pills::Icons => (ICON_PILL * rem + gap) * nearest_f32(lenses.len()),
            Pills::Gone => 0.,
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
        let split = |room: f32| split_room(&kinds, rest, all, &labels, gap, room - pills_room);
        let fit = split(room);
        if fit.labels == labels.len() {
            return fit;
        }
        // One chip more has those that have none, and takes its room before the others do. Where not even the commonest
        // kind would be left beside it, it isn't there.
        let more = chip_width(&[rest_words(1, labels.len())], window) + rem * 0.25;
        let beside = split(room - more - gap);
        if beside.kinds == 0 && !beside.rest && !kinds.is_empty() {
            return fit;
        }
        Fit {
            more_labels: room - pills_room >= more,
            ..beside
        }
    }

    /// The smart buttons at the very end, then the chips before them: one box whose width doesn't depend on
    /// what is in it, filled once it is laid out (`fitted`). What stands in it is worked out for the width it has
    /// in the frame that draws it, so a pane made narrower (another opens beside it) never shows a frame of the
    /// chips it had room for before, and a button coming or going changes how many chips fit in the same frame. In a
    /// head whose name is in the `middle` it has the chips alone, in the middle too.
    fn end_block(middle: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let head = cx.entity();
        fitted(move |bounds, window, cx| {
            head.update(cx, |head, cx| {
                head.end_in(f32::from(bounds.size.width), middle, window, cx)
            })
        })
        .flex_1()
        .min_w_0()
        .h(rems(2.))
    }

    /// The end block for a box `room` wide. The chips that don't fit go to a second line, which isn't shown: a
    /// pane too narrow for all of them shows the commonest whole, never half of one, and counts the others in one
    /// more.
    fn end_in(&mut self, room: f32, middle: bool, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(head) = self.head.clone() else {
            return div().into_any_element();
        };
        let (head, t) = (&head, &theme::tokens(cx).clone());
        let lenses = if middle { Vec::new() } else { self.lenses_now(head, cx) };
        let pills = Self::pills(&lenses, room, window);
        let fit = if state::settings(cx).style.head.chips {
            Self::fit(head, &lenses, pills, room, window)
        } else {
            Fit::default()
        };
        self.fit = fit;
        let chips = row_start()
            .id("pane-head-kinds")
            .flex_1()
            .min_w_0()
            .h(rems(2.))
            .flex_wrap()
            .map(|chips| {
                if middle {
                    chips.justify_center()
                } else {
                    chips.pack_end()
                }
            })
            .gap_x(space(1.5))
            .gap_y(space(4.))
            .overflow_hidden()
            .children(head.kinds.iter().take(fit.kinds).enumerate().map(|(i, kind)| {
                let chip = self.chip(i, head, kind, t, cx);
                cover::grounded(chip, cx)
            }))
            .children(self.rest_chip(head, fit, t, cx).map(|chip| cover::grounded(chip, cx)))
            .children(head.labels.iter().take(fit.labels).enumerate().map(|(i, label)| {
                let chip = Self::label_chip(i, head, label, t, cx);
                cover::grounded(chip, cx)
            }))
            .children(
                self.more_labels_chip(head, fit, t, cx)
                    .map(|chip| cover::grounded(chip, cx)),
            );
        let pills = lenses
            .iter()
            .filter(|_| pills != Pills::Gone)
            .map(|&(lens, open)| {
                let pill = self.lens_pill(lens, open, pills == Pills::Whole, head, cx);
                cover::grounded(pill, cx)
            })
            .collect::<Vec<_>>();
        row_start()
            .id("pane-head-end")
            .test_support()
            .size_full()
            .min_w_0()
            .items_center()
            .gap(space(1.5))
            .child(chips)
            .children(pills)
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
    pub(super) fn beside_note(
        &self,
        head: &Head,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + Styled + use<>> {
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
                ),
        )
    }
}
