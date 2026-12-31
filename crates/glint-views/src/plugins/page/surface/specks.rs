//! What drifts over the window ([`look::Surface::Specks`]): the kinds of specks there are, and for one of them what it
//! is, where it comes from, how many there are and in which colors. An arrow says which way they go and how fast.
//!
//! [`look::Surface::Specks`]: glint_model::plugins::look::Surface::Specks

use super::{Bench, Dial, Takes, dots, pills, slider, under};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::components::style::choose::{Chooser, Chosen};
use crate::kit::prelude::*;
use crate::plugins::page::track;
use crate::plugins::settles::is_meant;
use crate::{art, i18n, state, t, theme};
use glint_model::format::format_count;
use glint_model::num::{nearest_f32, nearest_f64, saturating_i16, saturating_u8, saturating_u16, saturating_usize};
use glint_model::style::craft::specks::{self, Start};
use glint_model::style::{
    Color, Emitter, Emitters, FadeCurve, Ink, Inks, ModeFilter, Mote, Role as Tint, SpawnEdge, Speck, StickOn,
};
use glint_model::wallpaper::Percent;
use gpui_kit::{MouseDownEvent, MouseMoveEvent};
use std::cell::Cell;
use std::rc::Rc;

/// How large the round is that the arrow is in, and the handle at its end.
const ROUND: f32 = 30.;
const TIP: Pixels = px(16.);

/// How far an arrow key moves the end of the arrow, in pixels a second, and how far with Shift.
const STEP: i16 = 5;
const STRIDE: i16 = 50;

/// How large the kinds of specks are shown.
const SIDE: f32 = 11.;

/// A number about the specks: how it stands in them, and how it is put there.
struct Amount {
    slot: &'static str,
    name: fn() -> SharedString,
    ends: (i32, i32),
    unit: &'static str,
    get: fn(&Emitter) -> i32,
    set: fn(&mut Emitter, i32),
}

/// `at` as hundredths.
fn percent(at: i32) -> Percent {
    Percent::new(saturating_u8(at))
}

/// All the numbers, in the order in which they are shown.
static AMOUNTS: [Amount; 9] = [
    Amount {
        slot: "specks-amount",
        name: || t!("How many"),
        ends: (1, 100),
        unit: "%",
        get: |specks| i32::from(specks.amount.get()),
        set: |specks, at| specks.amount = percent(at),
    },
    Amount {
        slot: "specks-smallest",
        // For translators: the name of a slider: how large the smallest of the things is that fall over the window.
        name: || t!("The smallest"),
        ends: (1, 120),
        unit: "px",
        get: |specks| i32::from(specks.size.0),
        set: |specks, at| {
            let size = saturating_u16(at);
            specks.size = (size, specks.size.1.max(size));
        },
    },
    Amount {
        slot: "specks-largest",
        // For translators: the name of a slider: how large the largest of the things is that fall over the window.
        name: || t!("The largest"),
        ends: (1, 120),
        unit: "px",
        get: |specks| i32::from(specks.size.1),
        set: |specks, at| {
            let size = saturating_u16(at);
            specks.size = (specks.size.0.min(size), size);
        },
    },
    Amount {
        slot: "specks-planes",
        // For translators: the name of a slider: at how many distances from the eye the falling things are, 1 to 4.
        name: || t!("Depth"),
        ends: (1, 4),
        unit: "",
        get: |specks| i32::from(specks.planes),
        set: |specks, at| specks.planes = saturating_u8(at),
    },
    Amount {
        slot: "specks-spread",
        // For translators: the name of a slider: how much each of the falling things goes its own way.
        name: || t!("Each its own way"),
        ends: (0, 100),
        unit: "%",
        get: |specks| i32::from(specks.spread.get()),
        set: |specks, at| specks.spread = percent(at),
    },
    Amount {
        slot: "specks-sway",
        // For translators: the name of a slider: how far falling things swing to either side of their way.
        name: || t!("How far they sway"),
        ends: (0, 200),
        unit: "px",
        get: |specks| i32::from(specks.sway.0),
        set: |specks, at| specks.sway.0 = saturating_u16(at),
    },
    Amount {
        slot: "specks-sway-speed",
        // For translators: the name of a slider: how quickly falling things swing to either side of their way.
        name: || t!("How fast they sway"),
        ends: (0, 100),
        unit: "%",
        get: |specks| i32::from(specks.sway.1.get()),
        set: |specks, at| specks.sway.1 = percent(at),
    },
    Amount {
        slot: "specks-spin",
        name: || t!("Turn in a second"),
        ends: (-360, 360),
        unit: "°",
        get: |specks| i32::from(specks.spin),
        set: |specks, at| specks.spin = saturating_i16(at),
    },
    Amount {
        slot: "specks-speed",
        // For translators: the name of a slider: how many pixels falling things go in a second.
        name: || t!("Speed in pixels a second"),
        ends: (0, 2000),
        unit: "",
        get: |specks| glint_model::num::saturating_i32(fast(specks.velocity).round()),
        set: |specks, at| {
            // The way that they go stays: those that stand still begin to fall.
            let (across, down) = specks.velocity;
            let (before, to) = (fast(specks.velocity), f64::from(at));
            specks.velocity = if before < 1. {
                (0, saturating_i16(to))
            } else {
                let part = |part: i16| saturating_i16((f64::from(part) / before * to).round());
                (part(across), part(down))
            };
        },
    },
];

/// How fast that is, in pixels a second.
fn fast((across, down): (i16, i16)) -> f64 {
    f64::from(across).hypot(f64::from(down))
}

/// The block.
pub(in crate::plugins::page) struct Specks {
    bench: Bench,
    /// The kind that is changed, by its number.
    chosen: usize,
    amounts: Vec<Dial>,
    choosing: Option<(Entity<Chooser>, Subscription)>,
    mixing: Option<(Entity<Mixer>, Subscription)>,
    /// Whether the pointer holds the end of the arrow.
    is_held: bool,
    round: Rc<Cell<Bounds<Pixels>>>,
    tip: FocusHandle,
    _heard: [Subscription; 2],
}

/// All that drifts over the window of the look.
fn all(cx: &App) -> &Emitters {
    &state::settings(cx).style.emitters
}

impl Specks {
    pub(super) fn new(bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let amounts = AMOUNTS.iter().map(|amount| {
            let ends = (amount.ends.0, amount.ends.0, amount.ends.1);
            let moved =
                |this: &mut Self, at: i32, cx: &mut Context<Self>| this.change(|specks| (amount.set)(specks, at), cx);
            slider(amount.slot, (amount.name)(), ends, amount.unit, moved, cx)
        });
        let amounts = amounts.collect();
        let heard = [
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, Self::shows),
        ];
        let mut this = Self {
            bench,
            chosen: 0,
            amounts,
            choosing: None,
            mixing: None,
            is_held: false,
            round: Rc::default(),
            tip: cx.focus_handle().tab_stop(true),
            _heard: heard,
        };
        this.shows(window, cx);
        this
    }

    /// The kind that is changed.
    fn specks(&self, cx: &App) -> Option<Emitter> {
        all(cx).get(self.chosen).cloned()
    }

    /// The look can be another: what is changed is what it has now.
    fn shows(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.chosen = self.chosen.min(all(cx).len().saturating_sub(1));
        self.stands(cx);
        cx.notify();
    }

    /// The sliders are where the specks have them.
    fn stands(&self, cx: &mut Context<Self>) {
        if let Some(specks) = self.specks(cx) {
            for (dial, amount) in self.amounts.iter().zip(&AMOUNTS) {
                dial.stands((amount.get)(&specks), cx);
            }
        }
    }

    /// Makes `change` to the kind that is changed.
    fn change(&mut self, change: impl FnOnce(&mut Emitter), cx: &mut Context<Self>) {
        let Some(before) = self.specks(cx) else {
            return;
        };
        let mut specks = before.clone();
        change(&mut specks);
        if specks == before {
            return;
        }
        let nth = self.chosen;
        self.bench.changes(
            |style| {
                style.emitters = style.emitters.with(|all| {
                    if let Some(slot) = all.get_mut(nth) {
                        *slot = specks;
                    }
                });
            },
            cx,
        );
        self.stands(cx);
        cx.notify();
    }

    /// The number of the kind that is changed.
    pub(super) const fn chosen(&self) -> usize {
        self.chosen
    }

    /// Another kind is the one that is changed.
    pub(super) fn choose(&mut self, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = nth;
        self.choosing = None;
        self.mixing = None;
        self.shows(window, cx);
    }

    /// One more kind, which is changed from now on.
    fn add(&mut self, specks: Emitter, window: &mut Window, cx: &mut Context<Self>) {
        let nth = all(cx).len();
        if nth < Emitters::MOST {
            self.bench
                .changes(|style| style.emitters = style.emitters.with(|all| all.push(specks)), cx);
            self.choose(nth, window, cx);
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nth = self.chosen;
        self.bench.changes(
            |style| {
                style.emitters = style.emitters.with(|all| {
                    if nth < all.len() {
                        all.remove(nth);
                    }
                });
            },
            cx,
        );
        self.choose(nth.saturating_sub(1), window, cx);
    }

    /// Opens what another picture is chosen in, or closes it.
    fn open_chooser(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing.take().is_none() {
            let chooser = cx.new(|cx| Chooser::new(false, window, cx));
            let heard = cx.subscribe(&chooser, |this, _, Chosen(motif): &Chosen, cx| {
                this.change(|specks| specks.draw = Mote::Motif(motif.clone()), cx);
            });
            self.choosing = Some((chooser, heard));
        }
        cx.notify();
    }

    /// Opens what a color of their own is mixed in, or closes it.
    fn mix(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mixing.take().is_none() {
            let own = self.specks(cx).and_then(|specks| own_color(&specks.inks));
            let color = own.unwrap_or_else(|| theme::as_color(theme::tokens(cx).primary));
            let mixer = cx.new(|cx| Mixer::new(t!("Another color"), color, window, cx));
            let heard = cx.subscribe(&mixer, |this, _, Mixed(color): &Mixed, cx| {
                let own = Ink::Is(*color);
                this.change(
                    |specks| {
                        let others = specks.inks.iter().filter(|ink| matches!(ink, Ink::Of(_)));
                        // Its own is the first, so that there is always room for it.
                        specks.inks = std::iter::once(own).chain(others).collect();
                    },
                    cx,
                );
            });
            self.mixing = Some((mixer, heard));
        }
        cx.notify();
    }

    /// The end of the arrow goes to where the pointer is.
    fn follows(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let bounds = self.round.get();
        if bounds.size.width <= Pixels::ZERO || bounds.size.height <= Pixels::ZERO {
            return;
        }
        let from = position - bounds.center();
        let across = f64::from(from.x / (bounds.size.width / 2.));
        let across = if i18n::is_rtl() { -across } else { across };
        let down = f64::from(from.y / (bounds.size.height / 2.));
        self.change(|specks| specks.velocity = specks::velocity((across, down)), cx);
    }

    fn grab(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if is_meant(("specks-wind", cx.entity_id()), event.click_count, window) {
            self.is_held = true;
            window.focus(&self.tip, cx);
            self.follows(event.position, cx);
            // The keyboard is on the end of the arrow, and stays there.
            window.prevent_default();
            cx.notify();
        }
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
        if std::mem::take(&mut self.is_held) {
            cx.notify();
        }
    }

    /// An arrow key with the keyboard on the end of the arrow has them go that way a little faster.
    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let far = if modifiers.shift { STRIDE } else { STEP };
        let towards = if i18n::is_rtl() { -far } else { far };
        let (across, down) = match event.keystroke.key.as_str() {
            "left" => (-towards, 0),
            "right" => (towards, 0),
            "up" => (0, -far),
            "down" => (0, far),
            _ => return,
        };
        let kept = |part: i16, by: i16| part.saturating_add(by).clamp(-Emitter::FASTEST, Emitter::FASTEST);
        self.change(
            |specks| specks.velocity = (kept(specks.velocity.0, across), kept(specks.velocity.1, down)),
            cx,
        );
        cx.stop_propagation();
    }

    /// A small picture of what specks are.
    pub(super) fn picture(specks: &Emitter, side: f32, cx: &App) -> AnyElement {
        let color = specks
            .inks
            .of(0)
            .map_or_else(|| theme::tokens(cx).primary, |ink| theme::ink(ink, cx));
        let high = space(side * 0.6).to_pixels(theme::rem_size(cx));
        match &specks.draw {
            Mote::Speck(Speck::Disk) => div().size(high * 0.6).rounded_full().bg(color).into_any_element(),
            Mote::Speck(Speck::Ring) => {
                let ring = div().size(high * 0.75).rounded_full();
                ring.border_2().border_color(color).into_any_element()
            }
            Mote::Speck(Speck::Streak) => {
                let streak = div().w(px(2.)).h(high).rounded_full();
                streak.bg(color).into_any_element()
            }
            Mote::Speck(Speck::Spark) => icon(IconName::Sparkle).size(high).text_color(color).into_any_element(),
            Mote::Motif(motif) => {
                let wide = art::wide(motif, high, cx);
                let high = if wide > high { high * (high / wide) } else { high };
                let drawn = art::motif(motif, high, art::Pose::UPRIGHT, color, cx);
                drawn.map_or_else(|| div().into_any_element(), |(drawn, _)| drawn)
            }
        }
    }

    /// What specks are called.
    pub(super) fn name(specks: &Emitter) -> SharedString {
        match &specks.draw {
            Mote::Speck(speck) => i18n::translate(speck.name()),
            Mote::Motif(motif) => motif.text().into(),
        }
    }

    /// The kinds there are, side by side.
    fn shelf(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (over, ring, on, off) = (t.accent, t.ring, t.primary, t.stroke);
        let worn: Vec<Emitter> = all(cx).to_vec();
        let tiles: Vec<AnyElement> = worn
            .iter()
            .enumerate()
            .map(|(nth, specks)| {
                let is_on = nth == self.chosen;
                div()
                    .id(("specks-kind", nth))
                    .role(Role::RadioButton)
                    .aria_label(Self::name(specks))
                    .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .tab_index(0)
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(space(SIDE))
                    .overflow_hidden()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(if is_on { on } else { off })
                    .cursor_pointer()
                    .hover(move |style| style.bg(over))
                    .focus_visible(move |style| style.border_color(ring))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(nth, window, cx)))
                    .child(Self::picture(specks, SIDE, cx))
                    .into_any_element()
            })
            .collect();
        let kinds = row_start()
            .id("specks-kinds")
            .role(Role::RadioGroup)
            .aria_label(t!("What drifts over the window"));
        kinds.flex_wrap().gap(space(1.5)).children(tiles).into_any_element()
    }

    /// Kinds to begin with, or to add.
    fn starts(cx: &mut Context<Self>) -> AnyElement {
        let is_full = all(cx).len() >= Emitters::MOST;
        let starts = Start::ALL.iter().map(|start| {
            let start = *start;
            widgets::button(
                &format!("specks-add-{}", start.slot()),
                i18n::translate(start.name()),
                None,
            )
            .disabled(is_full)
            .on_click(cx.listener(move |this, _, window, cx| this.add(start.emitter(), window, cx)))
        });
        let starts: Vec<_> = starts.collect();
        let starts = row_start().flex_wrap().gap(space(1.)).children(starts);
        under(t!("Add to it"), starts, cx).into_any_element()
    }

    /// The round with the arrow that says which way they go and how fast.
    fn wind(&self, specks: &Emitter, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (across, down) = specks::tip(specks.velocity);
        let across = if i18n::is_rtl() { -across } else { across };
        let has_keyboard = self.tip.is_focused(window) && window.last_input_was_keyboard();
        let color = t.primary;
        let follows = track::follows(self.round.clone(), self.is_held, Self::dragged, cx);
        let share = |part: f64| relative(nearest_f32(f64::midpoint(part, 1.)));
        let line = canvas(
            |_, _, _| (),
            move |bounds: Bounds<Pixels>, (), window, _| {
                let middle = bounds.center();
                let half = bounds.size.width / 2.;
                let end = middle + point(half * nearest_f32(across), half * nearest_f32(down));
                let mut path = PathBuilder::stroke(px(2.5));
                path.move_to(middle);
                path.line_to(end);
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        )
        .absolute()
        .inset_0();
        let (right, below) = specks.velocity;
        let said = t!(
            "{across} across and {down} down, in pixels a second",
            across = signed(right),
            down = signed(below)
        );
        let tip = div()
            .id("specks-tip")
            .role(Role::Slider)
            // For translators: the name of a handle: the end of an arrow that says where falling things go and how fast.
            .aria_label(t!("Where they go"))
            .aria_value(said)
            .test_support()
            .track_focus(&self.tip)
            .on_key_down(cx.listener(Self::key))
            .absolute()
            .left(share(across))
            .top(share(down))
            .ml(-TIP / 2.)
            .mt(-TIP / 2.)
            .size(TIP)
            .rounded_full()
            .border_2()
            .border_color(if has_keyboard { t.ring } else { white() })
            .bg(color)
            .shadow_md();
        let rings = [1., 0.5].map(|part: f32| {
            div()
                .absolute()
                .left(relative((1. - part) / 2.))
                .top(relative((1. - part) / 2.))
                .size(relative(part))
                .rounded_full()
                .border_1()
                .border_color(t.stroke)
        });
        let round = div()
            .id("specks-round")
            .test_support()
            .relative()
            .flex_none()
            .size(space(ROUND))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::grab))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.lets_go(cx)))
            .child(follows)
            .children(rings)
            .child(line)
            .child(tip);
        under(t!("Where they go"), div().p(TIP / 2.).child(round), cx).into_any_element()
    }

    /// The colors that they have, up to four.
    fn inks(&self, specks: &Emitter, cx: &mut Context<Self>) -> AnyElement {
        let inks = specks.inks;
        let is_full = inks.iter().count() >= Inks::MOST;
        let this = cx.weak_entity();
        let named = Tint::ALL.iter().map(|role| {
            let ink = Ink::Of(*role);
            (ink, i18n::translate(role.name()), theme::ink(ink, cx))
        });
        let choose = move |ink: Ink, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.change(
                    |specks| {
                        let has = specks.inks.iter().any(|other| other == ink);
                        let kept: Vec<Ink> = specks.inks.iter().filter(|other| *other != ink).collect();
                        let more = (!has && !is_full).then_some(ink);
                        specks.inks = kept.into_iter().chain(more).collect();
                    },
                    cx,
                );
            })
            .ok();
        };
        // For translators: a title over colors of which up to four can be chosen, for the things that fall over the window.
        let title = t!("Their colors, up to four");
        let is_on = move |ink: Ink| inks.iter().any(|other| other == ink);
        let choice = dots("specks-ink", title.clone(), Takes::Several, is_on, named, choose, cx);
        let own = widgets::button("specks-mix", t!("Another color"), Some(IconName::Palette))
            .selected(self.mixing.is_some() || own_color(&inks).is_some())
            .on_click(cx.listener(|this, _, window, cx| this.mix(window, cx)));
        let choice = col()
            .align_start()
            .gap(space(2.))
            .child(choice)
            .child(own)
            .children(self.mixing.as_ref().map(|(mixer, _)| mixer.clone()));
        under(title, choice, cx).into_any_element()
    }

    /// One of a few that a kind of specks has, with what puts it there.
    fn one_of<T: Copy + PartialEq + 'static>(
        slot: &'static str,
        title: SharedString,
        now: T,
        all: &[(T, &'static str)],
        put: fn(&mut Emitter, T),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.weak_entity();
        let all = all.iter().map(|(value, name)| (*value, i18n::translate(name)));
        let choose = move |value: T, _: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| this.change(|specks| put(specks, value), cx))
                .ok();
        };
        let choice = pills(slot, title.clone(), now, all, choose, cx);
        under(title, choice, cx).into_any_element()
    }

    /// All there is to choose about the kind that is changed.
    fn controls(&self, specks: &Emitter, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts = Vec::new();
        let speck = match specks.draw {
            Mote::Speck(speck) => Some(speck),
            Mote::Motif(_) => None,
        };
        let shapes: Vec<_> = Speck::ALL.iter().map(|speck| (Some(*speck), speck.name())).collect();
        // For translators: a title over choices: what the things are that fall over the window.
        let title = t!("What they are");
        let put = |specks: &mut Emitter, speck: Option<Speck>| {
            if let Some(speck) = speck {
                specks.draw = Mote::Speck(speck);
            }
        };
        parts.push(Self::one_of("specks-shape", title, speck, &shapes, put, cx));
        let other = widgets::button("specks-other", t!("Another picture"), None)
            .selected(self.choosing.is_some() || speck.is_none())
            .on_click(cx.listener(|this, _, window, cx| this.open_chooser(window, cx)));
        parts.push(other.into_any_element());
        parts.extend(
            self.choosing
                .as_ref()
                .map(|(chooser, _)| chooser.clone().into_any_element()),
        );
        let sliders: Vec<AnyElement> = self.amounts.iter().map(|dial| dial.draw(cx)).collect();
        let mut sliders = sliders.into_iter();
        let speed = sliders.next_back();
        let beside = col()
            .flex_1()
            .min_w(space(40.))
            .gap(space(2.5))
            .children(speed)
            .children(sliders.by_ref().take(3));
        let wind = row_start().w_full().flex_wrap().gap(space(5.));
        parts.push(
            wind.child(self.wind(specks, window, cx))
                .child(beside)
                .into_any_element(),
        );
        parts.push(self.inks(specks, cx));
        parts.extend(sliders);
        let from: Vec<_> = SpawnEdge::ALL.iter().map(|from| (*from, from.name())).collect();
        // For translators: a title over choices: from which side of the window things fall or rise.
        let title = t!("Where they come from");
        parts.push(Self::one_of(
            "specks-from",
            title,
            specks.from,
            &from,
            |specks, from| specks.from = from,
            cx,
        ));
        let life: Vec<_> = FadeCurve::ALL.iter().map(|life| (*life, life.name())).collect();
        // For translators: a title over choices: how falling things come and go on their way.
        let title = t!("On their way");
        parts.push(Self::one_of(
            "specks-life",
            title,
            specks.life,
            &life,
            |specks, life| specks.life = life,
            cx,
        ));
        let on: Vec<_> = StickOn::ALL.iter().map(|on| (*on, on.name())).collect();
        parts.push(Self::one_of(
            "specks-on",
            t!("Where in the window"),
            specks.on,
            &on,
            |specks, on| specks.on = on,
            cx,
        ));
        let mode: Vec<_> = ModeFilter::ALL.iter().map(|mode| (*mode, mode.name())).collect();
        // For translators: a title over choices: whether something is there in the light, in the dark or in both.
        let title = t!("When they are there");
        parts.push(Self::one_of(
            "specks-mode",
            title,
            specks.mode,
            &mode,
            |specks, mode| specks.mode = mode,
            cx,
        ));
        parts.push(Self::turns(specks, cx));
        parts
    }

    /// Whether they turn over and give light, and what is done with the kind as a whole.
    fn turns(specks: &Emitter, cx: &mut Context<Self>) -> AnyElement {
        let flag = |slot: &str, name: SharedString, is_on: bool| widgets::button(slot, name, None).selected(is_on);
        // For translators: a button that is on or off: things that fall turn over on their way, as leaves do.
        let tumble = flag("specks-tumble", t!("They turn over"), specks.tumble)
            .on_click(cx.listener(|this, _, _, cx| this.change(|specks| specks.tumble = !specks.tumble, cx)));
        // For translators: a button that is on or off: things that drift have a soft light round them.
        let halo = flag("specks-halo", t!("They give light"), specks.halo)
            .on_click(cx.listener(|this, _, _, cx| this.change(|specks| specks.halo = !specks.halo, cx)));
        let remove = widgets::quiet_button("specks-remove", t!("Take these away"))
            .icon(IconName::X)
            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)));
        let all = row_start().w_full().flex_wrap().gap(space(1.));
        all.children([tumble, halo]).child(remove).into_any_element()
    }
}

/// The color of their own that specks have.
fn own_color(inks: &Inks) -> Option<Color> {
    inks.iter().find_map(|ink| match ink {
        Ink::Is(color) => Some(color),
        Ink::Of(_) => None,
    })
}

/// A number with its sign, as the person has numbers written.
fn signed(number: i16) -> String {
    let said = format_count(saturating_usize(nearest_f64(number.unsigned_abs())));
    if number < 0 { format!("\u{2212}{said}") } else { said }
}

impl Render for Specks {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut parts = Vec::new();
        if let Some(specks) = self.specks(cx) {
            parts.push(self.shelf(cx));
            parts.extend(self.controls(&specks, window, cx));
        } else {
            let note = div()
                .text_size(theme::size::SM)
                .text_color(theme::tokens(cx).muted_foreground)
                .child(t!("Nothing drifts over the window yet."));
            parts.push(note.into_any_element());
        }
        parts.push(Self::starts(cx));
        col().w_full().align_start().gap(space(3.)).children(parts)
    }
}
