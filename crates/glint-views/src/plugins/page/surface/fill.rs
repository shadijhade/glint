//! One color of a look, and the others that it goes over to ([`look::Surface::Fill`]): which way it goes, the colors on
//! that way and how far along each is, the point that it goes out of or round, the points of a grid, and what the
//! colors between two of them are. Each change is in the look at once. The page's code hears afterwards that the look
//! is another, as it does when the person changes it in Settings.
//!
//! [`look::Surface::Fill`]: glint_model::plugins::look::Surface::Fill

use super::{Bench, pills, under};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::plugins::page::slider::{self, Shape, Slider};
use crate::plugins::page::track;
use crate::plugins::settles::is_meant;
use crate::theme::{self, Ground, Grounded};
use crate::{i18n, state, t};
use glint_model::format::format_count;
use glint_model::num::{nearest_f32, nearest_f64, saturating_u8, saturating_u16};
use glint_model::plugins::form::Scale;
use glint_model::style::craft::Sight;
use glint_model::style::craft::blend::{self, Way};
use glint_model::style::{Color, ColorSpace, Fill, Mesh, RadialShape, Spread};
use glint_model::wallpaper::Percent;
use gpui_kit::{MouseDownEvent, MouseMoveEvent};
use std::cell::Cell;
use std::rc::Rc;

/// How high the picture of the fill is.
const HIGH: Rems = rems(9.);

/// How large a handle is, and the one whose color is mixed.
const GRIP: Pixels = px(16.);
const CHOSEN_GRIP: Pixels = px(20.);

/// How far from the middle of a handle a press still takes hold of it.
const REACH: f32 = 14.;

/// How many steps an arrow key moves something with Shift.
const STRIDE: i8 = 5;

/// How many points the sides of a grid can have: its rows, and the points in each.
const SIDES: [(u8, u8); 4] = [(2, 2), (2, 3), (3, 2), (3, 3)];

/// What the pointer holds.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// A color on the line, by its number.
    Stop(usize),
    /// A point of the grid.
    Point(usize),
    /// The point that the fill goes out of, or round.
    Center,
}

/// The block.
pub(in crate::plugins::page) struct Blend {
    paint: Paint,
    bench: Bench,
    /// The number of the color that is mixed, among those that the fill names.
    chosen: usize,
    mixer: Entity<Mixer>,
    /// The way that a line goes, or where the way round a point begins.
    turn: Entity<Slider>,
    held: Option<Held>,
    /// Where the picture of the fill was drawn last, and the line of its colors.
    picture: Rc<Cell<Bounds<Pixels>>>,
    line: Rc<Cell<Bounds<Pixels>>>,
    /// The keyboard on each color, and on the point.
    grips: Vec<FocusHandle>,
    center: FocusHandle,
    _heard: [Subscription; 5],
}

impl Blend {
    pub(super) fn new(paint: Paint, bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fill = paint.now(cx);
        let mixer = cx.new(|cx| Mixer::new(paint.label(), fill.first(), window, cx));
        let shape = Shape {
            id: ElementId::from(("fill-turn", cx.entity_id())),
            name: t!("Which way"),
            scale: Scale {
                min: 0.,
                max: 359.,
                step: 1.,
            },
            unit: Some("°".to_owned()),
            is_off: false,
        };
        let turn = cx.new(|cx| Slider::new(shape, f64::from(blend::turn(fill).unwrap_or_default()), cx));
        let heard = [
            cx.subscribe(&mixer, |this, _, Mixed(color): &Mixed, cx| this.recolor(*color, cx)),
            cx.subscribe(&turn, |this, turn, _: &slider::Moved, cx| {
                let angle = saturating_u16(turn.read(cx).at());
                let fill = this.fill(cx);
                this.put(fill.with_angle(angle), cx);
            }),
            cx.observe(&bench.eye, |_, _, cx| cx.notify()),
            cx.observe_global_in::<theme::GlintTheme>(window, Self::shows),
            cx.observe_global_in::<state::UiState>(window, Self::shows),
        ];
        Self {
            paint,
            bench,
            chosen: 0,
            mixer,
            turn,
            held: None,
            picture: Rc::default(),
            line: Rc::default(),
            grips: Vec::new(),
            center: cx.focus_handle().tab_stop(true),
            _heard: heard,
        }
    }

    /// Whether it is of the color that a theme calls `name`.
    pub(super) fn is_of(&self, name: &str) -> bool {
        self.paint.name() == name
    }

    /// The fill as it is now. A color that is one everywhere is its first.
    fn fill(&self, cx: &App) -> Fill {
        let fill = self.paint.now(cx);
        if self.paint.blends() {
            fill
        } else {
            Fill::plain(fill.first())
        }
    }

    /// The look has `fill` for it.
    fn put(&mut self, fill: Fill, cx: &mut Context<Self>) {
        self.bench.paints(&[(self.paint, fill)], false, cx);
        cx.notify();
    }

    /// The look can be another: what is mixed and where the fill turns to are what it has now.
    fn shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        let colors = fill.colors();
        self.chosen = self.chosen.min(colors.len().saturating_sub(1));
        if let Some(color) = colors.get(self.chosen).copied() {
            self.mixer.update(cx, |mixer, cx| mixer.show(color, window, cx));
        }
        if let Some(turn) = blend::turn(fill) {
            self.turn.update(cx, |slider, cx| slider.set(f64::from(turn), cx));
        }
        cx.notify();
    }

    /// The color of this number is the one that is mixed.
    fn choose(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = nth;
        self.shows(window, cx);
    }

    /// The color that is mixed is `color`.
    fn recolor(&mut self, color: Color, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        self.put(fill.with_color(self.chosen, color), cx);
    }

    /// The fill goes `way`.
    fn turn_to(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        self.put(blend::turned(fill, way), cx);
        self.shows(window, cx);
    }

    /// The color that is mixed goes from the way.
    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        if let Some(fewer) = blend::removed(fill, self.chosen) {
            self.put(fewer, cx);
            self.shows(window, cx);
        }
    }

    /// How far across and down the picture `position` is, from 0 to 1 inside it, as the fill reckons: from the right
    /// where the window is read from there.
    fn place(bounds: Bounds<Pixels>, position: Point<Pixels>) -> Option<(f64, f64)> {
        if bounds.size.width <= Pixels::ZERO || bounds.size.height <= Pixels::ZERO {
            return None;
        }
        let from = position - bounds.origin;
        let across = f64::from(from.x / bounds.size.width);
        let across = if i18n::is_rtl() { 1. - across } else { across };
        Some((across, f64::from(from.y / bounds.size.height)))
    }

    /// Where each point of a grid is in the picture, and where its place in the grid is.
    fn points(mesh: &Mesh) -> Vec<((f64, f64), (f64, f64))> {
        let (rows, columns) = mesh.sides();
        let along = |nth: usize, of: u8| nearest_f64(nth) / f64::from(of.saturating_sub(1).max(1));
        let places = mesh.points().enumerate();
        places
            .map(|(nth, (x, y, _))| {
                let (row, column) = (nth / usize::from(columns), nth % usize::from(columns));
                ((x, y), (along(column, columns), along(row, rows)))
            })
            .collect()
    }

    /// A press on the picture takes the point that is there: of a grid the nearest, and else the one that the fill
    /// goes out of or round, which leaps to the pointer.
    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !is_meant(("fill-picture", cx.entity_id()), event.click_count, window) {
            return;
        }
        let (fill, bounds) = (self.fill(cx), self.picture.get());
        let Some((across, down)) = Self::place(bounds, event.position) else {
            return;
        };
        match fill.spread() {
            Some(Spread::Mesh(mesh)) => {
                let far = |((x, y), _): &((f64, f64), (f64, f64))| {
                    let wide = f64::from(f32::from(bounds.size.width));
                    let high = f64::from(f32::from(bounds.size.height));
                    ((x.clamp(0., 1.) - across) * wide).hypot((y.clamp(0., 1.) - down) * high)
                };
                let points = Self::points(&mesh);
                let nearest = points
                    .iter()
                    .map(far)
                    .enumerate()
                    .min_by(|one, other| one.1.total_cmp(&other.1));
                let Some((nth, _)) = nearest.filter(|(_, far)| *far <= f64::from(REACH)) else {
                    return;
                };
                self.held = Some(Held::Point(nth));
                self.choose(nth, window, cx);
                if let Some(grip) = self.grips.get(nth) {
                    window.focus(grip, cx);
                }
            }
            Some(Spread::Radial { .. } | Spread::Conic { .. }) => {
                self.held = Some(Held::Center);
                window.focus(&self.center, cx);
                self.follows(event.position, cx);
            }
            _ => return,
        }
        // The keyboard is on what was taken, and stays there: the press may have been beside it.
        window.prevent_default();
        cx.notify();
    }

    /// A press on the line takes the color that is there, and where none is, there is one more.
    fn line_grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !is_meant(("fill-line", cx.entity_id()), event.click_count, window) {
            return;
        }
        let (fill, bounds) = (self.fill(cx), self.line.get());
        let Some((share, _)) = Self::place(bounds, event.position) else {
            return;
        };
        let wide = f64::from(f32::from(bounds.size.width));
        let far = |(nth, stop): (usize, &glint_model::style::ColorStop)| {
            // Of two in one place it is the one that is mixed.
            (
                (f64::from(stop.at.get()) / 100. - share).abs() * wide,
                nth != self.chosen,
                nth,
            )
        };
        let stops = blend::stops(fill);
        let nearest = stops.iter().enumerate().map(far).min_by(|one, other| {
            (one.0, one.1)
                .partial_cmp(&(other.0, other.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let nth = match nearest {
            Some((far, _, nth)) if far <= f64::from(REACH) => nth,
            _ => {
                let Some((more, nth)) = blend::added(fill, percent(share)) else {
                    return;
                };
                self.put(more, cx);
                nth
            }
        };
        self.held = Some(Held::Stop(nth));
        self.choose(nth, window, cx);
        self.grips
            .resize_with(self.grips.len().max(nth + 1), || cx.focus_handle().tab_stop(true));
        if let Some(grip) = self.grips.get(nth) {
            window.focus(grip, cx);
        }
        // The keyboard stays there: the press was on the line, and not on what is on it.
        window.prevent_default();
    }

    /// What the pointer holds goes where that is.
    fn follows(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        let moved = match self.held {
            Some(Held::Stop(nth)) => {
                let Some((share, _)) = Self::place(self.line.get(), position) else {
                    return;
                };
                blend::moved(fill, nth, percent(share))
            }
            Some(Held::Center) => {
                let Some((across, down)) = Self::place(self.picture.get(), position) else {
                    return;
                };
                blend::centered(fill, (percent(across), percent(down)))
            }
            Some(Held::Point(nth)) => {
                let Some((across, down)) = Self::place(self.picture.get(), position) else {
                    return;
                };
                let Some(Spread::Mesh(mesh)) = fill.spread() else {
                    return;
                };
                let Some((_, (x, y))) = Self::points(&mesh).get(nth).copied() else {
                    return;
                };
                let by = |from: f64, to: f64| far_of(((to - from) * 100.).round());
                blend::with_point(fill, nth, (by(x, across), by(y, down)))
            }
            None => return,
        };
        self.put(moved, cx);
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button == Some(MouseButton::Left) {
            self.follows(event.position, cx);
        } else {
            self.lets_go(cx);
        }
    }

    fn lets_go(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    /// How far the arrow key of `event` goes across and down, in steps. `None` for another key, or one with more held
    /// than Shift.
    fn steps(event: &KeyDownEvent) -> Option<(i8, i8)> {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return None;
        }
        let far = if modifiers.shift { STRIDE } else { 1 };
        // Across is as the window is read.
        let towards = if i18n::is_rtl() { -far } else { far };
        Some(match event.keystroke.key.as_str() {
            "left" => (-towards, 0),
            "right" => (towards, 0),
            "up" => (0, -far),
            "down" => (0, far),
            _ => return None,
        })
    }

    /// A key with the keyboard on the color of this number on the line: an arrow moves it, and Delete takes it away.
    fn stop_key(&mut self, nth: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
            self.choose(nth, window, cx);
            self.remove(window, cx);
            cx.stop_propagation();
            return;
        }
        let (Some((across, down)), Some(stop)) = (Self::steps(event), blend::stops(fill).get(nth).copied()) else {
            return;
        };
        let at = i16::from(stop.at.get()) + i16::from(across) - i16::from(down);
        self.chosen = nth;
        self.put(blend::moved(fill, nth, Percent::new(saturating_u8(at))), cx);
        self.shows(window, cx);
        cx.stop_propagation();
    }

    /// An arrow with the keyboard on the point of this number of the grid moves it.
    fn point_key(&mut self, nth: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        let (Some((across, down)), Some(Spread::Mesh(mesh))) = (Self::steps(event), fill.spread()) else {
            return;
        };
        let Some((x, y)) = mesh.moved().get(nth).copied() else {
            return;
        };
        self.chosen = nth;
        self.put(
            blend::with_point(fill, nth, (x.saturating_add(across), y.saturating_add(down))),
            cx,
        );
        self.shows(window, cx);
        cx.stop_propagation();
    }

    /// An arrow with the keyboard on the point that the fill goes out of or round moves it.
    fn center_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let fill = self.fill(cx);
        let (Some((across, down)), Some((x, y))) = (Self::steps(event), blend::center(fill)) else {
            return;
        };
        let moved = |at: Percent, by: i8| Percent::new(saturating_u8(i16::from(at.get()) + i16::from(by)));
        self.put(blend::centered(fill, (moved(x, across), moved(y, down))), cx);
        cx.stop_propagation();
    }

    /// A round handle at a place of what it is in: how far across, as the fill reckons, and how far down.
    fn grip(id: ElementId, (across, down): (f64, f64), is_chosen: bool, color: Hsla, ring: Hsla) -> Stateful<Div> {
        let large = if is_chosen { CHOSEN_GRIP } else { GRIP };
        let across = nearest_f32(if i18n::is_rtl() { 1. - across } else { across });
        div()
            .id(id)
            .absolute()
            .left(relative(across.clamp(0., 1.)))
            .top(relative(nearest_f32(down).clamp(0., 1.)))
            .ml(-large / 2.)
            .mt(-large / 2.)
            .size(large)
            .rounded_full()
            .border_2()
            .border_color(ring)
            .bg(color)
            .shadow_md()
    }

    /// The fill as it is, with the points on it that can be moved.
    fn pictured(&mut self, fill: Fill, eye: Sight, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let seen = fill.map(|color| eye.sees(color));
        let is_held = matches!(self.held, Some(Held::Point(_) | Held::Center));
        let follows = track::follows(self.picture.clone(), is_held, Self::dragged, cx);
        let by_keys = window.last_input_was_keyboard();
        let ring = |focus: &FocusHandle| {
            if focus.is_focused(window) && by_keys {
                t.ring
            } else {
                white()
            }
        };
        let percent_of = |part: f64| format_count(usize::from(saturating_u8((part * 100.).round())));
        let place = |across: f64, down: f64| {
            t!(
                "{x}% from the left, {y}% from the top",
                x = percent_of(across),
                y = percent_of(down)
            )
        };
        let mut grips = Vec::new();
        match fill.spread() {
            Some(Spread::Mesh(mesh)) => {
                let points = Self::points(&mesh);
                self.grips
                    .resize_with(points.len(), || cx.focus_handle().tab_stop(true));
                for (nth, (((x, y), _), color)) in points.iter().zip(mesh.colors()).enumerate() {
                    let Some(focus) = self.grips.get(nth) else {
                        continue;
                    };
                    let (x, y) = (x.clamp(0., 1.), y.clamp(0., 1.));
                    let color = theme::of_color(eye.sees(*color));
                    let is_chosen = self.chosen == nth;
                    let grip = Self::grip(("fill-point", nth).into(), (x, y), is_chosen, color, ring(focus))
                        .role(Role::Slider)
                        // For translators: the name of a handle: one of the points of a grid that colors begin at.
                        .aria_label(t!("Point {n}", n = format_count(nth + 1)))
                        .aria_value(place(x, y))
                        .aria_description(t!("The arrow keys move this point."))
                        .test_support()
                        .track_focus(focus)
                        .on_key_down(
                            cx.listener(move |this, event, window, cx| this.point_key(nth, event, window, cx)),
                        );
                    grips.push(grip.into_any_element());
                }
            }
            Some(Spread::Radial { center, .. } | Spread::Conic { center, .. }) => {
                let (x, y) = (f64::from(center.0.share()), f64::from(center.1.share()));
                let color = theme::of_color(eye.sees(fill.first()));
                let grip = Self::grip("fill-center".into(), (x, y), true, color, ring(&self.center))
                    .role(Role::Slider)
                    // For translators: the name of a handle: the point that the colors go out of, or round.
                    .aria_label(t!("Where it begins"))
                    .aria_value(place(x, y))
                    .aria_description(t!("The arrow keys move this point."))
                    .test_support()
                    .track_focus(&self.center)
                    .on_key_down(cx.listener(Self::center_key));
                grips.push(grip.into_any_element());
            }
            _ => {}
        }
        div()
            .id(("fill-picture", cx.entity_id()))
            .relative()
            .w_full()
            .h(HIGH)
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.stroke)
            .ground(Ground::from(seen), theme::size::RADIUS_LG.now())
            .when(!grips.is_empty(), |picture| {
                picture
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
                    .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
                    .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            })
            .child(follows)
            .children(grips)
            .into_any_element()
    }

    /// The ways that the fill can go, each a small picture of it.
    fn ways(way: Way, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let sample = Fill::two(theme::as_color(t.primary), theme::as_color(t.muted), 135);
        let (on, off, ring) = (t.primary, transparent_black(), t.ring);
        let each = Way::ALL.iter().enumerate().map(|(nth, other)| {
            let other = *other;
            let name = i18n::translate(other.name());
            let tip = name.clone();
            let is_on = other == way;
            div()
                .id(("fill-way", nth))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .p(px(2.))
                .rounded(theme::size::RADIUS)
                .border_2()
                .border_color(if is_on { on } else { off })
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(ring))
                .on_click(cx.listener(move |this, _, window, cx| this.turn_to(other, window, cx)))
                .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                .child(
                    div()
                        .relative()
                        .w(space(9.))
                        .h(space(6.))
                        .rounded(theme::size::RADIUS_SM)
                        .ground(Ground::from(blend::turned(sample, other)), theme::size::RADIUS_SM.now()),
                )
        });
        row_start()
            .id("fill-ways")
            .role(Role::RadioGroup)
            // For translators: the name of a group of choices: the way that a color goes over to others.
            .aria_label(t!("How it goes"))
            .flex_wrap()
            .gap(space(1.))
            .children(each)
            .into_any_element()
    }

    /// The colors on the way of the fill: a line of them from its start to its end, and a handle for each.
    fn lined(&mut self, fill: Fill, eye: Sight, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let stops = blend::stops(fill);
        self.grips.resize_with(stops.len(), || cx.focus_handle().tab_stop(true));
        let follows = track::follows(
            self.line.clone(),
            matches!(self.held, Some(Held::Stop(_))),
            Self::dragged,
            cx,
        );
        let by_keys = window.last_input_was_keyboard();
        // The way is the width of the line.
        let seen = glint_model::style::Stops::new(stops.iter().map(|stop| glint_model::style::ColorStop {
            color: eye.sees(stop.color),
            at: stop.at,
        }));
        let along = seen.map_or_else(
            || Fill::plain(eye.sees(fill.first())),
            |seen| Fill::linear(seen, 90, blend::space(fill)),
        );
        let count = stops.len();
        let grips = stops.iter().enumerate().filter_map(|(nth, stop)| {
            let focus = self.grips.get(nth)?;
            let ring = if focus.is_focused(window) && by_keys {
                t.ring
            } else {
                white()
            };
            let share = f64::from(stop.at.share());
            let color = theme::of_color(eye.sees(stop.color));
            // For translators: the name of a handle on a line of colors: which of them it is.
            let name = t!(
                "Color {n} of {count}",
                n = format_count(nth + 1),
                count = format_count(count)
            );
            let grip = Self::grip(("fill-stop", nth).into(), (share, 0.5), self.chosen == nth, color, ring)
                .role(Role::Slider)
                .aria_label(name)
                .aria_value(t!("{n}%", n = format_count(usize::from(stop.at.get()))))
                .aria_numeric_value(f64::from(stop.at.get()))
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_description(t!("The arrow keys move this color, and Delete takes it away."))
                .test_support()
                .track_focus(focus)
                .on_key_down(cx.listener(move |this, event, window, cx| this.stop_key(nth, event, window, cx)));
            Some(grip.into_any_element())
        });
        let grips: Vec<AnyElement> = grips.collect();
        let line = div()
            .absolute()
            .left_0()
            .right_0()
            .top(space(1.5))
            .h(space(3.))
            .rounded_full()
            .border_1()
            .border_color(t.stroke)
            .ground(Ground::from(along), theme::size::RADIUS_PILL.now());
        div()
            .id(("fill-line", cx.entity_id()))
            .w_full()
            .h(space(6.))
            // Half a handle at each end, so that one at an end stays inside.
            .px(CHOSEN_GRIP / 2.)
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::line_grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .child(div().relative().size_full().child(follows).child(line).children(grips))
            .into_any_element()
    }
}

/// How far a point of a grid is from its place, in percent of what is filled: no further than a grid lets one be.
fn far_of(percent: f64) -> i8 {
    let most = f64::from(Mesh::FAR);
    i8::try_from(saturating_u8(percent.clamp(-most, most).abs())).map_or(0, |far| if percent < 0. { -far } else { far })
}

/// So much of a way, from 0 to 1, in percent.
fn percent(share: f64) -> Percent {
    Percent::new(saturating_u8((share.clamp(0., 1.) * 100.).round()))
}

impl Render for Blend {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let eye = self.bench.sight(cx);
        let fill = self.fill(cx);
        let way = Way::of(fill);
        let this = cx.weak_entity();
        let picture = self.pictured(fill, eye, window, cx);
        let mut parts = vec![picture];
        if self.paint.blends() {
            parts.push(Self::ways(way, cx));
        }
        if way.has_stops() {
            parts.push(self.lined(fill, eye, window, cx));
        }
        let can_go = way.has_stops() && fill.colors().len() > 2;
        let mixer = col()
            .w_full()
            .align_start()
            .gap(space(2.))
            .child(self.mixer.clone())
            .when(can_go, |mixer| {
                mixer.child(
                    widgets::quiet_button("fill-remove", t!("Remove this color"))
                        .icon(IconName::X)
                        .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx))),
                )
            });
        parts.push(mixer.into_any_element());
        if blend::turn(fill).is_some() {
            parts.push(under(t!("Which way"), self.turn.clone(), cx).into_any_element());
        }
        if way != Way::Plain {
            let names = ColorSpace::ALL
                .iter()
                .map(|space| (*space, i18n::translate(space.name())));
            let on = this.clone();
            let choose = move |space: ColorSpace, _: &mut Window, cx: &mut App| {
                on.update(cx, |this, cx| {
                    let fill = this.fill(cx);
                    this.put(blend::mixed_in(fill, space), cx);
                })
                .ok();
            };
            // For translators: a title over choices: how the colors between two of them are mixed.
            let title = t!("The colors between");
            let spaces = pills("fill-space", title.clone(), blend::space(fill), names, choose, cx);
            parts.push(under(title, spaces, cx).into_any_element());
        }
        if let Some(shape) = blend::shape(fill) {
            let names = RadialShape::ALL
                .iter()
                .map(|shape| (*shape, i18n::translate(shape.name())));
            let on = this.clone();
            let choose = move |shape: RadialShape, _: &mut Window, cx: &mut App| {
                on.update(cx, |this, cx| {
                    let fill = this.fill(cx);
                    this.put(blend::shaped(fill, shape), cx);
                })
                .ok();
            };
            // For translators: a title over choices: the shape of the rings that the colors go out in.
            let title = t!("Shape");
            let shapes = pills("fill-shape", title.clone(), shape, names, choose, cx);
            parts.push(under(title, shapes, cx).into_any_element());
        }
        if let Some(Spread::Mesh(mesh)) = fill.spread() {
            let names = SIDES.into_iter().map(|(rows, columns)| {
                // For translators: how many points a grid has: so many down, and so many across.
                let said = t!(
                    "{rows} × {columns}",
                    rows = format_count(usize::from(rows)),
                    columns = format_count(usize::from(columns))
                );
                ((rows, columns), said)
            });
            let choose = move |(rows, columns): (u8, u8), window: &mut Window, cx: &mut App| {
                this.update(cx, |this, cx| {
                    let fill = this.fill(cx);
                    this.put(blend::with_sides(fill, rows, columns), cx);
                    this.shows(window, cx);
                })
                .ok();
            };
            // For translators: a title over choices: how many points the grid has that the colors begin at.
            let title = t!("Points");
            let sides = pills("fill-sides", title.clone(), mesh.sides(), names, choose, cx);
            parts.push(under(title, sides, cx).into_any_element());
        }
        col().w_full().gap(space(3.)).children(parts)
    }
}
