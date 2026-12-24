//! A small picture of one part of a theme: what is seen of its colors, its shapes or its bars at a glance, in place of
//! a word for each.

use crate::art::{self, Pose};
use crate::components::miniature::{Files, Look, Miniature};
use crate::i18n::is_rtl;
use crate::kit::prelude::*;
use crate::theme::{self, Region, Tokens};
use glint_model::file_types::kind_of_name;
use glint_model::style::{
    Bar, BarAlign, BarEdge, BarFill, BarShape, Head, HeadAlign, HeadCover, HeadSize, Part, SidebarAt, Sticker, TabsAt,
};

/// How large one is beside the words for it.
pub(super) const SIZE: Size<f32> = size(54., 38.);
/// How large one is among others to choose from.
pub(super) const SMALL: Size<f32> = size(48., 34.);
/// How round its corners are.
pub(super) const ROUND: Pixels = px(6.);
/// How wide the window is whose background is shown.
const OF_WIDTH: f32 = 300.;
/// How many stickers there is room for.
const MOST_STICKERS: usize = 3;

/// What `look` has in `part`, in a box of `room`.
pub(super) fn proof(part: Part, look: &Look, room: Size<f32>, cx: &mut App) -> AnyElement {
    let outfit = look.outfit().clone();
    let inside = theme::wearing(&outfit, cx, |cx| match part {
        Part::Colors => colors(cx),
        Part::Background => Miniature::new(look)
            .files(Files::Behind)
            .of_width(OF_WIDTH)
            .round(ROUND)
            .into_any_element(),
        Part::Shapes => shapes(cx),
        Part::Files => files(room, cx),
        Part::Bars => bars(look, room, cx),
        Part::Text => text(cx),
        Part::Stickers => stickers(room, cx),
    });
    div()
        .flex_none()
        .relative()
        .w(px(room.width))
        .h(px(room.height))
        .rounded(ROUND)
        .overflow_hidden()
        .child(inside)
        .into_any_element()
}

/// The room of one, filled with `ground`.
fn on(ground: impl Into<Background>) -> Div {
    div()
        .relative()
        .size_full()
        .rounded(ROUND)
        .bg(ground.into())
        .flex()
        .items_center()
        .justify_center()
}

/// The window, the sheet, what is chosen and the folders, side by side.
fn colors(cx: &App) -> AnyElement {
    let t = theme::settled(cx);
    let part = |share: f32| div().h_full().w(relative(share));
    div()
        .size_full()
        .flex()
        .flex_row()
        .child(
            part(0.32)
                .rounded_tl(ROUND)
                .rounded_bl(ROUND)
                .bg(theme::window_ground(cx).paint()),
        )
        .child(part(0.28).bg(t.background))
        .child(part(0.2).bg(t.primary))
        .child(part(0.2).rounded_tr(ROUND).rounded_br(ROUND).bg(theme::folder_tone(cx)))
        .into_any_element()
}

/// A card with a button on it.
fn shapes(cx: &App) -> AnyElement {
    let t = theme::settled(cx);
    let button = div()
        .absolute()
        .right(px(4.))
        .bottom(px(4.))
        .w(px(14.))
        .h(px(7.))
        .rounded(theme::size::RADIUS.now().min(px(3.5)))
        .bg(t.primary);
    let card = div()
        .relative()
        .w(relative(0.62))
        .h(relative(0.62))
        .rounded(theme::size::RADIUS_SHEET.now().min(px(9.)))
        .border_1()
        .border_color(t.stroke)
        .bg(theme::elevation::card_fill(cx))
        .shadow(theme::elevation::raised(cx))
        .child(button);
    on(t.chrome).child(card).into_any_element()
}

/// A folder, and pages of two kinds.
fn files(room: Size<f32>, cx: &App) -> AnyElement {
    let across = px(room.width * 0.27);
    let page = |name: &str| art::kind(kind_of_name(name), across, cx);
    on(theme::settled(cx).background)
        .flex_row()
        .gap(px(2.))
        .child(art::folder(across, theme::folder_tone(cx), None, cx))
        .child(page("a.png"))
        .child(page("a.docx"))
        .into_any_element()
}

/// The head over the files in that window, as high as it is for it, with a stroke for the folder's name.
fn head_in_strokes(head: Head, room: Size<f32>, t: &Tokens, cx: &App) -> Div {
    let high = room.height
        * match head.size {
            HeadSize::Hidden => 0.,
            HeadSize::Small => 0.16,
            HeadSize::Regular => 0.22,
            HeadSize::Large => 0.3,
            HeadSize::Huge => 0.38,
            HeadSize::Poster => 0.5,
        };
    let covered = !matches!(theme::head_cover(cx), HeadCover::None);
    let of_head = Region::Cover.within(|| theme::settled(cx).clone());
    let (ground, ink) = if covered {
        (of_head.ground.paint(), of_head.foreground)
    } else {
        (transparent_black().into(), t.foreground)
    };
    let name = div()
        .h((px(high) * 0.34).max(px(2.)))
        .w(relative(0.5))
        .rounded_full()
        .bg(ink.opacity(0.75));
    div()
        .flex_none()
        .w_full()
        .h(px(high))
        .rounded_t(px(2.))
        .px(px(3.))
        .flex()
        .when(is_rtl(), Styled::flex_row_reverse)
        .items_center()
        .when(head.align == HeadAlign::Center, Styled::justify_center)
        .bg(ground)
        .child(name)
}

/// Its toolbar, at the side it is at.
fn tools_in_strokes(bar: Bar, t: &Tokens, cx: &App) -> Div {
    let pill = div()
        .h(px(5.))
        .w(relative(if bar.shape == BarShape::Strip { 1. } else { 0.62 }))
        .rounded(theme::size::RADIUS.now().min(px(2.5)))
        .border_1()
        .border_color(t.stroke)
        .bg(match bar.fill {
            BarFill::Panel => theme::elevation::raised_fill(cx),
            BarFill::Ink => t.foreground,
            BarFill::Accent => t.primary,
        });
    let tools = div().flex_none().w_full().p(px(2.)).flex();
    let tools = tools.when(is_rtl(), Styled::flex_row_reverse);
    let tools = match bar.align {
        BarAlign::Start => tools,
        BarAlign::Center => tools.justify_center(),
        BarAlign::End => tools.justify_end(),
    };
    tools.child(pill)
}

/// The window in a few strokes: where its sidebar, its tabs, its head and its toolbar are, and how much there is of each.
fn bars(look: &Look, room: Size<f32>, cx: &App) -> AnyElement {
    /// How wide the sidebar is, and how high the row with the tabs.
    const RAIL: f32 = 12.;
    const TABS: f32 = 6.;
    let t = theme::settled(cx).clone();
    let style = look.outfit().style();
    let in_title = style.tabs == TabsAt::Title;
    let line = |wide: f32, color: Hsla| div().flex_none().h(px(2.)).w(px(wide)).rounded_full().bg(color);
    let rail = div()
        .flex_none()
        .w(px(RAIL))
        .h_full()
        .pt(px(if in_title { 3. } else { TABS + 1. }))
        .px(px(3.))
        .flex()
        .flex_col()
        .gap(px(3.))
        .children([6., 5., 6., 4.].map(|wide| line(wide, t.foreground.opacity(0.3))));
    let sheet = div()
        .flex_1()
        .min_h_0()
        .w_full()
        .when(!in_title, |sheet| {
            sheet.rounded_t(theme::size::RADIUS_SHEET.now().min(px(4.)))
        })
        .bg(t.background)
        .flex()
        .flex_col();
    let head = head_in_strokes(style.head, room, &t, cx);
    let tools = tools_in_strokes(style.bar, &t, cx);
    let (sheet, under_address) = match style.bar.edge {
        BarEdge::Top if style.bar_is_under_address() => (sheet.child(head), Some(tools)),
        BarEdge::Top => (sheet.child(tools).child(head), None),
        BarEdge::Bottom => (sheet.child(head).child(div().flex_1()).child(tools), None),
    };
    let tabs = || {
        div()
            .flex_none()
            .w_full()
            .h(px(TABS))
            .px(px(2.))
            .flex()
            .when(is_rtl(), Styled::flex_row_reverse)
            .items_end()
            .gap(px(1.))
            .child(div().h(px(4.)).w(px(11.)).rounded_t(px(1.5)).bg(t.background))
            .child(
                div()
                    .h(px(4.))
                    .w(px(11.))
                    .rounded_t(px(1.5))
                    .bg(t.foreground.opacity(0.14)),
            )
    };
    let body = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .when(style.tabs == TabsAt::Sidebar, |body| body.pt(px(TABS)))
        .flex()
        .flex_col()
        .children(style.tabs.are_over_files().then(tabs))
        .child(sheet);
    // As the window is read.
    let at_left = (style.sidebar == SidebarAt::Start) != is_rtl();
    let parts = if at_left { [rail, body] } else { [body, rail] };
    let window = on(theme::window_ground(cx).paint());
    if !in_title {
        return window.children(parts).into_any_element();
    }
    // Under the tabs the address, and the toolbar, from one side to the other.
    let address = div().h(px(2.)).rounded_full().bg(t.foreground.opacity(0.14));
    let rows = div()
        .flex_none()
        .w_full()
        .bg(t.background)
        .child(div().p(px(2.)).child(address))
        .children(under_address);
    let under = div().flex_1().min_h_0().w_full().flex().children(parts);
    window
        .flex_col()
        .child(tabs())
        .child(rows)
        .child(under)
        .into_any_element()
}

/// The first letters, as titles are written.
fn text(cx: &App) -> AnyElement {
    let t = theme::settled(cx);
    on(t.background)
        .child(
            div()
                .font_family(theme::head_font(cx))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(20.))
                .text_color(t.foreground)
                .child("Aa"),
        )
        .into_any_element()
}

/// The stickers, or that there is none.
fn stickers(room: Size<f32>, cx: &App) -> AnyElement {
    let t = theme::settled(cx);
    let all = theme::stickers(cx);
    let window = on(theme::window_ground(cx).paint()).flex_row().gap(px(3.));
    if all.is_empty() {
        return window
            .child(
                div()
                    .w(px(10.))
                    .h(px(2.))
                    .rounded_full()
                    .bg(t.muted_foreground.opacity(0.6)),
            )
            .into_any_element();
    }
    let shown = all.len().min(MOST_STICKERS);
    let high = px(room.height * if shown == 1 { 0.7 } else { 0.42 });
    let one = |sticker: &Sticker| {
        let color = theme::ink(sticker.ink, cx);
        Some(art::motif(&sticker.draw, high, Pose::UPRIGHT, color, cx)?.0)
    };
    window
        .children(all.iter().filter_map(one).take(shown))
        .into_any_element()
}
