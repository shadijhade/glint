//! The kinds of places that a look is another in ([`look::Surface::Places`]): warmer among the music, with another scene
//! over the pictures. The one that is chosen is seen in the window at once, wherever that is.
//!
//! [`look::Surface::Places`]: glint_model::plugins::look::Surface::Places

use super::{Bench, Takes, dots, pills, under};
use crate::components::settings::mixer::{Mixed, Mixer};
use crate::components::settings::widgets;
use crate::components::style::paint::Paint;
use crate::kit::prelude::*;
use crate::theme;
use crate::{i18n, state, t};
use glint_model::style::craft::places;
use glint_model::style::{
    BackdropFx, BackdropPreset, BackdropSource, Color, Emitters, Fill, MoodOverride, PlaceKind, Scene, Weather,
};
use std::sync::Arc;

/// A color that a kind of place can have of its own.
#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Accent,
    Glow,
    Head,
}

impl Tone {
    const ALL: [Self; 3] = [Self::Accent, Self::Glow, Self::Head];

    /// The color of the look that it stands in the place of.
    const fn paint(self) -> Paint {
        match self {
            Self::Accent => Paint::Accent,
            Self::Glow => Paint::Glow,
            Self::Head => Paint::Head,
        }
    }

    const fn of(self, mood: &MoodOverride) -> Option<Fill> {
        match self {
            Self::Accent => mood.accent,
            Self::Glow => mood.glow,
            Self::Head => mood.head,
        }
    }

    const fn put(self, mood: &mut MoodOverride, fill: Option<Fill>) {
        match self {
            Self::Accent => mood.accent = fill,
            Self::Glow => mood.glow = fill,
            Self::Head => mood.head = fill,
        }
    }
}

/// What drifts over the window in a kind of place.
#[derive(Clone, Copy, PartialEq)]
enum Drift {
    /// What does everywhere.
    Everywhere,
    /// Nothing.
    None,
    /// What did everywhere when it was chosen, whatever does later.
    Own,
}

/// The block.
pub(in crate::plugins::page) struct Places {
    bench: Bench,
    chosen: Option<PlaceKind>,
    tone: Tone,
    mixer: Entity<Mixer>,
    _heard: [Subscription; 4],
}

/// What the look says for places of `kind`.
fn mood(kind: PlaceKind, cx: &App) -> MoodOverride {
    state::settings(cx).style.moods.of(kind).cloned().unwrap_or_default()
}

/// Has the window be seen as it is in places of `kind`, or as it is where it is.
fn seen_in(kind: Option<PlaceKind>, cx: &mut App) {
    let tried = theme::tried(cx);
    theme::tries(cx, theme::Tried { place: kind, ..tried });
}

impl Places {
    pub(super) fn new(bench: Bench, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mixer = cx.new(|cx| Mixer::new(t!("Color"), Color::BLACK, window, cx));
        let heard = [
            cx.subscribe(&mixer, |this, _, Mixed(color): &Mixed, cx| {
                let (tone, color) = (this.tone, *color);
                this.change(
                    |mood| {
                        // One that goes over to others keeps those.
                        let fill = tone.of(mood).map(|fill| fill.with_color(0, color));
                        tone.put(mood, Some(fill.unwrap_or_else(|| Fill::plain(color))));
                    },
                    cx,
                );
            }),
            cx.observe_global_in::<theme::GlintTheme>(window, |_, _, cx| cx.notify()),
            cx.observe_global_in::<state::UiState>(window, Self::shows),
            // The window is what it is where it is again once nobody looks at this.
            cx.on_release(|_, cx| seen_in(None, cx)),
        ];
        Self {
            bench,
            chosen: None,
            tone: Tone::Accent,
            mixer,
            _heard: heard,
        }
    }

    /// The color that `tone` has in places of `kind`: their own, or the look's.
    fn color(tone: Tone, kind: PlaceKind, cx: &App) -> Color {
        let palette = state::settings(cx).style.palette(theme::is_dark(cx));
        let own = tone.of(&mood(kind, cx)).or_else(|| tone.paint().chosen(palette));
        own.unwrap_or_else(|| tone.paint().now(cx)).first()
    }

    /// The look can be another: what is mixed is what it has now.
    fn shows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(kind) = self.chosen {
            let color = Self::color(self.tone, kind, cx);
            self.mixer.update(cx, |mixer, cx| mixer.show(color, window, cx));
        }
        cx.notify();
    }

    /// The kind that is changed is `kind`, or none where it was.
    fn choose(&mut self, kind: PlaceKind, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = (self.chosen != Some(kind)).then_some(kind);
        seen_in(self.chosen, cx);
        self.shows(window, cx);
    }

    /// Makes `change` to what is said for the kind that is changed.
    fn change(&mut self, change: impl FnOnce(&mut MoodOverride), cx: &mut Context<Self>) {
        let Some(kind) = self.chosen else {
            return;
        };
        let before = mood(kind, cx);
        let mut mood = before.clone();
        change(&mut mood);
        if mood != before {
            self.bench
                .changes(|style| style.moods = style.moods.with(kind, Some(mood)), cx);
            cx.notify();
        }
    }

    /// The kinds of places, each with the accent that it has of its own.
    fn kinds(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx);
        let (over, ring, on, off, ground) = (t.accent, t.ring, t.primary, t.stroke, t.selected);
        let each: Vec<AnyElement> = PlaceKind::ALL
            .iter()
            .enumerate()
            .map(|(nth, kind)| {
                let kind = *kind;
                let is_on = self.chosen == Some(kind);
                let own = mood(kind, cx);
                let color = own.accent.or(own.glow).or(own.head).map(Fill::first);
                let mark = (!own.is_empty()).then(|| {
                    let color = color.map_or(on, theme::of_color);
                    div().flex_none().size(space(2.5)).rounded_full().bg(color)
                });
                let name = i18n::translate(kind.name());
                div()
                    .id(("place-kind", nth))
                    .role(Role::RadioButton)
                    .aria_label(name.clone())
                    .aria_toggled(if is_on { Toggled::True } else { Toggled::False })
                    .test_support()
                    .tab_index(0)
                    .flex()
                    .items_center()
                    .gap(space(1.5))
                    .h(space(7.))
                    .px(space(2.5))
                    .rounded(theme::size::RADIUS)
                    .border_1()
                    .border_color(if is_on { on } else { off })
                    .text_size(theme::size::SM)
                    .cursor_pointer()
                    .when(is_on, |pill| pill.bg(ground))
                    .when(!is_on, |pill| pill.hover(move |style| style.bg(over)))
                    .focus_visible(move |style| style.border_color(ring))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(kind, window, cx)))
                    .children(mark)
                    .child(name)
                    .into_any_element()
            })
            .collect();
        let kinds = row_start()
            .id("place-kinds")
            .role(Role::RadioGroup)
            .aria_label(t!("Kinds of places"));
        kinds.flex_wrap().gap(space(1.)).children(each).into_any_element()
    }

    /// The colors that such places have.
    fn colors(&self, kind: PlaceKind, mood: &MoodOverride, cx: &mut Context<Self>) -> AnyElement {
        let each = Tone::ALL.map(|tone| {
            let color = theme::of_color(Self::color(tone, kind, cx));
            (tone, tone.paint().label(), color)
        });
        let (this, now) = (cx.weak_entity(), self.tone);
        let choose = move |tone: Tone, window: &mut Window, cx: &mut App| {
            this.update(cx, |this, cx| {
                this.tone = tone;
                this.shows(window, cx);
            })
            .ok();
        };
        let title = t!("Colors");
        let choice = dots(
            "place-tone",
            title.clone(),
            Takes::One,
            |tone| tone == now,
            each,
            choose,
            cx,
        );
        let forget = now.of(mood).is_some().then(|| {
            widgets::quiet_button("place-forget", t!("As everywhere"))
                .icon(IconName::RotateCcw)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(|mood| now.put(mood, None), cx);
                    this.shows(window, cx);
                }))
        });
        let name = div().text_size(theme::size::SM).child(now.paint().label());
        let controls = col()
            .w_full()
            .items_start()
            .gap(space(2.))
            .child(choice)
            .child(row_start().gap(space(2.)).child(name).children(forget))
            .child(self.mixer.clone());
        under(title, controls, cx).into_any_element()
    }

    /// One of a few that such places can have, or what is there everywhere.
    fn one_of<T: Clone + PartialEq + 'static>(
        slot: &'static str,
        title: SharedString,
        now: Option<&T>,
        all: Vec<(T, SharedString)>,
        put: fn(&mut MoodOverride, Option<T>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.weak_entity();
        let at = now.map(|now| all.iter().position(|(value, _)| value == now));
        // What is there but none of these is none of the pills.
        let chosen = at.map_or(0, |at| at.map_or(usize::MAX, |at| at + 1));
        let (values, names): (Vec<T>, Vec<SharedString>) = all.into_iter().unzip();
        let names = std::iter::once(t!("As everywhere")).chain(names).enumerate();
        let choose = move |nth: usize, _: &mut Window, cx: &mut App| {
            let value = nth.checked_sub(1).and_then(|nth| values.get(nth).cloned());
            this.update(cx, |this, cx| this.change(|mood| put(mood, value), cx))
                .ok();
        };
        let choice = pills(slot, title.clone(), chosen, names, choose, cx);
        under(title, choice, cx).into_any_element()
    }

    /// All there is to choose for such places.
    fn controls(&self, kind: PlaceKind, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mood = mood(kind, cx);
        let mut parts = vec![self.colors(kind, &mood, cx)];
        let scenes = Scene::ALL.iter().map(|scene| (*scene, i18n::translate(scene.name())));
        let put = |mood: &mut MoodOverride, scene| mood.scene = scene;
        parts.push(Self::one_of(
            "place-scene",
            t!("Scene"),
            mood.scene.as_ref(),
            scenes.collect(),
            put,
            cx,
        ));
        let weathers = Weather::ALL
            .iter()
            .map(|weather| (*weather, i18n::translate(weather.name())));
        let put = |mood: &mut MoodOverride, weather| mood.weather = weather;
        let title = t!("Weather");
        parts.push(Self::one_of(
            "place-weather",
            title,
            mood.weather.as_ref(),
            weathers.collect(),
            put,
            cx,
        ));
        let backdrops = BackdropPreset::ALL.iter().map(|preset| {
            let fx = BackdropFx::new(BackdropSource::Preset(*preset));
            (fx, i18n::translate(preset.name()))
        });
        let put = |mood: &mut MoodOverride, fx| mood.backdrop_fx = fx;
        let title = t!("Living backdrop");
        parts.push(Self::one_of(
            "place-backdrop",
            title,
            mood.backdrop_fx.as_ref(),
            backdrops.collect(),
            put,
            cx,
        ));
        // The drawings of the look, but for those that are another's side for one mode.
        let drawings = &state::settings(cx).style.drawings;
        let is_side = |name: &str| name.ends_with("-dark") || name.ends_with("-light");
        let names = drawings.iter().filter(|(name, _)| !is_side(name));
        let names: Vec<(Arc<str>, SharedString)> = names
            .map(|(name, _)| (Arc::from(name), SharedString::from(name.to_owned())))
            .collect();
        if !names.is_empty() {
            let put = |mood: &mut MoodOverride, name| mood.head_drawing = name;
            // For translators: a title over choices: which drawing is behind the large name of the folder.
            let title = t!("Drawing behind the header");
            parts.push(Self::one_of(
                "place-drawing",
                title,
                mood.head_drawing.as_ref(),
                names,
                put,
                cx,
            ));
        }
        parts.push(Self::drift(&mood, cx));
        let remove = widgets::quiet_button("place-remove", t!("The same as everywhere"))
            .icon(IconName::X)
            .on_click(cx.listener(|this, _, window, cx| {
                this.change(|mood| *mood = MoodOverride::default(), cx);
                this.shows(window, cx);
            }));
        parts.push(remove.into_any_element());
        parts
    }

    /// What drifts over the window in such places.
    fn drift(mood: &MoodOverride, cx: &mut Context<Self>) -> AnyElement {
        let now = match &mood.emitters {
            None => Drift::Everywhere,
            Some(specks) if specks.is_empty() => Drift::None,
            Some(_) => Drift::Own,
        };
        let has = !state::settings(cx).style.emitters.is_empty() || now == Drift::Own;
        let all = [(Drift::Everywhere, t!("As everywhere")), (Drift::None, t!("Nothing"))];
        // For translators: a choice for what drifts over the window in some places: what drifts everywhere now is
        // kept for them, whatever drifts elsewhere later.
        let own = has.then(|| (Drift::Own, t!("What drifts there now")));
        let this = cx.weak_entity();
        let choose = move |drift: Drift, _: &mut Window, cx: &mut App| {
            let worn = state::settings(cx).style.emitters.clone();
            this.update(cx, |this, cx| {
                this.change(
                    |mood| {
                        mood.emitters = match drift {
                            Drift::Everywhere => None,
                            Drift::None => Some(Emitters::default()),
                            Drift::Own => mood.emitters.take().filter(|specks| !specks.is_empty()).or(Some(worn)),
                        };
                    },
                    cx,
                );
            })
            .ok();
        };
        let title = t!("What drifts over the window");
        let choice = pills(
            "place-drift",
            title.clone(),
            now,
            all.into_iter().chain(own),
            choose,
            cx,
        );
        under(title, choice, cx).into_any_element()
    }
}

impl Render for Places {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = theme::tokens(cx).muted_foreground;
        let note = |text: SharedString| {
            div()
                .text_size(theme::size::SM)
                .text_color(muted)
                .child(text)
                .into_any_element()
        };
        let mut parts = vec![self.kinds(cx)];
        match self.chosen {
            None => parts.push(note(t!(
                "The look can be another in each kind of place. Choose one to see the window as it is there."
            ))),
            Some(kind) if mood(kind, cx).is_empty() => {
                let begin = widgets::button("place-begin", t!("Give it a look of its own"), Some(IconName::Plus))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let accent = Paint::Accent.now(cx).first();
                        this.change(|mood| *mood = places::begun(kind, accent), cx);
                        this.shows(window, cx);
                    }));
                parts.push(note(t!("It looks there as it does everywhere.")));
                parts.push(begin.into_any_element());
            }
            Some(kind) => parts.extend(self.controls(kind, cx)),
        }
        col().w_full().items_start().gap(space(3.)).children(parts)
    }
}
