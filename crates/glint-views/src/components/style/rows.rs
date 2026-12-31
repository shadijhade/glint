//! A [`Group`] of knobs as it is drawn, in Settings and on a plugin's page: a row for each, with what it opens under it.

use super::choose::{Chooser, Chosen};
use super::knobs::{self, Group, Kind, Knob, Own, Pick, Shown, eighth};
use super::own;
use super::paint::Paint;
use super::samples::Sample;
use crate::components::settings::level::Level;
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets::{self, setting_row, stacked_row};
use crate::kit::prelude::*;
use crate::theme::{self, Ground};
use crate::{art, i18n, state, t};
use glint_model::store::Settings;
use glint_model::style::{
    self, Bar, BarPart, Color, Drawings, Fill, HeadCover, Ink, Motif, Pattern, Role as Tint, Scene,
};
use std::collections::HashMap;

/// The color that is being mixed, under its row.
struct Open {
    paint: Paint,
    /// It is the one the color goes over to.
    second: bool,
    mixer: Entity<Mixer>,
    _heard: Subscription,
}

/// Knobs on a card.
pub(crate) struct Knobs {
    group: Group,
    /// There is no room for hints: they are in the names' tooltips.
    narrow: bool,
    levels: HashMap<&'static str, Entity<Level>>,
    open: Option<Open>,
    /// What is being chosen from Glint's drawings, under its row.
    choosing: Option<(Own, Entity<Chooser>, Subscription)>,
    /// The mode the colors are chosen for.
    dark: bool,
    _settings: Subscription,
}

impl Knobs {
    pub(crate) fn new(group: impl Into<Group>, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let group = group.into();
        let levels = group.knobs.iter().filter_map(|knob| {
            let Kind::Level { get, set } = knob.kind else {
                return None;
            };
            Some((knob.slot, cx.new(|cx| Level::new(knob.slot, knob.name, get, set, cx))))
        });
        Self {
            narrow,
            levels: levels.collect(),
            group,
            open: None,
            choosing: None,
            dark: theme::is_dark(cx),
            _settings: cx.observe_global_in::<theme::GlintTheme>(window, Self::follow),
        }
    }

    /// Follows a change of the colors from elsewhere: a reset, a theme, the other mode.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dark = theme::is_dark(cx);
        if self.dark != dark {
            self.dark = dark;
            self.open = None;
        }
        if let Some(open) = &self.open {
            // One that is chosen is as it was chosen, though the window may draw it a little otherwise to be read.
            let fill = open.paint.now(cx);
            let color = if open.second {
                fill.second().unwrap_or_else(|| fill.first())
            } else {
                fill.first()
            };
            open.mixer.update(cx, |mixer, cx| mixer.show(color, window, cx));
        }
        cx.notify();
    }

    /// Opens the mixer under `paint`'s row, or closes it.
    fn toggle(&mut self, paint: Paint, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.take().is_none_or(|open| open.paint != paint) {
            self.mix(paint, false, window, cx);
        }
        cx.notify();
    }

    /// Opens the mixer on `paint`, or on the color it goes over to.
    fn mix(&mut self, paint: Paint, second: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fill = paint.now(cx);
        let color = if second {
            fill.second().unwrap_or_else(|| fill.first())
        } else {
            fill.first()
        };
        let mixer = cx.new(|cx| Mixer::new(paint.label(), color, window, cx));
        let heard = cx.subscribe(&mixer, move |_, _, Mixed(color): &Mixed, cx| {
            Self::put(paint, second, *color, cx);
        });
        self.open = Some(Open {
            paint,
            second,
            mixer,
            _heard: heard,
        });
        cx.notify();
    }

    /// Chooses `color` for `paint`, or for what it goes over to.
    fn put(paint: Paint, second: bool, color: Color, cx: &mut App) {
        let chosen = paint.chosen(state::settings(cx).style.palette(theme::is_dark(cx)));
        let fill = match (second, chosen) {
            (false, Some(fill)) => fill.with_first(color),
            (false, None) => Fill::plain(color),
            (true, _) => paint.now(cx).with_second(Some(color)),
        };
        paint.put(Some(fill), cx);
    }

    /// Whether there is anything to choose with `knob` now: a pattern has no strength where there is no pattern.
    fn applies(knob: &Knob, s: &Settings, dark: bool, cx: &App) -> bool {
        let style = &s.style;
        match knob.slot {
            "pattern-strength" | "color-pattern" => style.texture_in(dark).pattern != Pattern::None,
            "scene-strength" => style.scene_in(dark).scene != Scene::None,
            "weather-strength" | "color-weather" => style.sky_in(dark).weather != style::Weather::None,
            "color-card" => style.rows == style::Rows::Cards || style.tiles != style::Tiles::Plain,
            // Glint's own scenes are the same either way, but for who draws one or sticks something on.
            "mirrors" => {
                let mut drawn = [Drawings::SCENE, Drawings::HEAD].into_iter();
                drawn.any(|name| style.drawings.in_mode(name, dark).is_some()) || !style.stickers.is_empty()
            }
            "color-glow" => style.glow.from == style::GlowFrom::Own,
            // All of it is seen where the window has no color of its own.
            "desktop" => theme::backdrop_on(cx) && style.palette(dark).window.is_some(),
            "color-accent" => style.accent == style::AccentFrom::Own,
            "backdrop-strength" | "backdrop-speed" | "backdrop-scale" => style.backdrop.is_some(),
            // What glass is like is chosen where something is made of it.
            "glass-edge" | "glass-finish" | "glass-light" => {
                style.glass.on != style::GlassOn::None || !style.materials.is_empty()
            }
            slot if slot.starts_with("head-") && slot != "head-size" => style.head.size != style::HeadSize::Hidden,
            _ => true,
        }
    }

    fn hint(&self, knob: &Knob) -> Option<SharedString> {
        knob.hint().filter(|_| !self.narrow)
    }

    /// The rows of `knob`.
    fn row(&self, knob: &'static Knob, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        match &knob.kind {
            Kind::Pick(pick) => self.pick(knob, pick, s, t, cx),
            Kind::Flag { get, set } => {
                let set = *set;
                widgets::switch_row(
                    knob.slot,
                    knob.name(),
                    self.hint(knob),
                    get(s),
                    false,
                    move |on, _, cx| state::update(cx, |s| set(s, on)),
                    t,
                )
                .into_any_element()
            }
            Kind::Level { .. } => {
                let level = self.levels.get(knob.slot).cloned();
                let level = level.map(IntoElement::into_any_element);
                setting_row(knob.name(), self.hint(knob), level.into_iter().collect(), t)
            }
            Kind::Paint(paint) => self.paint(*paint, s, t, cx),
            Kind::Own(own) => self.own(*own, knob, s, t, cx),
        }
    }

    fn pick(
        &self,
        knob: &'static Knob,
        pick: &'static Pick,
        s: &Settings,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.dark;
        let names = (pick.names)();
        let current = (pick.get)(s, dark);
        match pick.shown {
            Shown::Words => {
                let control = widgets::segmented(
                    knob.slot,
                    knob.name(),
                    &current,
                    names.into_iter().enumerate().collect(),
                    move |nth, _, cx| state::update(cx, |s| (pick.set)(s, dark, nth)),
                    cx,
                );
                let row = setting_row(knob.name(), self.hint(knob), vec![control], t);
                if knob.slot != "head-cover" || s.style.head.cover != HeadCover::Scene {
                    return row;
                }
                // The scene, or a drawing for the header alone.
                let name = if s.style.drawings.get(Drawings::of_mode(Drawings::HEAD, dark)).is_some() {
                    Drawings::of_mode(Drawings::HEAD, dark)
                } else {
                    Drawings::HEAD
                };
                col()
                    .child(row)
                    .child(own::row(name, true, s, t, cx))
                    .into_any_element()
            }
            Shown::Pictures(sample) => {
                let pictures = self.pictures(knob, pick, (sample, names, current), t, cx);
                let drawing = own_drawing(knob, s, dark).filter(|_| current + 1 == (pick.names)().len());
                let row = if knob.name() == self.group.title() && self.hint(knob).is_none() {
                    // The title right over it says it already.
                    div().px(space(4.)).py(space(4.)).child(pictures).into_any_element()
                } else if sample.is_named() {
                    stacked_row(knob.name(), self.hint(knob), pictures, t)
                } else {
                    setting_row(knob.name(), self.hint(knob), vec![pictures], t)
                };
                col()
                    .child(row)
                    .children(drawing.map(|name| own::row(name, false, s, t, cx)))
                    .into_any_element()
            }
        }
    }

    /// The options as pictures, side by side.
    fn pictures(
        &self,
        knob: &'static Knob,
        pick: &'static Pick,
        (sample, names, current): (Sample, Vec<SharedString>, usize),
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.dark;
        let (wide, high) = sample.room();
        let room = size(space(wide), space(high)).map(|side| side.to_pixels(theme::rem_size(cx)));
        let (ring, stroke, primary) = (t.ring, t.stroke, t.primary);
        let mut options = Vec::new();
        for (nth, name) in names.into_iter().enumerate() {
            let on = nth == current;
            let picture = div()
                .relative()
                .flex_none()
                .w(space(wide))
                .h(space(high))
                .rounded(theme::size::RADIUS)
                .overflow_hidden()
                .child(sample.draw(nth, room, cx))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(theme::size::RADIUS)
                        .border_1()
                        .border_color(if on { primary } else { t.border })
                        .when(on, Styled::border_2),
                );
            let label = sample.is_named().then(|| {
                div()
                    .w_full()
                    .text_size(theme::size::XXS)
                    .text_color(if on { t.foreground } else { t.muted_foreground })
                    .text_center()
                    .truncate()
                    .child(name.clone())
            });
            let tip = name.clone();
            options.push(
                col()
                    .id(widgets::id(&["settings-choice", knob.slot, &nth.to_string()]))
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .tab_index(0)
                    .flex_none()
                    .w(space(wide))
                    .gap(space(1.))
                    .rounded(theme::size::RADIUS)
                    .cursor_pointer()
                    .when(!on, |option| option.hover(move |style| style.bg(stroke.opacity(0.4))))
                    .focus_visible(move |style| style.border_1().border_color(ring))
                    .when(!sample.is_named(), |option| {
                        option.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                    })
                    .on_click(cx.listener(move |_, _, window, cx| Self::choose(knob, pick, dark, nth, window, cx)))
                    .child(picture)
                    .children(label),
            );
        }
        row_start()
            .id(widgets::id(&["settings-choice", knob.slot]))
            .role(Role::RadioGroup)
            .aria_label(knob.name())
            .test_support()
            .flex_wrap()
            .items_start()
            .gap(space(if sample.is_named() { 2. } else { 1. }))
            .children(options)
            .into_any_element()
    }

    /// Chooses option `nth`. One that is a drawing of one's own asks for it, where the theme has none.
    fn choose(knob: &Knob, pick: &Pick, dark: bool, nth: usize, window: &mut Window, cx: &mut Context<Self>) {
        let set = pick.set;
        let is_own = nth + 1 == (pick.names)().len();
        let missing = own_drawing(knob, state::settings(cx), dark).filter(|name| {
            let drawings = &state::settings(cx).style.drawings;
            is_own && own::names_of(name).all(|name| drawings.get(name).is_none())
        });
        match missing {
            Some(name) => own::ask(name, window, cx, move |s| set(s, dark, nth)),
            None => state::update(cx, |s| set(s, dark, nth)),
        }
    }

    /// A color's row, and the mixer under it while it is open.
    fn paint(&self, paint: Paint, s: &Settings, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let chosen = paint.chosen(s.style.palette(self.dark));
        let fill = chosen.unwrap_or_else(|| paint.shown(cx));
        let open = self.open.as_ref().filter(|open| open.paint == paint);
        let label = paint.label();
        let says = match chosen {
            None => t!("Automatic"),
            Some(fill) if fill.second().is_some() => t!("Two colors"),
            Some(fill) => SharedString::from(fill.first().hex()),
        };
        let ring = t.ring;
        let reset = chosen.map(|_| {
            let name = t!("Reset {name}", name = label);
            widgets::icon_button(&format!("{}-reset", paint.slot()), IconName::RotateCcw, name)
                .on_click(move |_, _, cx| paint.put(None, cx))
                .into_any_element()
        });
        let over = t.accent;
        let swatch = row_start()
            .id(widgets::id(&["settings", paint.slot()]))
            .role(Role::Button)
            .aria_label(SharedString::from(format!("{label}: {says}")))
            .aria_expanded(open.is_some())
            .test_support()
            .tab_index(0)
            .gap(space(if self.narrow { 3. } else { 2. }))
            .px(space(2.))
            .rounded(theme::size::RADIUS)
            .border_1()
            .cursor_pointer()
            .hover(move |style| style.bg(over))
            .focus_visible(move |style| style.border_color(ring))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle(paint, window, cx)));
        let dot = dot(Ground::from(fill), t);
        let says = div()
            .text_start()
            .text_size(theme::size::XS)
            .text_color(if chosen.is_some() {
                t.foreground
            } else {
                t.muted_foreground
            })
            .child(says);
        let row = if self.narrow {
            // The whole line opens the mixer.
            let line = swatch
                .flex_1()
                .min_w_0()
                .h(space(9.))
                .border_color(transparent_black())
                .child(dot.size(space(5.)))
                .child(div().flex_1().min_w_0().truncate().text_start().child(label))
                .child(says.flex_none());
            row_start()
                .w_full()
                .px(space(2.))
                .py(px(2.))
                .gap(space(1.))
                .child(line)
                .children(reset)
                .into_any_element()
        } else {
            let swatch = swatch
                .flex_none()
                .h(space(7.))
                .border_color(t.border)
                .child(dot.size(space(4.)))
                .child(says.min_w(space(17.)))
                .into_any_element();
            setting_row(label, paint.hint(), reset.into_iter().chain([swatch]).collect(), t)
        };
        let mixer = open.map(|open| Self::mixer(open, fill, t, cx));
        col().child(row).children(mixer).into_any_element()
    }

    /// The mixer, and beside it what else a color can be.
    fn mixer(open: &Open, fill: Fill, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (paint, on_second) = (open.paint, open.second);
        let mut more = vec![part(
            t!("Colors of this theme"),
            Self::theme_colors(paint, on_second, t, cx),
            t,
        )];
        if paint.blends() {
            more.insert(
                0,
                part(
                    t!("One color, or from one to another"),
                    Self::ends(open, fill, t, cx),
                    t,
                ),
            );
            if fill.second().is_some() {
                more.insert(1, part(t!("Which way"), Self::ways(paint, fill, t, cx), t));
            }
        }
        row_start()
            .items_start()
            .flex_wrap()
            .gap(space(5.))
            .px(space(4.))
            .pt(space(1.))
            .pb(space(4.))
            .child(open.mixer.clone())
            .child(col().flex_1().min_w(space(52.)).gap(space(3.5)).children(more))
            .into_any_element()
    }

    /// The color and the one it goes over to, the one that is being mixed marked, and what adds or takes the second.
    fn ends(open: &Open, fill: Fill, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (paint, on_second) = (open.paint, open.second);
        let end = |second: bool, color: Color, name: SharedString| {
            let on = second == on_second;
            let ring = if on { t.primary } else { transparent_black() };
            let focus = t.ring;
            div()
                .id(if second { "look-end-second" } else { "look-end-first" })
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .test_support()
                .tab_index(0)
                .p(px(2.))
                .rounded_full()
                .border_2()
                .border_color(ring)
                .cursor_pointer()
                .focus_visible(move |style| style.border_color(focus))
                .on_click(cx.listener(move |this, _, window, cx| this.mix(paint, second, window, cx)))
                .child(dot(Ground::plain(theme::of_color(color)), t).size(space(5.)))
        };
        let first = end(false, fill.first(), t!("The first color"));
        let row = row_start().gap(space(1.5)).child(first);
        let row = match fill.second() {
            Some(second) => row
                .child(div().w(space(8.)).h(px(4.)).rounded_full().bg(linear_gradient(
                    if i18n::is_rtl() { 270. } else { 90. },
                    linear_color_stop(theme::of_color(fill.first()), 0.),
                    linear_color_stop(theme::of_color(second), 1.),
                )))
                .child(end(true, second, t!("The second color")))
                .child(
                    widgets::icon_button("end-remove", IconName::X, t!("One color")).on_click(cx.listener(
                        move |this, _, window, cx| {
                            paint.put(Some(Fill::plain(fill.first())), cx);
                            this.mix(paint, false, window, cx);
                        },
                    )),
                ),
            None => row.child(
                widgets::quiet_button("end-add", t!("Add a second color"))
                    .icon(IconName::Plus)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let second = beside(fill.first());
                        let fill = Fill::plain(fill.first()).with_second(Some(second));
                        paint.put(Some(fill), cx);
                        this.mix(paint, true, window, cx);
                    })),
            ),
        };
        row.into_any_element()
    }

    /// The eight ways a color goes over to another, by the way an arrow points, clockwise from up.
    fn ways(paint: Paint, fill: Fill, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (on_ground, on_text) = (t.selected, t.primary);
        let ring = t.ring;
        row_start()
            .flex_wrap()
            .gap(px(2.))
            .children((0..8).map(|nth| {
                let angle = eighth(nth);
                let on = fill.angle() == angle;
                div()
                    .id(widgets::id(&["look-way", &nth.to_string()]))
                    .role(Role::RadioButton)
                    .aria_label(t!("{n}°", n = angle))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(space(6.))
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(transparent_black())
                    .cursor_pointer()
                    .when(on, |button| button.bg(on_ground).text_color(on_text))
                    .hover(move |style| style.bg(on_ground))
                    .focus_visible(move |style| style.border_color(ring))
                    .on_click(cx.listener(move |_, _, _, cx| paint.put(Some(fill.with_angle(angle)), cx)))
                    // The same arrow for all of them: those that are drawn for a corner have other lines.
                    .child(
                        icon(IconName::ArrowUp)
                            .rotate(radians(f32::from(angle).to_radians()))
                            .size_4(),
                    )
            }))
            .into_any_element()
    }

    /// The colors the theme has already, each to be taken in one press: what goes together is made of few.
    fn theme_colors(paint: Paint, second: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mut colors: Vec<(SharedString, Color)> = Vec::new();
        for role in Tint::ALL {
            let color = theme::as_color(theme::ink(Ink::Of(*role), cx));
            if !colors.iter().any(|(_, other)| *other == color) {
                colors.push((i18n::translate(role.name()), color));
            }
        }
        let ring = t.ring;
        row_start()
            .flex_wrap()
            .gap(space(1.))
            .children(colors.into_iter().enumerate().map(|(nth, (name, color))| {
                let tip = name.clone();
                div()
                    .id(widgets::id(&["look-color", &nth.to_string()]))
                    .role(Role::Button)
                    .aria_label(name)
                    .test_support()
                    .tab_index(0)
                    .p(px(1.))
                    .rounded_full()
                    .border_1()
                    .border_color(transparent_black())
                    .cursor_pointer()
                    .hover(move |style| style.border_color(ring))
                    .focus_visible(move |style| style.border_color(ring))
                    .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
                    .on_click(cx.listener(move |_, _, _, cx| Self::put(paint, second, color, cx)))
                    .child(dot(Ground::plain(theme::of_color(color)), t).size(space(4.5)))
            }))
            .into_any_element()
    }

    fn own(
        &self,
        own: Own,
        knob: &'static Knob,
        s: &Settings,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let dark = self.dark;
        match own {
            Own::BarParts => stacked_row(knob.name(), self.hint(knob), bar_parts(s.style.bar), t),
            Own::TwoSkies => widgets::switch_row(
                knob.slot,
                knob.name(),
                self.hint(knob),
                knobs::has_two_skies(s),
                false,
                move |on, _, cx| state::update(cx, |s| knobs::set_two_skies(s, on, dark)),
                t,
            )
            .into_any_element(),
            Own::Emblem => self.motif(own, knob, s.style.emblem.as_ref(), t, cx),
            Own::FolderSign => self.motif(own, knob, s.style.folder_sign.as_ref(), t, cx),
        }
    }

    /// One of Glint's drawings, or a sign, a word or a drawing of one's own.
    fn motif(
        &self,
        own: Own,
        knob: &'static Knob,
        now: Option<&Motif>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let choosing = self.choosing.as_ref().filter(|(of, ..)| *of == own);
        let mut controls = Vec::new();
        if let Some(motif) = now {
            let drawn = if own == Own::FolderSign {
                art::motif_on_folders(motif, px(22.), t.primary, cx)
            } else {
                art::motif(motif, px(22.), art::Pose::UPRIGHT, t.primary, cx)
            };
            let drawn = drawn.map(|(drawn, _)| drawn);
            controls.push(row_start().h(space(6.)).children(drawn).into_any_element());
            let name = t!("Reset {name}", name = knob.name());
            controls.push(
                widgets::icon_button(&format!("{}-reset", knob.slot), IconName::RotateCcw, name)
                    .on_click(move |_, _, cx| state::update(cx, |s| set_motif(own, None, s)))
                    .into_any_element(),
            );
        }
        controls.push(
            widgets::button(knob.slot, t!("Choose"), None)
                .selected(choosing.is_some())
                .on_click(cx.listener(move |this, _, window, cx| this.choose_motif(own, window, cx)))
                .into_any_element(),
        );
        let row = setting_row(knob.name(), self.hint(knob), controls, t);
        let chooser = choosing.map(|(_, chooser, _)| div().px(space(4.)).pb(space(4.)).child(chooser.clone()));
        col().child(row).children(chooser).into_any_element()
    }

    /// Opens what a motif is chosen in, or closes it.
    fn choose_motif(&mut self, own: Own, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing.take().is_none_or(|(open, ..)| open != own) {
            let chooser = cx.new(|cx| Chooser::new(own == Own::FolderSign, window, cx));
            let heard = cx.subscribe(&chooser, move |_, _, Chosen(motif): &Chosen, cx| {
                let motif = motif.clone();
                state::update(cx, |s| set_motif(own, Some(motif), s));
            });
            self.choosing = Some((own, chooser, heard));
        }
        cx.notify();
    }
}

fn set_motif(own: Own, motif: Option<Motif>, s: &mut Settings) {
    match own {
        Own::Emblem => s.style.emblem = motif,
        Own::FolderSign => s.style.folder_sign = motif,
        Own::BarParts | Own::TwoSkies => {}
    }
}

/// What the theme's own drawing for the last option of `knob` is called, where that option is one.
fn own_drawing(knob: &Knob, s: &Settings, dark: bool) -> Option<&'static str> {
    let has_one = |name: &str| s.style.drawings.get(name).is_some();
    let of_mode = |both: &'static str, own: &'static str, two: bool| {
        if has_one(own) || (two && has_one(both)) {
            own
        } else {
            both
        }
    };
    let palette = s.style.palette(dark);
    match (knob.slot, dark) {
        ("scene-kind", true) => Some(of_mode("scene", "scene-dark", palette.scene.is_some())),
        ("scene-kind", false) => Some(of_mode("scene", "scene-light", palette.scene.is_some())),
        ("pattern-kind", true) => Some(of_mode("pattern", "pattern-dark", palette.pattern.is_some())),
        ("pattern-kind", false) => Some(of_mode("pattern", "pattern-light", palette.pattern.is_some())),
        _ => None,
    }
}

/// A color a little on from `first`, to begin with where a second one is added: darker, or lighter where it is dark.
fn beside(first: Color) -> Color {
    let end = if first.is_dark() { Color::WHITE } else { Color::BLACK };
    first.toward(end, 0.28)
}

/// A round swatch.
fn dot(ground: Ground, t: &theme::Tokens) -> Div {
    div()
        .flex_none()
        .rounded_full()
        .bg(ground)
        .border_1()
        .border_color(t.foreground.opacity(0.2))
}

/// `controls` under what they are for.
fn part(title: SharedString, controls: AnyElement, t: &theme::Tokens) -> AnyElement {
    col()
        .align_start()
        .gap(space(1.))
        .child(
            div()
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(title),
        )
        .child(controls)
        .into_any_element()
}

/// The parts of the toolbar, each on or off.
fn bar_parts(bar: Bar) -> AnyElement {
    row_start()
        .w_full()
        .flex_wrap()
        .gap(space(1.5))
        .children(BarPart::ALL.iter().map(|&part| {
            let shown = !bar.hides.has(part);
            let slot = format!("bar-part-{}", part.slot());
            let sign = if shown { IconName::Check } else { IconName::Plus };
            widgets::button(&slot, i18n::translate(part.name()), Some(sign))
                .selected(shown)
                .on_click(move |_, _, cx| {
                    state::update(cx, |s| s.style.bar.hides = s.style.bar.hides.with(part, shown));
                })
        }))
        .into_any_element()
}

impl Render for Knobs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let s = state::settings(cx).clone();
        let (group, dark) = (self.group.clone(), self.dark);
        let applies = |knob: &&Knob| Self::applies(knob, &s, dark, cx);
        let knobs: Vec<&Knob> = group.knobs.iter().copied().filter(applies).collect();
        let rows = knobs.into_iter().map(|knob| self.row(knob, &s, &t, cx)).collect();
        if !group.has_title() {
            return widgets::card(rows, &t).into_any_element();
        }
        let slot = group.slot;
        let title = match (slot, dark) {
            // Each mode has colors of its own, and these are the ones of the mode that is on.
            ("colors", true) => t!("Colors of the dark theme"),
            ("colors", false) => t!("Colors of the light theme"),
            _ => group.title(),
        };
        let reset = group.is_changed(&s, dark).then(|| {
            widgets::quiet_button(&format!("{slot}-reset"), t!("Reset"))
                .on_click(move |_, _, cx| state::update(cx, |s| group.reset(s, dark)))
                .into_any_element()
        });
        widgets::section(slot, title, reset, rows, &t)
    }
}
