//! What is taken hold of in the window itself ([`look::Surface::Handles`]): the stickers, the place that the light comes from
//! and how strong it is, and the wind that things drift with.
//!
//! - [`Grips`] is on the page: which of them is chosen, and the same in rows, for the keyboard,
//! - [`Over`] lies over the window, with what the pointer drags.
//!
//! [`look::Surface::Handles`]: glint_model::plugins::look::Surface::Handles

use super::specks::Specks;
use super::{Bench, pills, put_at};
use crate::components::settings::widgets;
use crate::components::style::knobs::{Group, LIGHT};
use crate::components::style::point::{DOT, dot, holds};
use crate::components::style::rows::Knobs;
use crate::components::style::stick::{self, Stick};
use crate::kit::prelude::*;
use crate::plugins::settles::is_meant;
use crate::{i18n, state, t, theme};
use glint_model::num::nearest_f32;
use glint_model::plugins::look::Hold;
use glint_model::style::craft::{light, specks};
use glint_model::style::{Emitter, Glow, GlowShape, SidebarAt};
use std::cell::Cell;
use std::rc::Rc;

/// How far the place that the light is taken hold of at stays from the edges of the window.
const EDGE: Pixels = px(44.);
/// How long the arrow of the fastest specks is.
const FAST: f32 = 150.;
/// How large the picture is of what goes along an arrow, and how far it is from where that begins.
const PICTURE: Pixels = px(40.);
const AWAY: Pixels = px(12.);
/// How thick an arrow is, and the edge round it that has it seen on any color.
const LINE: Pixels = px(2.5);
const RIM: Pixels = px(5.);

/// All that can be taken hold of.
const HOLDS: [Hold; 3] = [Hold::Stickers, Hold::Light, Hold::Wind];

fn name_of(hold: Hold) -> SharedString {
    match hold {
        Hold::Stickers => t!("Stickers"),
        // For translators: one of three things to take hold of in the window: the light that shines into it from a corner
        // or a side.
        Hold::Light => t!("The light"),
        // For translators: one of three things to take hold of in the window: the wind that snow and leaves drift with.
        Hold::Wind => t!("The wind"),
    }
}

/// What the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    /// The place that the light comes from, which is here in the window for now.
    Light(Point<Pixels>),
    /// The end of the light's arrow.
    Strength,
    /// The end of the arrow of the specks of this number.
    Wind(usize),
}

/// The block on the page.
pub(in crate::plugins::page) struct Grips {
    bench: Bench,
    /// The only one that there is here, or `None` where the person chooses.
    only: Option<Hold>,
    chosen: Hold,
    stick: Entity<Stick>,
    /// What there is to choose about the light and about the specks, once they were chosen.
    light: Option<Entity<Knobs>>,
    wind: Option<Entity<Specks>>,
}

impl Grips {
    /// The one of a page that has the keyboard with `body`, for `only` one of them if that is said.
    pub(super) fn new(
        bench: Bench,
        body: &FocusHandle,
        only: Option<Hold>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let stick = cx.new(|cx| Stick::new(body.clone(), window, cx));
        let mut grips = Self {
            bench,
            only,
            chosen: Hold::Stickers,
            stick,
            light: None,
            wind: None,
        };
        grips.choose(only.unwrap_or(Hold::Stickers), window, cx);
        grips
    }

    /// Whether these are the ones for `only` that.
    pub(super) fn is_of(&self, only: Option<Hold>) -> bool {
        self.only == only
    }

    fn choose(&mut self, hold: Hold, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = hold;
        match hold {
            Hold::Light if self.light.is_none() => {
                self.light = Some(cx.new(|cx| Knobs::new(Group::from(&LIGHT), true, window, cx)));
            }
            Hold::Wind if self.wind.is_none() => {
                let bench = self.bench.clone();
                self.wind = Some(cx.new(|cx| Specks::new(bench, window, cx)));
            }
            Hold::Stickers | Hold::Light | Hold::Wind => {}
        }
        cx.notify();
    }

    /// The sticker that was chosen isn't any more. Whether there was one.
    pub(super) fn lets_go(&self, cx: &mut App) -> bool {
        self.chosen == Hold::Stickers && self.stick.update(cx, Stick::let_go)
    }

    /// A key that nothing on the page took: some are the chosen sticker's. Whether it was one of them.
    pub(super) fn key(&self, event: &KeyDownEvent, cx: &mut App) -> bool {
        self.chosen == Hold::Stickers && self.stick.update(cx, |stick, cx| stick.key(event, cx))
    }
}

impl Render for Grips {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let choose = move |hold: Hold, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.choose(hold, window, cx)).ok();
        };
        let all = HOLDS.map(|hold| (hold, name_of(hold)));
        let grips = self.only.is_none().then(|| {
            // For translators: the name of a choice for a screen reader: stickers, the light or the wind.
            pills("look-grip", t!("What to take hold of"), self.chosen, all, choose, cx)
        });
        let t = theme::tokens(cx);
        let note = |words: SharedString| widgets::note(words, t).px_0().py_0();
        let (note, rows) = match self.chosen {
            Hold::Stickers => (None, Some(self.stick.clone().into_any_element())),
            Hold::Light => (
                Some(note(t!(
                    "Drag the sun in the window to where the light comes from, and the end of its arrow for how strong it is."
                ))),
                self.light.clone().map(IntoElement::into_any_element),
            ),
            Hold::Wind => (
                Some(note(t!(
                    "Drag the end of an arrow in the window to where they go: the farther, the faster."
                ))),
                self.wind.clone().map(IntoElement::into_any_element),
            ),
        };
        col()
            .w_full()
            .align_start()
            .gap(space(4.))
            .children(grips)
            .children(note)
            .children(rows)
    }
}

/// What lies over the window.
pub(in crate::plugins::page) struct Over {
    grips: Entity<Grips>,
    stickers: Entity<stick::Handles>,
    held: Option<Held>,
    /// Where it was drawn last.
    area: Rc<Cell<Bounds<Pixels>>>,
    _heard: [Subscription; 3],
}

/// Whether what is at the start of the window is at its right: light comes from the side that the sidebar is at.
fn starts_right(cx: &App) -> bool {
    i18n::is_rtl() != (state::settings(cx).style.sidebar == SidebarAt::End)
}

/// How far across something is that is so far from the start, where that `is_right`.
fn seen_across(across: f32, is_right: bool) -> f32 {
    if is_right { 1. - across } else { across }
}

/// An arrow over all of the box that it is put in: from a place in that, as a share of its sides, so far this `way`. `is_on`
/// is one that is chosen, or the only one.
fn arrow(from: (f32, f32), way: Point<Pixels>, is_on: bool, t: &theme::Tokens) -> impl IntoElement + use<> {
    let (color, rim) = (t.primary, t.background.opacity(if is_on { 0.9 } else { 0.5 }));
    let color = if is_on { color } else { color.opacity(0.6) };
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, (), window, _| {
            let start = bounds.origin + point(bounds.size.width * from.0, bounds.size.height * from.1);
            for (thick, color) in [(RIM, rim), (LINE, color)] {
                let mut path = PathBuilder::stroke(thick);
                path.move_to(start);
                path.line_to(start + way);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .inset_0()
}

impl Over {
    pub(super) fn new(grips: Entity<Grips>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let stick = grips.read(cx).stick.clone();
        let heard = [
            cx.observe(&grips, |this, _, cx| {
                this.held = None;
                cx.notify();
            }),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, |_, _, cx| cx.notify()),
        ];
        Self {
            stickers: cx.new(|cx| stick::Handles::new(stick, window, cx)),
            grips,
            held: None,
            area: Rc::default(),
            _heard: heard,
        }
    }

    /// The box in the window that the places for the light are on the edges of.
    fn lit(&self) -> Bounds<Pixels> {
        self.area.get().inset(EDGE)
    }

    /// Where the light is taken hold of in the window.
    fn light_at(&self, shape: GlowShape, cx: &App) -> Point<Pixels> {
        let ((across, down), lit) = (light::place(shape), self.lit());
        let across = seen_across(across, starts_right(cx));
        lit.origin + point(lit.size.width * across, lit.size.height * down)
    }

    /// Where the arrow of the specks of this number begins in the window.
    fn wind_at(&self, nth: usize, count: usize) -> Point<Pixels> {
        let ((across, down), area) = (specks::begins(nth, count), self.area.get());
        let across = seen_across(across, i18n::is_rtl());
        area.origin + point(area.size.width * across, area.size.height * down)
    }

    fn hold(&mut self, held: Held, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !is_meant(("look-grip", cx.entity_id()), event.click_count, window) {
            return;
        }
        if let Held::Wind(nth) = held {
            // What there is to choose on the page is about the one that is held.
            let wind = self.grips.read(cx).wind.clone();
            if let Some(wind) = wind.filter(|wind| wind.read(cx).chosen() != nth) {
                wind.update(cx, |wind, cx| wind.choose(nth, window, cx));
            }
        }
        self.held = Some(held);
        cx.notify();
    }

    fn lets_go(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let bench = self.grips.read(cx).bench.clone();
        let style = &state::settings(cx).style;
        let glow = style.glow;
        match self.held {
            None => {}
            Some(Held::Light(_)) => {
                self.held = Some(Held::Light(event.position));
                let (lit, by) = (self.lit(), event.position - self.lit().origin);
                let (wide, high) = (lit.size.width.max(px(1.)), lit.size.height.max(px(1.)));
                let across = seen_across(by.x / wide, starts_right(cx));
                let shape = light::nearest((across, by.y / high), wide / high);
                if shape != glow.shape {
                    bench.changes(|style| style.glow.shape = shape, cx);
                }
            }
            Some(Held::Strength) => {
                let far = event.position - self.light_at(glow.shape, cx);
                let across = f32::from(far.x);
                let across = if starts_right(cx) { -across } else { across };
                let strength = light::strong(glow.shape, (across, far.y.into()));
                if strength != glow.strength {
                    bench.changes(|style| style.glow.strength = strength, cx);
                }
            }
            Some(Held::Wind(nth)) => {
                let far = event.position - self.wind_at(nth, style.emitters.len());
                let across = f64::from(far.x / px(FAST));
                let across = if i18n::is_rtl() { -across } else { across };
                let velocity = specks::velocity((across, f64::from(far.y / px(FAST))));
                if style
                    .emitters
                    .get(nth)
                    .is_some_and(|specks| specks.velocity != velocity)
                {
                    let change = |all: &mut Vec<Emitter>| {
                        if let Some(specks) = all.get_mut(nth) {
                            specks.velocity = velocity;
                        }
                    };
                    bench.changes(|style| style.emitters = style.emitters.with(change), cx);
                }
            }
        }
        cx.notify();
    }

    /// The sun, at the place that the light comes from, and the arrow whose end says how strong it is.
    fn light(&self, glow: Glow, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let is_right = starts_right(cx);
        let place = |shape: GlowShape| {
            let (across, down) = light::place(shape);
            (seen_across(across, is_right), down)
        };
        // For translators: the name of a handle in the window: the sun, which is dragged to the corner or the side that the
        // light comes from.
        let name = t!("Where the light comes from");
        let side = px(DOT * 2.);
        let sun = dot("look-light", name, CursorStyle::OpenHand, cx)
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.primary)
            .child(icon(IconName::Sun).size_4())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    this.hold(Held::Light(event.position), event, window, cx);
                }),
            )
            .test_support();
        if let Some(Held::Light(at)) = self.held {
            let from = self.area.get().origin;
            // The places that it can be put at, and the one that it goes to.
            let others = GlowShape::ALL.iter().map(|shape| {
                let is_it = *shape == glow.shape;
                let ring = div()
                    .absolute()
                    .size(side)
                    .rounded_full()
                    .border_2()
                    .border_color(t.primary);
                let ring = ring.when(is_it, |ring| ring.bg(t.primary.opacity(0.4)));
                put_at(ring, side, place(*shape), Point::default()).into_any_element()
            });
            let others = div().absolute().inset(EDGE).children(others).into_any_element();
            let sun = sun.left(at.x - from.x - side / 2.).top(at.y - from.y - side / 2.);
            return vec![others, sun.into_any_element()];
        }
        let (there, way) = (place(glow.shape), light::toward(glow.shape));
        let long = light::long(glow.strength);
        let across = if is_right { -way.0 } else { way.0 };
        let end = point(px(across * long), px(way.1 * long));
        // For translators: the name of a handle in the window: the end of an arrow, which is dragged for how strong the light
        // is.
        let tip = dot(
            "look-light-strength",
            t!("How strong the light is"),
            CursorStyle::ClosedHand,
            cx,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, event: &MouseDownEvent, window, cx| this.hold(Held::Strength, event, window, cx)),
        );
        let tip = tip.test_support();
        let all = div()
            .absolute()
            .inset(EDGE)
            .child(arrow(there, end, true, &t))
            .child(put_at(sun, side, there, Point::default()))
            .child(put_at(tip, px(DOT), there, end));
        vec![all.into_any_element()]
    }

    /// An arrow for each kind of specks, which says where they go and how fast, with a picture of them where it begins.
    fn wind(&self, all: &[Emitter], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let t = theme::tokens(cx).clone();
        let wind = self.grips.read(cx).wind.clone();
        let chosen = wind.map(|wind| wind.read(cx).chosen());
        let each = all.iter().enumerate().map(|(nth, kind)| {
            let (across, down) = specks::begins(nth, all.len());
            let there = (seen_across(across, i18n::is_rtl()), down);
            let (across, down) = specks::tip(kind.velocity);
            let across = if i18n::is_rtl() { -across } else { across };
            let end = point(px(nearest_f32(across) * FAST), px(nearest_f32(down) * FAST));
            let name = Specks::name(kind);
            // For translators: the name of a handle in the window: the end of the arrow that says where falling things such
            // as snow go. {what} is what they are.
            let tip = dot(
                ("look-wind", nth),
                t!("Where they go: {what}", what = name),
                CursorStyle::ClosedHand,
                cx,
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    this.hold(Held::Wind(nth), event, window, cx);
                }),
            )
            .test_support();
            // On the side that the arrow doesn't go to.
            let aside = PICTURE / 2. + AWAY;
            let aside = if kind.velocity.1 < 0 { aside } else { -aside };
            let picture = div()
                .absolute()
                .size(PICTURE)
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(t.background.opacity(0.85))
                .child(Specks::picture(kind, 9., cx));
            div()
                .absolute()
                .inset_0()
                .child(arrow(there, end, chosen == Some(nth), &t))
                .child(put_at(picture, PICTURE, there, point(px(0.), aside)))
                .child(put_at(tip, px(DOT), there, end))
                .into_any_element()
        });
        each.collect()
    }
}

impl Render for Over {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area.clone();
        let layer = div().absolute().inset_0();
        let handles = match self.grips.read(cx).chosen {
            Hold::Stickers => return layer.child(self.stickers.clone()),
            Hold::Light => {
                let glow = state::settings(cx).style.glow;
                self.light(glow, cx)
            }
            Hold::Wind => {
                let all = state::settings(cx).style.emitters.to_vec();
                self.wind(&all, cx)
            }
        };
        layer
            .child(
                canvas(move |bounds, _, _| area.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(holds(self.held.is_some(), Self::dragged, Self::lets_go, cx))
            .children(handles)
    }
}
