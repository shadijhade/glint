//! How the tiles look.

use super::super::picture::{Sight, gives_room, seen};
use super::super::table::{COUNTS, all_of, below, ticked_of};
use super::{Carried, Tiles};
use crate::components::miniature;
use crate::components::preview::picture::measuring;
use crate::i18n;
use crate::kit::prelude::*;
use crate::kit::{one_line, spoken};
use crate::{t, theme};
use glint_model::format::format_count;
use glint_model::num::nearest_f32;
use glint_model::plugins::page::{self, Grid, Landing, TileSize};
use glint_model::plugins::picture::Source;
use gpui_kit::{ObjectFit, img, uniform_list};
use std::ops::Range;

/// How wide a tile of this `size` is at least, in rems, and how tall the place of its picture is, whatever its shape.
const fn least(size: TileSize) -> (f32, f32) {
    match size {
        TileSize::Small => (3.5, 2.75),
        // Two of them stand side by side beside the files.
        TileSize::Medium => (9.5, 9.),
        TileSize::Large => (16., 10.),
    }
}

/// The room around what is in a tile, in rems, how much a tile keeps from the next one, and how tall its title is and what
/// else there is to say.
const PADDING: f32 = 0.375;
const APART: f32 = 0.125;
const TITLE: f32 = 1.25;
const DETAIL: f32 = 1.;

/// How many rows there are at least in sight, where there are so many.
const FEWEST_ROWS: usize = 1;

impl Tiles {
    /// How tall what is written under the pictures is, in rems. The words of small ones are in their tooltips.
    fn words(&self) -> f32 {
        let has = |words: fn(&page::Tile) -> &str| self.block.each.iter().any(|tile| !words(tile).is_empty());
        if self.block.size == TileSize::Small || !has(|tile| &tile.title) {
            0.
        } else if has(|tile| &tile.detail) {
            TITLE + DETAIL
        } else {
            TITLE
        }
    }

    /// How wide each of their pictures is for its height, where that is known: then they have all of the width. The small
    /// windows of Glint have one shape.
    fn ratio(&self) -> Option<f32> {
        let is_window = |tile: &page::Tile| {
            let picture = tile.picture.as_ref();
            picture.is_some_and(|picture| matches!(picture.from, Source::Look(_)))
        };
        let are_windows = || self.block.each.iter().all(is_window);
        self.block
            .ratio
            .or_else(|| are_windows().then_some(1. / miniature::SHAPE))
    }

    /// Reckons how they stand in the room they had last. Before that is known, as in a dialog that is as wide as it can be.
    fn stands(&mut self, window: &Window) {
        let rem = window.rem_size();
        let (least, picture) = least(self.block.size);
        let room = self.area.get().size.width;
        let room = if room > Pixels::ZERO { room } else { rem * least * 5. };
        let within = |tall: Pixels| {
            let count = self.block.each.len();
            Grid::within(f32::from(room), f32::from(rem * least), f32::from(tall), count)
        };
        let picture = match self.ratio() {
            Some(ratio) => wide_within(px(within(rem).wide), rem) / ratio,
            None => rem * picture,
        };
        // Its border is a part of a tile.
        let around = rem * (self.words() + 2. * (PADDING + APART)) + px(2.);
        // GPUI draws each row in whole pixels of the screen. The list would be a little too low for all of them otherwise.
        let scale = window.scale_factor();
        self.grid = within(px((f32::from(picture + around) * scale).ceil() / scale));
        self.picture = picture;
    }

    /// How tall they are where there is room for only a few, and all of them.
    pub(in super::super) fn heights(&self, rem: Pixels) -> (Pixels, Pixels) {
        let counts = self.counts().map(|_| below(rem)).unwrap_or_default();
        let rows = |rows: usize| px(self.grid.tall * nearest_f32(rows.max(1))) + counts;
        let all = self.grid.rows();
        (rows(all.min(FEWEST_ROWS)), rows(all))
    }

    /// How many tiles there are, and how many of them are ticked, where that isn't seen.
    fn counts(&self) -> Option<SharedString> {
        let here = self.grid.count;
        let all = all_of(here, self.block.total);
        if self.ticks.takes_many() {
            Some(ticked_of(self.ticks.numbers().len(), all))
        } else {
            (all > here).then(|| {
                t!(
                    "{shown} of {n} items",
                    shown = format_count(here),
                    n = format_count(all)
                )
            })
        }
    }

    fn rows(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (across, count) = (self.grid.across, self.grid.count);
        self.forgets(range.start * across..range.end * across);
        let row = |row: usize| {
            let first = row * across;
            let tiles = first..(first + across).min(count);
            row_start()
                .w_full()
                .h(px(self.grid.tall))
                .children(tiles.map(|number| self.tile(number, window, cx)).collect::<Vec<_>>())
                .into_any_element()
        };
        range.map(row).collect()
    }

    fn tile(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let picture = self.sight(number, cx);
        let (title, detail) = self.block.each.get(number).map_or_else(Default::default, |tile| {
            (SharedString::from(&tile.title), SharedString::from(&tile.detail))
        });
        let (can_be_used, is_ticked) = (self.can_be_used(), self.ticks.has(number));
        let has_keyboard = self.focus.is_focused(window) && number == self.cursor;
        let is_marked = has_keyboard && window.last_input_was_keyboard();
        let name = i18n::join(&[title.as_ref(), detail.as_ref()], i18n::Separator::Comma);
        let words = |id: &'static str, words: SharedString, tall: f32| {
            let words = one_line(id, isolate(words));
            div().w_full().h(rems(tall)).min_w_0().text_center().child(words)
        };
        let has_words = self.words() > 0.;
        // Where only one can be chosen, a ring says which.
        let has_ring = is_ticked && !self.ticks.takes_many();
        let edge = if is_marked || self.pointed == Some(number) {
            t.ring
        } else if has_ring {
            t.primary
        } else {
            transparent_black()
        };
        let whole = col()
            .id(("plugin-tile", number))
            .role(if can_be_used {
                Role::ListBoxOption
            } else {
                Role::ListItem
            })
            .aria_label(spoken(name))
            .aria_position_in_set(number + 1)
            .aria_size_of_set(self.grid.count)
            .test_support()
            .size_full()
            .p(rems(PADDING))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(edge)
            .child(self.picture(picture.as_ref(), cx))
            .when(has_words, |tile| {
                tile.child(words("title", title.clone(), TITLE).text_size(theme::size::XS))
            })
            .when(!has_words && !title.is_empty(), |tile| {
                let title = title.clone();
                tile.tooltip(move |window, cx| tooltip(title.clone(), window, cx))
            })
            .when(has_words && !detail.is_empty(), |tile| {
                tile.child(
                    words("detail", detail, DETAIL)
                        .text_size(theme::size::XXS)
                        .text_color(t.muted_foreground),
                )
            })
            .when(is_ticked, |tile| tile.bg(t.selected))
            .when(self.ticks.takes_many(), |tile| tile.child(tick(is_ticked, &t)))
            .when(can_be_used, |tile| {
                tile.aria_selected(is_ticked)
                    .when(has_keyboard, StatefulInteractiveElement::aria_active_descendant)
                    .when(!is_ticked, |tile| tile.hover(|tile| tile.bg(t.accent)))
                    .on_click(cx.listener(move |tiles, event, window, cx| tiles.clicked(number, event, window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |tiles, event: &MouseDownEvent, _, cx| {
                            if tiles.points_at(number, event.position, cx) {
                                cx.stop_propagation();
                            }
                        }),
                    )
            });
        let whole = if self.block.order.is_some() {
            let carried = Carried {
                from: cx.entity_id(),
                number,
                title,
                others: self.go_along_with(number).len() - 1,
            };
            whole.on_drag(carried, |carried, _, _, cx| {
                let (title, others) = (carried.title.clone(), carried.others);
                cx.new(|_| Chip { title, others })
            })
        } else {
            whole
        };
        div()
            .relative()
            .flex_none()
            .w(px(self.grid.wide))
            .h_full()
            .p(rems(APART))
            .child(whole)
            .children(self.line(number, &t, cx))
            .into_any_element()
    }

    /// The picture of a tile, as large as it is by itself or as there is room for, in the middle of its place.
    fn picture(&self, sight: Option<&Entity<Sight>>, cx: &App) -> AnyElement {
        let t = theme::tokens(cx);
        let place = row_start()
            .relative()
            .w_full()
            .h(self.picture)
            .flex_none()
            .justify_center();
        let Some(sight) = sight else {
            let sign = icon(IconName::File).size_8().text_color(t.muted_foreground);
            return place.child(sign).into_any_element();
        };
        let (wide, tall) = (wide_within(px(self.grid.wide), theme::rem_size(cx)), self.picture);
        let place = place.child(gives_room([sight.clone()], tall));
        let Some((picture, own)) = seen(sight, cx) else {
            let sign = if sight.read(cx).can_be_seen() {
                IconName::Image
            } else {
                IconName::FileX
            };
            let sign = icon(sign).size_8().text_color(t.muted_foreground.opacity(0.5));
            return place.child(sign).into_any_element();
        };
        let scale = (wide / px(own.width)).min(tall / px(own.height)).min(1.);
        let (wide, high) = (px(own.width * scale), px(own.height * scale));
        let picture = match sight.read(cx).image() {
            Some(image) => img(image.clone())
                .object_fit(ObjectFit::Fill)
                .size_full()
                .rounded(theme::size::RADIUS_SM)
                .border_1()
                .border_color(t.border)
                .into_any_element(),
            // What Glint draws itself has the edge that it needs.
            None => picture,
        };
        place
            .child(div().flex_none().w(wide).h(high).child(picture))
            .into_any_element()
    }

    /// The line at the side of the tile of the number `number` where one that is dragged would go.
    fn line(&self, number: usize, t: &theme::Tokens, cx: &App) -> Option<Div> {
        let Landing { beside, is_after } = self.held.as_ref()?.landing?;
        if beside != number || !cx.has_active_drag() {
            return None;
        }
        let line = div()
            .absolute()
            .top_1()
            .bottom_1()
            .w(px(2.))
            .rounded_full()
            .bg(t.primary);
        Some(if is_after == i18n::is_rtl() {
            line.left(px(-1.))
        } else {
            line.right(px(-1.))
        })
    }
}

/// How wide a picture can be in a tile that is so `wide`.
fn wide_within(wide: Pixels, rem: Pixels) -> Pixels {
    wide - rem * (2. * (PADDING + APART)) - px(2.)
}

/// The mark of a tile that can be ticked.
fn tick(is_ticked: bool, t: &theme::Tokens) -> Div {
    let mark = row_start()
        .absolute()
        .top(rems(0.625))
        .size(rems(1.125))
        .justify_center()
        .rounded(theme::size::RADIUS_SM)
        .border_1()
        .border_color(if is_ticked { t.primary } else { t.stroke })
        .bg(if is_ticked { t.primary } else { t.background })
        .children(is_ticked.then(|| icon(IconName::Check).size_3().text_color(t.primary_foreground)));
    if i18n::is_rtl() {
        mark.right(rems(0.625))
    } else {
        mark.left(rems(0.625))
    }
}

/// What follows the pointer while a tile is dragged.
struct Chip {
    title: SharedString,
    others: usize,
}

impl Render for Chip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let others = (self.others > 0).then(|| t!("+{n}", n = format_count(self.others)));
        row_start()
            .h(space(7.))
            .px(space(2.5))
            .gap(space(1.5))
            .max_w(space(52.))
            .rounded(theme::size::RADIUS_LG)
            .text_size(theme::size::SM)
            .floats(cx)
            .child(div().min_w_0().truncate().child(isolate(self.title.clone())))
            .children(others.map(|others| div().flex_none().text_color(t.muted_foreground).child(others)))
    }
}

impl Render for Tiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_returned(window);
        let t = theme::tokens(cx).clone();
        self.stands(window);
        let can_be_used = self.can_be_used();
        let list = uniform_list("plugin-tile-rows", self.grid.rows(), cx.processor(Self::rows));
        let list = div()
            .id("plugin-tiles")
            .role(if can_be_used { Role::ListBox } else { Role::List })
            .aria_label(t!("Items"))
            .when(self.block.order.is_some(), |list| {
                list.aria_description(t!("An arrow with Alt+Shift moves an item"))
            })
            .test_support()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .when(can_be_used, |list| {
                list.track_focus(&self.focus)
                    .on_key_down(cx.listener(Self::key))
                    .on_drag_move(cx.listener(Self::dragged))
                    .on_drop(cx.listener(Self::dropped))
            })
            .child(keeps_wheel(&self.list))
            .child(measuring(self.area.clone(), cx.entity_id()))
            .child(list.track_scroll(&self.list).size_full())
            .vertical_scrollbar(&self.list);
        col()
            .size_full()
            .gap(space(1.))
            .child(list)
            .children(self.counts().map(|counts| {
                div()
                    .id("plugin-tiles-count")
                    .role(Role::Status)
                    .aria_label(counts.clone())
                    .test_support()
                    .flex_none()
                    .h(rems(COUNTS))
                    .text_start()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(counts)
            }))
    }
}
