//! How well all that is read in the look is read on what it stands on ([`look::Surface::Contrast`]), and the eyes that
//! the look can be seen with. Each part of the window has a line, and each thing that is read on it a cell: the cell
//! is filled as the part is, and the number in it has the color of what is read, so that a pair is seen as it is. The
//! number is WCAG's contrast, and what is read too badly is marked.
//!
//! [`look::Surface::Contrast`]: glint_model::plugins::look::Surface::Contrast

use super::{Bench, pills, under};
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::theme::{self, Ground, Grounded, Region};
use crate::{i18n, state, t};
use glint_model::format::format_decimal;
use glint_model::num::nearest_f32;
use glint_model::style::craft::Sight;
use glint_model::style::craft::read::{self, Need};
use glint_model::style::{Color, Fill};

/// What something is called in the person's language.
type Named = fn() -> SharedString;

/// A part of the window that things are read on: what it is called, its color in a theme, and where its own colors
/// are. `None` for menus, which have the colors of the files and words of their own.
const PARTS: [(Named, Paint, Option<Region>); 8] = [
    (|| t!("Files"), Paint::Sheet, Some(Region::Sheet)),
    (|| t!("Cards"), Paint::Card, Some(Region::Card)),
    (|| t!("Sidebar"), Paint::Sidebar, Some(Region::Rail)),
    (|| t!("Title bar"), Paint::Title, Some(Region::Title)),
    (|| t!("Toolbar"), Paint::Toolbar, Some(Region::Bar)),
    (|| t!("Header"), Paint::Head, Some(Region::Cover)),
    (|| t!("Preview"), Paint::Preview, Some(Region::Preview)),
    // For translators: the head of a row: the menus and the other small windows that open over the files.
    (|| t!("Menus"), Paint::Panel, None),
];

/// What is read on each part, and how well it has to be.
const READ: [(Named, Need); 5] = [
    (|| t!("Text"), Need::Words),
    // For translators: the head of a column: small gray words, such as dates and sizes.
    (|| t!("Hints"), Need::Words),
    // For translators: the head of a column: the color of what is selected or switched on.
    (|| t!("Highlight"), Need::Shapes),
    (|| t!("Folders"), Need::Folders),
    // For translators: the head of a column: the colored icons and tags.
    (|| t!("Signs"), Need::Hues),
];

/// The colors that signs are told apart by.
const SIGNS: [Paint; 8] = [
    Paint::Red,
    Paint::Orange,
    Paint::Yellow,
    Paint::Green,
    Paint::Teal,
    Paint::Blue,
    Paint::Purple,
    Paint::Pink,
];

/// How wide the names of the parts are.
const NAMES: Rems = rems(4.5);

/// The head of a column in up to two lines, and how wide the column is next to the others: as its longest word is, for no
/// word to be broken, and wide enough for a number.
fn column(name: &str) -> (Vec<SharedString>, f32) {
    let (first, rest) = name.split_once(' ').unwrap_or((name, ""));
    let lines = std::iter::once(first).chain((!rest.is_empty()).then_some(rest));
    let long = |line: &str| line.chars().count();
    let longest = lines.clone().map(long).max().unwrap_or_default();
    (
        lines.map(|line| line.to_owned().into()).collect(),
        nearest_f32(longest).clamp(5.5, 14.),
    )
}

/// The block.
pub(in crate::plugins::page) struct Readings {
    bench: Bench,
    _heard: [Subscription; 3],
}

impl Readings {
    pub(super) fn new(bench: Bench, window: &Window, cx: &mut Context<Self>) -> Self {
        let heard = [
            cx.observe(&bench.eye, |_, _, cx| cx.notify()),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, |_, _, cx| cx.notify()),
        ];
        Self { bench, _heard: heard }
    }

    /// What is read on the part of this number, in the order of [`READ`], and what the part is filled with.
    fn inks(at: usize, eye: Sight, cx: &App) -> Option<(Fill, [Color; 5])> {
        let (_, paint, region) = PARTS.get(at)?;
        let dress = theme::dress_in(theme::is_dark(cx), cx);
        let tokens = dress.of(region.unwrap_or(Region::Sheet));
        let ground = paint.now(cx);
        let text = if region.is_some() {
            tokens.foreground
        } else {
            tokens.popover_foreground
        };
        let signs = SIGNS.map(|sign| sign.now(cx).first());
        let faint = read::faintest(&signs, ground, eye).map_or(Color::BLACK, |(sign, _)| sign);
        let of = theme::as_color;
        Some((
            ground,
            [
                of(text),
                of(tokens.muted_foreground),
                of(tokens.primary),
                of(tokens.folder),
                faint,
            ],
        ))
    }

    /// The cell of one thing that is read on a part.
    fn cell(
        part: (usize, &SharedString),
        (read, (name, need)): (usize, (Named, Need)),
        ink: Color,
        ground: Fill,
        eye: Sight,
        cx: &App,
    ) -> impl IntoElement + Styled + use<> {
        let t = theme::tokens(cx);
        let ratio = read::ratio(Fill::plain(ink), ground, eye);
        let is_met = need.is_met(ratio);
        let said = format_decimal(ratio, 1);
        let label = if is_met {
            t!(
                "{what} on {part}: {ratio} to 1",
                what = name(),
                part = part.1.clone(),
                ratio = said.clone()
            )
        } else {
            t!(
                "{what} on {part}: {ratio} to 1, hard to read",
                what = name(),
                part = part.1.clone(),
                ratio = said.clone()
            )
        };
        let tip = label.clone();
        let seen = ground.map(|color| eye.sees(color));
        div()
            .id(("look-read", part.0 * READ.len() + read))
            .role(Role::Cell)
            .aria_label(label)
            .test_support()
            .relative()
            .min_w_0()
            .h(space(7.))
            .rounded(theme::size::RADIUS_SM)
            .border_2()
            .border_color(if is_met { transparent_black() } else { t.destructive })
            .ground(Ground::from(seen), theme::size::RADIUS_SM.now())
            .flex()
            .items_center()
            .justify_center()
            .gap(px(2.))
            .text_size(theme::size::XXS)
            .text_color(theme::of_color(eye.sees(ink)))
            .when(!is_met, |cell| cell.child(icon(IconName::TriangleAlert).size_3()))
            .child(said)
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
    }
}

impl Render for Readings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let eye = self.bench.sight(cx);
        let muted = theme::tokens(cx).muted_foreground;
        let on = self.bench.eye.clone();
        let eyes = Sight::ALL.iter().map(|sight| (*sight, i18n::translate(sight.name())));
        let choose = move |sight: Sight, _: &mut Window, cx: &mut App| {
            on.update(cx, |eye, cx| {
                eye.0 = sight;
                cx.notify();
            });
        };
        // For translators: a title over choices: with which eyes the colors are looked at.
        let title = t!("How it is seen");
        let eyes = pills("look-eye", title.clone(), eye, eyes, choose, cx);
        let columns = READ.map(|(name, _)| column(&name()));
        let heads = columns.iter().map(|(lines, wide)| {
            col()
                .flex_grow(*wide)
                .flex_basis(px(0.))
                .min_w_0()
                .text_center()
                .text_size(theme::size::XXS)
                .text_color(muted)
                .children(lines.iter().map(|line| div().w_full().truncate().child(line.clone())))
        });
        let head = align_row(0.5)
            .items_end()
            .w_full()
            .child(div().w(NAMES).flex_none())
            .children(heads);
        let lines = (0..PARTS.len()).filter_map(|at| {
            let (name, ..) = PARTS.get(at)?;
            let (ground, inks) = Self::inks(at, eye, cx)?;
            let name = name();
            let cells = READ.into_iter().enumerate().zip(inks).zip(&columns);
            let cells = cells.map(|((read, ink), (_, wide))| {
                let cell = Self::cell((at, &name), read, ink, ground, eye, cx);
                cell.flex_grow(*wide).flex_basis(px(0.)).into_any_element()
            });
            let cells: Vec<AnyElement> = cells.collect();
            let line = align_row(0.5)
                .id(("look-read-line", at))
                .role(Role::Row)
                .w_full()
                .child(
                    div()
                        .w(NAMES)
                        .flex_none()
                        .truncate()
                        .text_size(theme::size::XS)
                        .child(name),
                )
                .children(cells);
            Some(line)
        });
        let lines: Vec<Stateful<Div>> = lines.collect();
        let table = col()
            .id("look-readings")
            .role(Role::Table)
            // For translators: the name of a table of numbers: how well each thing is told from what it is on.
            .aria_label(t!("How well it is read"))
            .test_support()
            .w_full()
            .gap(space(1.))
            .child(head)
            .children(lines);
        let note = div().text_size(theme::size::XS).text_color(muted).child(t!(
            "A number says how well something is read there, from 1 to 21. Words need 4.5, the highlight 3."
        ));
        col()
            .w_full()
            .gap(space(3.))
            .child(under(title, eyes, cx))
            .child(table)
            .child(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_column_is_as_wide_as_the_longest_word_over_it_and_a_number() {
        let of = |name: &str| {
            let (lines, wide) = column(name);
            (lines.iter().map(ToString::to_string).collect::<Vec<_>>(), wide)
        };
        assert_eq!(of("Text"), (vec!["Text".into()], 5.5));
        assert_eq!(of("Highlight"), (vec!["Highlight".into()], 9.));
        assert_eq!(of("Texto secundario"), (vec!["Texto".into(), "secundario".into()], 10.));
        assert_eq!(of("\u{9ad8}\u{4eae}").1, 5.5);
    }
}
