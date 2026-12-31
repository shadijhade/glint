//! The day of a look ([`look::Surface::Day`]): a line from midnight to midnight in the colors that the window has then,
//! with a handle for each time that the look has something to say of. The mark under it is the time that the window is
//! seen at while the page is there: it goes through a whole day where the person lets it.
//!
//! [`look::Surface::Day`]: glint_model::plugins::look::Surface::Day

use super::{Bench, Dial, Takes, dots, slider, under};
use crate::components::miniature;
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::plugins::page::track;
use crate::plugins::settles::is_meant;
use crate::theme::{self, Ground, Grounded};
use crate::{i18n, state, t};
use glint_model::format::format_minute_of_day;
use glint_model::num::{saturating_u8, saturating_u16};
use glint_model::style::craft::day::{self, DAY, Shown};
use glint_model::style::{Color, ColorSpace, ColorStop, DayCycle, Fill, Stops, ThemeFile};
use glint_model::wallpaper::Percent;
use gpui_kit::{MouseDownEvent, MouseMoveEvent};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The colors of a time of day that there are to choose.
const PAINTS: [Paint; 8] = [
    Paint::Window,
    Paint::Title,
    Paint::Sidebar,
    Paint::Sheet,
    Paint::Head,
    Paint::Accent,
    Paint::Folder,
    Paint::Glow,
];

/// How far an arrow moves a time of day, in minutes, and how far with Shift.
const STEP: i32 = 5;
const STRIDE: i32 = 60;

/// How long a whole day takes that goes by by itself, and how long each of its steps.
const WHOLE_DAY: Duration = Duration::from_secs(14);
const EACH: Duration = Duration::from_millis(40);

/// How large a handle is.
const GRIP: Pixels = px(18.);

/// How far from the middle of a handle a press still takes hold of it.
const REACH: f32 = 12.;

/// What the pointer holds.
#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// The time of this number.
    Stop(usize),
    /// The mark: the time that the window is seen at.
    Mark,
}

/// The block.
pub(in crate::plugins::page) struct Day {
    bench: Bench,
    /// The time that is changed, by its number.
    chosen: usize,
    /// The color of it that is.
    paint: Paint,
    mixer: Entity<Mixer>,
    glow: Dial,
    held: Option<Held>,
    line: Rc<Cell<Bounds<Pixels>>>,
    grips: Vec<FocusHandle>,
    mark: FocusHandle,
    /// The day goes by by itself.
    goes: Option<Task<()>>,
    _heard: [Subscription; 4],
}

/// The day that the look has.
fn cycle(cx: &App) -> Option<DayCycle> {
    state::settings(cx).style.cycle.as_deref().cloned()
}

/// What `minute` is as a share of a day, and back.
fn share(minute: u16) -> f32 {
    f32::from(minute) / f32::from(DAY)
}

impl Day {
    pub(super) fn new(bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mixer = cx.new(|cx| Mixer::new(t!("Color"), Color::BLACK, window, cx));
        let name = t!("Light behind the window");
        let glow = slider(
            "day-glow",
            name,
            (0, 50, 100),
            "%",
            |this: &mut Self, at, cx| {
                let strength = Percent::new(saturating_u8(at));
                let chosen = this.chosen;
                this.change(
                    |cycle| day::with(cycle, chosen, |stop| stop.glow_strength = Some(strength)),
                    cx,
                );
            },
            cx,
        );
        let heard = [
            cx.subscribe(&mixer, |this, _, Mixed(color): &Mixed, cx| this.recolor(*color, cx)),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, Self::shows),
            // The window is what it is at this time again once nobody looks at the day.
            cx.on_release(|_, cx| seen_at(None, cx)),
        ];
        let mut this = Self {
            bench,
            chosen: 0,
            paint: Paint::Window,
            mixer,
            glow,
            held: None,
            line: Rc::default(),
            grips: Vec::new(),
            mark: cx.focus_handle().tab_stop(true),
            goes: None,
            _heard: heard,
        };
        this.shows(window, cx);
        this
    }

    /// The look can be another: what is mixed is what it has now.
    fn shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cycle) = cycle(cx) else {
            self.goes = None;
            cx.notify();
            return;
        };
        self.chosen = self.chosen.min(cycle.stops().len() - 1);
        let stop = &cycle.stops()[self.chosen];
        let own = &state::settings(cx).style;
        let glow = stop.glow_strength.unwrap_or(own.glow.strength);
        self.glow.stands(i32::from(glow.get()), cx);
        let color = self.color(self.paint, &cycle, cx);
        self.mixer.update(cx, |mixer, cx| mixer.show(color, window, cx));
        cx.notify();
    }

    /// The color that `paint` has at the time that is changed: its own then, or the look's.
    fn color(&self, paint: Paint, cycle: &DayCycle, cx: &App) -> Color {
        let dark = theme::is_dark(cx);
        let stop = cycle.stops().get(self.chosen);
        let then = stop.and_then(|stop| paint.chosen(stop.palette(dark)));
        let own = || paint.chosen(state::settings(cx).style.palette(dark));
        then.or_else(own).unwrap_or_else(|| paint.now(cx)).first()
    }

    /// The look has `cycle`.
    fn put(&self, cycle: Option<DayCycle>, cx: &mut Context<Self>) {
        self.bench.changes(|style| style.cycle = cycle.map(Box::new), cx);
        cx.notify();
    }

    /// Makes `change` to the day.
    fn change(&mut self, change: impl FnOnce(&DayCycle) -> DayCycle, cx: &mut Context<Self>) {
        let Some(now) = cycle(cx) else {
            return;
        };
        let changed = change(&now);
        if changed != now {
            self.put(Some(changed), cx);
        }
    }

    /// The time of the number `nth` is the one that is changed, and the window is seen at it.
    fn choose(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = nth;
        self.goes = None;
        if let Some(stop) = cycle(cx).as_ref().and_then(|cycle| cycle.stops().get(nth)) {
            seen_at(Some(stop.minute), cx);
        }
        self.shows(window, cx);
    }

    /// The color that is mixed is `color`.
    fn recolor(&mut self, color: Color, cx: &mut Context<Self>) {
        let (nth, paint, dark) = (self.chosen, self.paint, theme::is_dark(cx));
        self.change(
            |cycle| {
                day::with(cycle, nth, |stop| {
                    let palette = if dark { &mut stop.dark } else { &mut stop.light };
                    // One that goes over to others keeps those.
                    let fill = paint.chosen(palette).map(|fill| fill.with_color(0, color));
                    paint.choose(palette, Some(fill.unwrap_or_else(|| Fill::plain(color))));
                })
            },
            cx,
        );
    }

    /// The color that is mixed is the look's own again at this time.
    fn forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (nth, paint, dark) = (self.chosen, self.paint, theme::is_dark(cx));
        self.change(
            |cycle| {
                day::with(cycle, nth, |stop| {
                    paint.choose(if dark { &mut stop.dark } else { &mut stop.light }, None);
                })
            },
            cx,
        );
        self.shows(window, cx);
    }

    /// The look goes with the day from now on.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let theme = ThemeFile::of(state::settings(cx), "");
        let shown = |dark: bool, cx: &mut App| {
            let palette = theme.style.palette(dark);
            let outfit = miniature::Look::of(&theme, dark, cx).outfit().clone();
            outfit.wear(cx, |cx| {
                let fill = |paint: Paint| paint.chosen(palette).unwrap_or_else(|| paint.shown(cx));
                Shown {
                    window: fill(Paint::Window),
                    accent: fill(Paint::Accent),
                    glow: fill(Paint::Glow),
                }
            })
        };
        let (light, dark) = (shown(false, cx), shown(true, cx));
        self.put(Some(day::begun(light, dark)), cx);
        self.choose(0, window, cx);
    }

    /// One more time of day, where the mark is.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let minute = seen_minute(cx);
        let added = cycle(cx).and_then(|cycle| day::added(&cycle, &state::settings(cx).style, minute));
        if let Some((more, nth)) = added {
            self.put(Some(more), cx);
            self.choose(nth, window, cx);
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nth = self.chosen;
        if let Some(fewer) = cycle(cx).and_then(|cycle| day::removed(&cycle, nth)) {
            self.put(Some(fewer), cx);
            self.shows(window, cx);
        }
    }

    /// The day goes by by itself from where the mark is, or stops.
    fn plays(&mut self, cx: &mut Context<Self>) {
        if self.goes.take().is_some() {
            cx.notify();
            return;
        }
        let steps = WHOLE_DAY.as_secs_f64() / EACH.as_secs_f64();
        let step = f64::from(DAY) / steps;
        let mut at = f64::from(seen_minute(cx));
        self.goes = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(EACH).await;
                at = (at + step) % f64::from(DAY);
                let minute = saturating_u16(at);
                let goes_on = this.update(cx, |_, cx| {
                    seen_at(Some(minute), cx);
                    cx.notify();
                });
                if goes_on.is_err() {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// The minute of the day at `position` on the line.
    fn minute_at(&self, position: Point<Pixels>) -> Option<u16> {
        let bounds = self.line.get();
        if bounds.size.width <= Pixels::ZERO {
            return None;
        }
        let across = ((position.x - bounds.origin.x) / bounds.size.width).clamp(0., 1.);
        let across = if i18n::is_rtl() { 1. - across } else { across };
        Some(saturating_u16((across * f32::from(DAY)).round()).min(DAY - 1))
    }

    /// A press on the line takes the time that is there, and else the mark, which leaps to the pointer.
    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !is_meant(("day-line", cx.entity_id()), event.click_count, window) {
            return;
        }
        let (Some(minute), Some(cycle)) = (self.minute_at(event.position), cycle(cx)) else {
            return;
        };
        self.goes = None;
        let wide = f32::from(self.line.get().size.width);
        let far = |stop: u16| (share(stop) - share(minute)).abs() * wide;
        let stops = cycle.stops().iter().enumerate();
        let nearest = stops.map(|(nth, stop)| (far(stop.minute), nth));
        match nearest.min_by(|one, other| one.0.total_cmp(&other.0)) {
            Some((far, nth)) if far <= REACH => {
                self.held = Some(Held::Stop(nth));
                self.choose(nth, window, cx);
                if let Some(grip) = self.grips.get(nth) {
                    window.focus(grip, cx);
                }
            }
            _ => {
                self.held = Some(Held::Mark);
                window.focus(&self.mark, cx);
                seen_at(Some(minute), cx);
            }
        }
        // The keyboard is on what was taken, and stays there.
        window.prevent_default();
        cx.notify();
    }

    fn dragged(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        // A button let go outside the window never said so.
        if event.pressed_button != Some(MouseButton::Left) {
            self.lets_go(cx);
            return;
        }
        let Some(minute) = self.minute_at(event.position) else {
            return;
        };
        match self.held {
            Some(Held::Stop(nth)) => self.carry(nth, minute, cx),
            Some(Held::Mark) => {
                seen_at(Some(minute), cx);
                cx.notify();
            }
            None => {}
        }
    }

    fn lets_go(&mut self, cx: &mut Context<Self>) {
        if self.held.take().is_some() {
            cx.notify();
        }
    }

    /// The time of the number `nth` is at `minute` from now on.
    fn carry(&mut self, nth: usize, minute: u16, cx: &mut Context<Self>) {
        let Some(now) = cycle(cx) else {
            return;
        };
        let (moved, to) = day::moved(&now, nth, minute);
        // The keyboard goes with it past the others.
        if to != nth && nth.max(to) < self.grips.len() {
            let grip = self.grips.remove(nth);
            self.grips.insert(to, grip);
        }
        let nth = to;
        self.chosen = nth;
        if self.held.is_some() {
            self.held = Some(Held::Stop(nth));
        }
        let minute = moved.stops().get(nth).map(|stop| stop.minute);
        if moved != now {
            self.put(Some(moved), cx);
        }
        seen_at(minute, cx);
    }

    /// How far the arrow key of `event` goes, in minutes.
    fn step(event: &KeyDownEvent) -> Option<i32> {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return None;
        }
        let far = if modifiers.shift { STRIDE } else { STEP };
        let towards = if i18n::is_rtl() { -far } else { far };
        Some(match event.keystroke.key.as_str() {
            "left" => -towards,
            "right" => towards,
            "down" => -far,
            "up" => far,
            _ => return None,
        })
    }

    /// A key with the keyboard on the time of the number `nth`.
    fn stop_key(&mut self, nth: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(event.keystroke.key.as_str(), "delete" | "backspace") {
            self.choose(nth, window, cx);
            self.remove(window, cx);
        } else {
            let minute = cycle(cx).and_then(|cycle| Some(cycle.stops().get(nth)?.minute));
            let (Some(step), Some(minute)) = (Self::step(event), minute) else {
                return;
            };
            self.goes = None;
            self.carry(nth, beside(minute, step), cx);
            self.shows(window, cx);
        }
        cx.stop_propagation();
    }

    /// A key with the keyboard on the mark.
    fn mark_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = Self::step(event) else {
            return;
        };
        self.goes = None;
        seen_at(Some(beside(seen_minute(cx), step)), cx);
        cx.notify();
        cx.stop_propagation();
    }

    /// The line from midnight to midnight, with the times on it and the mark.
    fn line(&mut self, cycle: &DayCycle, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let dark = theme::is_dark(cx);
        self.grips
            .resize_with(cycle.stops().len(), || cx.focus_handle().tab_stop(true));
        let follows = track::follows(self.line.clone(), self.held.is_some(), Self::dragged, cx);
        let by_keys = window.last_input_was_keyboard();
        let ring = |focus: &FocusHandle| {
            if focus.is_focused(window) && by_keys {
                t.ring
            } else {
                white()
            }
        };
        let grips: Vec<AnyElement> = cycle
            .stops()
            .iter()
            .enumerate()
            .filter_map(|(nth, stop)| {
                let focus = self.grips.get(nth)?;
                let grip = div()
                    .id(("day-stop", nth))
                    .role(Role::Slider)
                    // For translators: the name of a handle on a line that is a day: a time at which the look is another.
                    .aria_label(t!("Time of day"))
                    .aria_value(format_minute_of_day(stop.minute))
                    .aria_description(t!("The arrow keys move this time, and Delete takes it away."))
                    .test_support()
                    .track_focus(focus)
                    .on_key_down(cx.listener(move |this, event, window, cx| this.stop_key(nth, event, window, cx)))
                    .absolute()
                    .top(space(1.))
                    .mx(-GRIP / 2.)
                    .size(GRIP)
                    .rounded_full()
                    .border_2()
                    .border_color(if self.chosen == nth { t.primary } else { ring(focus) })
                    .bg(theme::of_color(window_at(cycle, stop.minute, dark, cx)))
                    .shadow_md();
                Some(stands(grip, stop.minute).into_any_element())
            })
            .collect();
        let minute = seen_minute(cx);
        let mark = div()
            .id("day-mark")
            .role(Role::Slider)
            // For translators: the name of a mark on a line that is a day: the time that the window is seen at.
            .aria_label(t!("The window is seen at"))
            .aria_value(format_minute_of_day(minute))
            .test_support()
            .track_focus(&self.mark)
            .on_key_down(cx.listener(Self::mark_key))
            .absolute()
            .top(space(0.))
            .mx(px(-1.5))
            .w(px(3.))
            .h(space(9.))
            .rounded_full()
            .border_1()
            .border_color(ring(&self.mark))
            .bg(t.primary);
        let line = div()
            .id(("day-line", cx.entity_id()))
            .relative()
            .w_full()
            .h(space(9.))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .child(follows)
            .child(bar(cycle, cx))
            .child(stands(mark, minute))
            .children(grips);
        col()
            .w_full()
            .px(GRIP / 2.)
            .gap(space(0.5))
            .child(line)
            .child(hours(cx))
            .into_any_element()
    }

    /// The colors that the time has that is changed.
    fn colors(&self, cycle: &DayCycle, cx: &mut Context<Self>) -> AnyElement {
        let dark = theme::is_dark(cx);
        let stop = cycle.stops().get(self.chosen);
        let palette = stop.map(|stop| *stop.palette(dark)).unwrap_or_default();
        let each = PAINTS.map(|paint| (paint, paint.label(), theme::of_color(self.color(paint, cycle, cx))));
        let this = cx.weak_entity();
        let choose = move |paint: Paint, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.paint = paint;
                this.shows(window, cx);
            })
            .ok();
        };
        // For translators: a title over the colors that the window has at one time of the day.
        let title = t!("Its colors then");
        let chosen = self.paint;
        let choice = dots(
            "day-paint",
            title.clone(),
            Takes::One,
            |paint| paint == chosen,
            each,
            choose,
            cx,
        );
        let forget = self.paint.chosen(&palette).is_some().then(|| {
            widgets::quiet_button("day-forget", t!("As it is all day"))
                .icon(IconName::RotateCcw)
                .on_click(cx.listener(|this, _, window, cx| this.forget(window, cx)))
        });
        let name = div().text_size(theme::size::SM).child(self.paint.label());
        let controls = col()
            .w_full()
            .align_start()
            .gap(space(2.))
            .child(choice)
            .child(row_start().gap(space(2.)).child(name).children(forget))
            .child(self.mixer.clone());
        under(title, controls, cx).into_any_element()
    }
}

/// The minute that is so many `minutes` from `minute`, round the clock.
fn beside(minute: u16, minutes: i32) -> u16 {
    let day = i32::from(DAY);
    u16::try_from((i32::from(minute) + minutes).rem_euclid(day)).unwrap_or_default()
}

/// `mark` where `minute` is on the line: as far from its start, in the direction the window is read.
fn stands<E: Styled>(mark: E, minute: u16) -> E {
    if i18n::is_rtl() {
        mark.right(relative(share(minute)))
    } else {
        mark.left(relative(share(minute)))
    }
}

/// The color of the window at `minute`, on the side that is seen (`dark`).
fn window_at(cycle: &DayCycle, minute: u16, dark: bool, cx: &App) -> Color {
    let style = &state::settings(cx).style;
    let then = cycle.at(style, minute).palette(dark).window;
    then.map_or_else(|| Paint::Window.now(cx).first(), Fill::first)
}

/// The colors that the window goes through in a day.
fn bar(cycle: &DayCycle, cx: &App) -> Div {
    let dark = theme::is_dark(cx);
    // A color for every hour and a half is as much as can be seen of the way between them.
    let steps = u16::try_from(Stops::MOST).unwrap_or(2).saturating_sub(1).max(1);
    let along = (0..=steps).map(|nth| {
        let part = f32::from(nth) / f32::from(steps);
        let minute = saturating_u16((part * f32::from(DAY)).round()).min(DAY - 1);
        ColorStop {
            color: window_at(cycle, minute, dark, cx),
            at: Percent::new(saturating_u8((part * 100.).round())),
        }
    });
    let along = Stops::new(along).map_or_else(
        || Fill::plain(window_at(cycle, 0, dark, cx)),
        |stops| Fill::linear(stops, 90, ColorSpace::Oklab),
    );
    div()
        .absolute()
        .left_0()
        .right_0()
        .top(space(1.))
        .h(space(4.5))
        .rounded(theme::size::RADIUS)
        .border_1()
        .border_color(theme::tokens(cx).stroke)
        .ground(Ground::from(along), theme::size::RADIUS.now())
}

/// What time it is at each quarter of the line.
fn hours(cx: &App) -> Div {
    let hours = (0..=4_u16).map(|quarter| {
        let minute = (quarter * DAY / 4) % DAY;
        div().child(format_minute_of_day(minute))
    });
    row_start()
        .w_full()
        .justify_between()
        .text_size(theme::size::XS)
        .text_color(theme::tokens(cx).muted_foreground)
        .children(hours)
}

/// Has the window be seen at `minute`, or at the time it is.
fn seen_at(minute: Option<u16>, cx: &mut App) {
    let tried = theme::tried(cx);
    theme::tries(cx, theme::Tried { minute, ..tried });
}

/// The minute that the window is seen at.
fn seen_minute(cx: &App) -> u16 {
    theme::tried(cx).minute.unwrap_or_else(DayCycle::minute_now)
}

impl Render for Day {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::tokens(cx).muted_foreground;
        let mut parts = Vec::new();
        let Some(cycle) = cycle(cx) else {
            let note = div().text_size(theme::size::SM).text_color(muted).child(t!(
                "The look is the same all day. It can be another at dawn, at noon and at night."
            ));
            let begin = widgets::button("day-begin", t!("Go with the day"), Some(IconName::Sun))
                .on_click(cx.listener(|this, _, window, cx| this.begin(window, cx)));
            return col().w_full().align_start().gap(space(3.)).child(note).child(begin);
        };
        parts.push(self.line(&cycle, window, cx));
        let goes = self.goes.is_some();
        let play = widgets::button(
            "day-play",
            if goes {
                t!("Stop the day")
            } else {
                t!("Let a day go by")
            },
            Some(if goes { IconName::Pause } else { IconName::Play }),
        )
        .on_click(cx.listener(|this, _, _, cx| this.plays(cx)));
        let now = widgets::quiet_button("day-now", t!("As it is now"))
            .disabled(theme::tried(cx).minute.is_none())
            .on_click(cx.listener(|this, _, _, cx| {
                this.goes = None;
                seen_at(None, cx);
                cx.notify();
            }));
        let add = widgets::button("day-add", t!("Add this time"), Some(IconName::Plus))
            .disabled(!day::has_room(&cycle))
            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)));
        let seen = div()
            .text_size(theme::size::SM)
            .child(format_minute_of_day(seen_minute(cx)));
        let actions = row_start().w_full().flex_wrap().gap(space(1.5));
        parts.push(actions.child(seen).children([play, add]).child(now).into_any_element());
        parts.push(self.colors(&cycle, cx));
        parts.push(self.glow.draw(cx));
        let last = cycle.stops().len() <= *DayCycle::STOPS.start();
        let remove = widgets::quiet_button("day-remove", t!("Remove this time"))
            .icon(IconName::X)
            .disabled(last)
            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)));
        let end = widgets::quiet_button("day-end", t!("The same all day")).on_click(cx.listener(|this, _, _, cx| {
            this.goes = None;
            seen_at(None, cx);
            this.put(None, cx);
        }));
        parts.push(
            row_start()
                .w_full()
                .gap(space(1.5))
                .children([remove, end])
                .into_any_element(),
        );
        col().w_full().align_start().gap(space(3.)).children(parts)
    }
}
