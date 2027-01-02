//! A list that keeps all of its columns. Where they don't fit beside the names, the names stay where they are and the
//! columns are scrolled past them: with the bar at the list's foot, `Shift` and the wheel, a touchpad's swipe or the
//! arrow keys. All that is here counts from the first column on, whichever way the interface reads.

use super::cells::WHERE_SHARE;
use super::header::ROOM;
use super::order::Dragged;
use super::{FIRST_WIDTH, FileList, Frame, Track, picture_of_a_row};
use crate::components::group_titles::TitleMenu;
use crate::components::shortened::width_at;
use crate::kit::prelude::*;
use crate::theme::Tokens;
use crate::{i18n, theme};
use std::cell::Cell;
use std::rc::Rc;

/// How far a line of the wheel goes, as in what scrolls up and down.
const LINE: Pixels = px(100. / 3.);

/// How near an end of the columns one that is dragged has them scroll, and how far with each frame.
const NEAR: f32 = 28.;
const STEP: f32 = 8.;

/// What a row and the header have at both of their ends.
const PAD: f32 = 12.;

/// How wide the column is that says where an item is, in rems. It has a width of its own only here.
const WHERE: f32 = 12.;

/// How high the strip is that the bar is in, under the rows.
const STRIP: Rems = rems(0.875);

/// What the box for a name has beside the name: its padding, its border and the caret, and a little more to type in.
const BOX_AIR: f32 = 30.;

/// How far the columns are scrolled, which the list and its bar both know.
#[derive(Clone, Default)]
pub(super) struct Sideways(Rc<Cell<Placed>>);

#[derive(Clone, Copy, Default)]
struct Placed {
    /// How much of the columns has gone by, behind the names.
    past: f32,
    /// How wide they all are, and how much of that has room.
    whole: f32,
    shown: f32,
    /// Where the bar is in the window, at the foot of this.
    bar: Bounds<Pixels>,
    /// Whether they are on their way to a column that is dragged.
    comes: bool,
}

impl Placed {
    /// How far the columns can go.
    fn most(self) -> f32 {
        (self.whole - self.shown).max(0.)
    }

    /// The bar's pixels to a pixel of the columns.
    fn scale(self) -> f32 {
        if self.shown > 0. {
            f32::from(self.bar.size.width) / self.shown
        } else {
            1.
        }
    }
}

impl Sideways {
    /// The columns are `whole` wide, and there is room for `shown` of it.
    pub(super) fn fit(&self, whole: f32, shown: f32) {
        let placed = Placed {
            whole,
            shown,
            ..self.0.get()
        };
        self.0.set(Placed {
            past: placed.past.clamp(0., placed.most()),
            ..placed
        });
    }

    pub(super) fn past(&self) -> f32 {
        self.0.get().past
    }

    fn comes(&self, comes: bool) {
        self.0.set(Placed { comes, ..self.0.get() });
    }

    /// Scrolls to `past`, as far as the columns go. True when that moved them.
    pub(super) fn to(&self, past: f32) -> bool {
        let placed = self.0.get();
        let next = past.clamp(0., placed.most());
        self.0.set(Placed { past: next, ..placed });
        (next - placed.past).abs() > 0.01
    }
}

impl base::ScrollbarHandle for Sideways {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        self.0.get().bar
    }

    fn offset(&self) -> Point<Pixels> {
        let placed = self.0.get();
        // Right to left, the first of the columns are at the right.
        let gone = if i18n::is_rtl() {
            placed.most() - placed.past
        } else {
            placed.past
        };
        point(px(-gone * placed.scale()), px(0.))
    }

    fn set_offset(&self, offset: Point<Pixels>) {
        let placed = self.0.get();
        let gone = -f32::from(offset.x) / placed.scale();
        self.to(if i18n::is_rtl() { placed.most() - gone } else { gone });
    }

    fn content_size(&self) -> Size<Pixels> {
        let placed = self.0.get();
        let bar = placed.bar.size;
        size(bar.width + px(placed.most() * placed.scale()), bar.height)
    }
}

/// How the rows and the header of a frame are laid out in which not all columns have room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Across {
    /// How wide the names' column is.
    pub name: Pixels,
    /// How wide the others are together, with the room before each, and how much of that has room.
    pub whole: Pixels,
    pub shown: Pixels,
    /// How far they are scrolled.
    pub past: Pixels,
}

impl Across {
    /// How much of the columns is still to come.
    pub(super) fn to_come(self) -> Pixels {
        (self.whole - self.shown - self.past).max(px(0.))
    }

    /// The names' cell, or their head.
    pub(super) fn named<E: Styled>(self, cell: E) -> E {
        cell.flex_basis(self.name).flex_grow_0().flex_shrink_0()
    }

    /// What the other cells are put in, as they are in a row that has room for them.
    pub(super) fn strip(self, id: impl Into<ElementId>) -> Stateful<Div> {
        row_start()
            .id(id)
            .flex_none()
            .h_full()
            .w(self.whole)
            .gap(space(ROOM))
            .ps(ROOM)
    }

    /// The `strip` as far as it is in sight, next to the names.
    pub(super) fn window(self, strip: impl IntoElement) -> Div {
        let strip = div().absolute().top_0().h_full().child(strip);
        let strip = if i18n::is_rtl() {
            strip.right(-self.past)
        } else {
            strip.left(-self.past)
        };
        // The room before the first column goes by with it.
        let window = div().relative().flex_none().h_full().w(self.shown).ms(-ROOM);
        window.overflow_hidden().child(strip)
    }

    /// The line at the end of the names, there while something is behind them.
    fn seam(self, t: &Tokens) -> Option<Div> {
        let line = div().absolute().top_0().bottom(STRIP).w(px(1.)).bg(t.border);
        // The rows begin a hair before the heads do, and none of a column is to show on the names' side of it.
        let at = px(PAD) + self.name - px(1.);
        (self.past > px(0.)).then(|| if i18n::is_rtl() { line.right(at) } else { line.left(at) })
    }
}

/// How wide each of the columns `tracks` is, and the room before it, in pixels.
fn widths(tracks: &[Track], rem: Pixels) -> impl Iterator<Item = (f32, f32)> {
    let (room, place) = (
        f32::from(space(ROOM).to_pixels(rem)),
        f32::from(rems(WHERE).to_pixels(rem)),
    );
    tracks.iter().filter_map(move |track| match *track {
        Track::Name => None,
        Track::Where => Some((place, room)),
        Track::Column { width, apart, .. } => Some((f32::from(width), if apart { 2. * room } else { room })),
    })
}

/// How many of the columns after a name its box lies over: as many as it takes for it to have what the name `needs`. The
/// name's own column has `has` of that, and each of those `after` it is so wide with the room before it.
pub(super) fn reached(needs: f32, mut has: f32, after: &[f32]) -> usize {
    let is_needed = |column: &&f32| {
        let is = has < needs;
        has += **column;
        is
    };
    after.iter().take_while(is_needed).count()
}

impl FileList {
    /// How many of the columns in `tracks` the box lies over that a name is typed in, which a long one needs more room for
    /// than its own column has ([#211](https://github.com/shadijhade/glint/issues/211)). It gives none back while it is
    /// open, so that nothing comes and goes as somebody types.
    pub(super) fn follow_box(&mut self, tracks: &[Track], across: Option<Across>, window: &Window, cx: &App) -> usize {
        let Some(rename) = &mut self.rename else { return 0 };
        let rem = window.rem_size();
        let name = width_at(theme::size::SM, &rename.state.read(cx).value(), window);
        let needs = picture_of_a_row(window) + f32::from(space(2.).to_pixels(rem) + name) + BOX_AIR;
        let mut after: Vec<f32> = widths(tracks, rem).map(|(width, room)| width + room).collect();
        let over = if let Some(across) = across {
            // Columns that scroll have no place of their own: it is all of them or none.
            if f32::from(across.name) < needs { after.len() } else { 0 }
        } else {
            let measured = self.width.get();
            let wide = if measured > 0. { measured } else { FIRST_WIDTH } - 2. * PAD;
            // Where an item is shares with the name what the other columns leave.
            let mut others = tracks.iter().filter(|track| !matches!(track, Track::Name));
            if let Some(place) = others.position(|track| matches!(track, Track::Where)) {
                after[place] = f32::from(space(ROOM).to_pixels(rem));
                let free = (wide - after.iter().sum::<f32>()).max(0.);
                after[place] += free * WHERE_SHARE / (1. + WHERE_SHARE);
            }
            reached(needs, wide - after.iter().sum::<f32>(), &after)
        };
        rename.over = rename.over.max(over);
        rename.over
    }

    /// How `tracks` are laid out where the list keeps them all and they don't fit.
    pub(super) fn across(&self, tracks: &[Track], window: &Window, cx: &App) -> Option<Across> {
        if !self.keeps_columns(cx) {
            return None;
        }
        let measured = self.width.get();
        let wide = if measured > 0. { measured } else { FIRST_WIDTH };
        self.lay_across(tracks, wide, f32::from(self.name_width(window, cx)), window.rem_size())
    }

    /// The same in a list `wide`, beside names that keep `least`.
    fn lay_across(&self, tracks: &[Track], wide: f32, least: f32, rem: Pixels) -> Option<Across> {
        let whole: f32 = widths(tracks, rem).map(|(width, room)| width + room).sum();
        let wide = wide - 2. * PAD;
        if whole <= 0. || wide - whole >= least {
            self.sideways.fit(0., 0.);
            return None;
        }
        // In a pane that is narrow itself, something of the columns shows all the same.
        let name = least.min(wide * 0.65).max(0.);
        let shown = wide - name;
        self.sideways.fit(whole, shown);
        Some(Across {
            name: px(name),
            whole: px(whole),
            shown: px(shown),
            past: px(self.sideways.past()),
        })
    }

    /// Scrolls the columns `further`, or back where that is less than nothing. False where all of them are in sight.
    fn scroll_across(&mut self, further: f32, cx: &mut Context<Self>) -> bool {
        if self.frame.across.is_none() {
            return false;
        }
        if self.sideways.to(self.sideways.past() + further) {
            cx.notify();
        }
        true
    }

    /// Scrolls to where the next column begins, or the one before. False where all of them are in sight.
    pub(super) fn step_across(&mut self, forward: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        let past = self.sideways.past();
        let ends = widths(&self.frame.tracks, window.rem_size()).scan(0., |at, (width, room)| {
            *at += width + room;
            Some(*at)
        });
        let begins: Vec<f32> = std::iter::once(0.).chain(ends).collect();
        let to = if forward {
            begins.into_iter().find(|at| *at > past + 1.)
        } else {
            begins.into_iter().rev().find(|at| *at < past - 1.)
        };
        self.scroll_across(to.map_or(0., |to| to - past), cx)
    }

    /// Has the wheel with Shift and a touchpad's swipe to the side scroll the columns while the pointer is on `area`. The
    /// rows would go up and down with them.
    pub(super) fn hears_sideways(this: WeakEntity<Self>, area: HitboxId, window: &mut Window) {
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase != DispatchPhase::Capture || event.modifiers.control || !area.should_handle_scroll(window) {
                return;
            }
            let turn = event.delta.pixel_delta(LINE);
            if turn.x.abs() <= turn.y.abs() {
                return;
            }
            let further = f32::from(if i18n::is_rtl() { turn.x } else { -turn.x });
            if this
                .update(cx, |this, cx| this.scroll_across(further, cx))
                .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
    }

    /// The rows, `area`, with the bar under them while there is something to scroll to. It shows as the other one does:
    /// where Windows hides them, while the pointer moves over the rows and while they scroll.
    pub(super) fn with_bar(&self, area: impl IntoElement, frame: &Frame) -> AnyElement {
        if frame.across.is_none() {
            return area.into_any_element();
        }
        let bar = self.sideways.0.clone();
        let measured = canvas(
            move |bounds, _, _| {
                bar.set(Placed {
                    bar: bounds,
                    ..bar.get()
                });
            },
            |_, (), _, _| {},
        );
        let strip = div().id("file-list-sideways").flex_none().w_full().h(STRIP);
        col()
            .relative()
            .flex_1()
            .min_h_0()
            .child(area)
            .child(strip.test_support())
            .child(measured.absolute().size_full())
            .horizontal_scrollbar(&self.sideways)
            .into_any_element()
    }

    /// What lies over the header and the rows: the line at the end of the names, and the menu that is open.
    pub(super) fn over_rows(&self, frame: &Frame, t: &Tokens) -> impl Iterator<Item = AnyElement> + use<> {
        let seam = frame.across.and_then(|across| across.seam(t));
        let menu = self.title_menu.as_ref().map(TitleMenu::layer);
        [seam.map(IntoElement::into_any_element), self.header_menu_layer(), menu]
            .into_iter()
            .flatten()
    }

    /// `dragged`, a column, is at `x`: near an end of the columns in sight, the others come to it, for as long as it is
    /// there.
    pub(super) fn bring_columns(&mut self, dragged: Dragged, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let Some(across) = self.frame.across.filter(|_| !self.sideways.0.get().comes) else {
            return;
        };
        let area = self.area.get();
        let along = f32::from(if i18n::is_rtl() {
            area.right() - x
        } else {
            x - area.left()
        });
        let begin = PAD + f32::from(across.name);
        let further = if (begin..begin + NEAR).contains(&along) {
            -STEP
        } else if along > begin + f32::from(across.shown) - NEAR {
            STEP
        } else {
            return;
        };
        if !self.sideways.to(self.sideways.past() + further) {
            return;
        }
        self.sideways.comes(true);
        cx.notify();
        cx.on_next_frame(window, move |this, window, cx| {
            this.sideways.comes(false);
            if cx.has_active_drag() {
                let x = window.mouse_position().x;
                this.lands = this.lands_at(dragged, x, window, cx);
                this.bring_columns(dragged, x, window, cx);
            }
        });
    }
}
