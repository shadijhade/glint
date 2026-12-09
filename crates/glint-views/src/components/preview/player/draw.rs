//! Drawing the player: the picture or the cover, the waveform, the seek bar, the time, the volume and the speed.

use super::engine::{Kind, clock, speed_label};
use super::{
    NARROW, Phase, Playback, PlayerView, SEEK_BIG, SEEK_SMALL, SeekBack10, SeekForward10, SeekLeft, SeekRight, ToEnd,
    ToStart, ToggleMute, TogglePlay, VOLUME_STEP, VolumeDown, VolumeLeft, VolumeRight, VolumeUp, wave,
};
use crate::components::preview::picture::{measuring, release_retired};
use crate::components::preview::states::centered;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::file_types::{kind_of, type_label};
use gpui_kit::{ClickEvent, MouseButton, MouseMoveEvent, ObjectFit, Pixels, canvas, img};
use std::cell::Cell;
use std::rc::Rc;

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_retired(window);
        let t = theme::tokens(cx).clone();
        let narrow = self.kind == Kind::Audio;
        match &self.phase {
            Phase::Extracting => return self.waiting_card.clone().into_any_element(),
            Phase::Cant(card) => return centered(cx).p(space(3.)).child(card.clone()).into_any_element(),
            Phase::Failed(note) => {
                let note = note.clone();
                return crate::components::preview::states::big_icon(&self.entry, Some(note), None, cx)
                    .into_any_element();
            }
            Phase::Playing => {}
        }
        self.ask_for_frames(window.scale_factor());
        let name = self.entry.name.clone();
        let label = if narrow {
            t!("Recording: {name}", name = name)
        } else {
            t!("Video: {name}", name = name)
        };
        let top: AnyElement = if narrow {
            self.cover_view(&t, window, cx)
        } else {
            self.video_view(&t, window, cx)
        };
        let controls = self.controls(&t, narrow, window, cx);
        let wave = (narrow && self.local).then(|| self.wave_view(&t, window, cx)).flatten();
        col()
            .id("player")
            .role(Role::Group)
            .aria_label(label)
            .test_support()
            .size_full()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(space(3.))
            .p(space(if narrow { 6. } else { 3. }))
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
            .on_action(cx.listener(|this, _: &TogglePlay, _, cx| this.toggle_play(cx)))
            .on_action(cx.listener(|this, _: &SeekLeft, _, cx| {
                this.seek_by(if i18n::is_rtl() { SEEK_SMALL } else { -SEEK_SMALL }, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekRight, _, cx| {
                this.seek_by(if i18n::is_rtl() { -SEEK_SMALL } else { SEEK_SMALL }, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekBack10, _, cx| this.seek_by(-SEEK_BIG, cx)))
            .on_action(cx.listener(|this, _: &SeekForward10, _, cx| this.seek_by(SEEK_BIG, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.set_volume(this.volume.level + VOLUME_STEP, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.set_volume(this.volume.level - VOLUME_STEP, cx)))
            .on_action(cx.listener(|this, _: &VolumeLeft, _, cx| {
                let step = if i18n::is_rtl() { VOLUME_STEP } else { -VOLUME_STEP };
                this.set_volume(this.volume.level + step, cx);
            }))
            .on_action(cx.listener(|this, _: &VolumeRight, _, cx| {
                let step = if i18n::is_rtl() { -VOLUME_STEP } else { VOLUME_STEP };
                this.set_volume(this.volume.level + step, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleMute, _, cx| this.toggle_mute(cx)))
            .on_action(cx.listener(|this, _: &ToStart, _, cx| this.seek(0., cx)))
            .on_action(cx.listener(|this, _: &ToEnd, _, cx| {
                let end = this.facts.duration;
                this.seek(end, cx);
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| this.pointer_moved(event, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release))
            .child(top)
            .child(controls)
            .children(wave)
            .into_any_element()
    }
}

impl PlayerView {
    /// The video: black behind the frame, the frame fitted in the space there is and never enlarged.
    fn video_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let measuring = measuring(self.area.clone(), cx.entity_id());
        let picture = self.frame.clone().map(|frame| {
            // One image pixel to one device pixel: the engine made it the size it is drawn at.
            let (w, h) = (
                px(glint_model::num::nearest_f32(frame.width) / scale),
                px(glint_model::num::nearest_f32(frame.height) / scale),
            );
            img(frame.image)
                .object_fit(ObjectFit::Fill)
                .w(w)
                .h(h)
                .into_any_element()
        });
        let focused = self.focus.is_focused(window);
        let stage = if let Some(picture) = picture {
            picture
        } else if self.loaded && !self.facts.has_video {
            // A "video" with no picture in it: its kind's icon.
            let kind = kind_of(&self.entry);
            crate::art::kind(kind, px(88.), cx).into_any_element()
        } else {
            div().size(px(96.)).child(self.waiting_card.clone()).into_any_element()
        };
        div()
            .id("player-video")
            .role(Role::Group)
            .aria_label(t!("Picture of {name}", name = self.entry.name.clone()))
            .test_support()
            .key_context("Player")
            .track_focus(&self.focus)
            .tab_stop(true)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .cursor_pointer()
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                window.focus(&this.focus, cx);
                this.toggle_play(cx);
            }))
            .child(measuring)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex_none()
                            .overflow_hidden()
                            .rounded(theme::size::RADIUS_SM)
                            .when(self.frame.is_some(), |stage| stage.bg(gpui_kit::black()))
                            .child(stage),
                    ),
            )
            // The ring is its own layer, so the picture doesn't move when the keyboard arrives.
            .when(focused, |video| {
                video.child(
                    div()
                        .absolute()
                        .size_full()
                        .rounded(theme::size::RADIUS_SM)
                        .border_2()
                        .border_color(t.ring),
                )
            })
            .into_any_element()
    }

    /// A song's cover (`size-44 rounded-md object-cover shadow-md`), or its kind's icon.
    fn cover_view(&mut self, _t: &theme::Tokens, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if let Some(cover) = self.cover.clone() {
            return div()
                .id("player-cover")
                .role(Role::Image)
                .aria_label(t!("Cover"))
                .test_support()
                .size(rems(11.))
                .flex_none()
                .overflow_hidden()
                .rounded(theme::size::RADIUS)
                .shadow_md()
                .child(img(cover).object_fit(ObjectFit::Cover).size_full())
                .into_any_element();
        }
        let kind = kind_of(&self.entry);
        let tone = theme::kind_tone(kind, cx);
        div()
            .id("player-icon")
            .role(Role::Image)
            .aria_label(SharedString::from(type_label(&self.entry)))
            .test_support()
            .flex_none()
            .child(
                icon(crate::kit::kind_icon(kind.icon))
                    .size(px(64.))
                    .text_color(tone.color),
            )
            .into_any_element()
    }

    /// The bars under a recording's player; nothing until they are decoded (or when the file is too big).
    fn wave_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let peaks = self.peaks.clone()?;
        let duration = self.facts.duration;
        let played = if duration > 0. {
            (self.position() / duration).clamp(0., 1.)
        } else {
            0.
        };
        let measure = self.wave_track.clone();
        let id = cx.entity_id();
        let probe = canvas(
            move |bounds, window, _| {
                if measure.get() != bounds {
                    measure.set(bounds);
                    window.on_next_frame(move |_, cx| cx.notify(id));
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full();
        let focused = self.wave_focus.is_focused(window);
        Some(
            div()
                .id("player-waveform")
                .role(Role::Slider)
                .aria_label(t!("Waveform: click to play from there"))
                .aria_description(self.time_text())
                .test_support()
                .key_context("Player")
                .track_focus(&self.wave_focus)
                .tab_stop(true)
                .relative()
                .h(space(14.))
                .w_full()
                .max_w(space(NARROW))
                .cursor_pointer()
                .rounded(theme::size::RADIUS_SM)
                .border_1()
                .border_color(if focused { t.ring } else { t.background.opacity(0.) })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        this.click_wave(event.position.x, window, cx);
                    }),
                )
                .child(probe)
                .child(div().absolute().size_full().child(wave::bars(
                    peaks,
                    played,
                    i18n::is_rtl(),
                    t.primary,
                    t.muted_foreground.opacity(0.35),
                )))
                .into_any_element(),
        )
    }

    /// "0:12 / 3:07", or "0:12" while the length is unknown.
    fn time_text(&self) -> SharedString {
        if self.facts.duration > 0. {
            t!(
                "{time} of {total}",
                time = clock(self.position()),
                total = clock(self.facts.duration)
            )
        } else {
            clock(self.position()).into()
        }
    }

    /// Play, the time, the seek bar, mute, volume and speed.
    fn controls(&mut self, t: &theme::Tokens, narrow: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let small = |id: &'static str, glyph: IconName, label: SharedString| {
            Button::new(id)
                .ghost()
                .compact()
                .icon(glyph)
                .accessibility_label(label.clone())
                .tooltip(label)
        };
        let play = small(
            "player-play",
            if self.waiting && self.playback == Playback::Playing {
                IconName::LoaderCircle
            } else if self.playback == Playback::Playing {
                IconName::Pause
            } else {
                IconName::Play
            },
            if self.playback == Playback::Playing {
                t!("Pause")
            } else {
                t!("Play")
            },
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_play(cx)));
        let silent = self.volume.muted || self.volume.level <= 0.;
        let mute = small(
            "player-mute",
            if silent {
                IconName::VolumeX
            } else if self.volume.level < 0.5 {
                IconName::Volume1
            } else {
                IconName::Volume2
            },
            if silent { t!("Unmute") } else { t!("Mute") },
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx)));
        let speed = Button::new("player-speed")
            .ghost()
            .compact()
            .label(speed_label(self.rate))
            .accessibility_label(t!("Playback speed: {speed}", speed = speed_label(self.rate)))
            .tooltip(t!("Playback speed"))
            .on_click(cx.listener(|this, _, _, cx| this.cycle_speed(cx)));
        let time = self.time_text();
        let timer = div()
            .id("player-time")
            .role(Role::Status)
            .aria_label(time.clone())
            .test_support()
            .flex_none()
            .px(space(1.))
            .text_size(theme::size::XS)
            .text_color(t.foreground)
            .child(time);
        col()
            .id("player-controls")
            .role(Role::Group)
            .aria_label(t!("Player controls"))
            .test_support()
            .flex_none()
            .w_full()
            .when(narrow, |controls| controls.max_w(space(NARROW)))
            .gap(space(0.5))
            .child(self.seek_view(t, window, cx))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .child(play)
                    .child(timer)
                    .child(div().flex_1())
                    .child(mute)
                    .child(self.volume_view(t, window, cx))
                    .child(speed),
            )
            .into_any_element()
    }

    /// The seek bar: a track, what has played, and a thumb.
    fn seek_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let duration = self.facts.duration;
        let played = if duration > 0. {
            (self.position() / duration).clamp(0., 1.)
        } else {
            0.
        };
        slider(
            Slider {
                id: "player-seek",
                measure: self.seek_track.clone(),
                focus: &self.seek_focus,
                context: "Player",
                name: t!("Seek"),
                value: self.time_text(),
                at: played,
                fill_color: Some(t.primary),
                focused: self.seek_focus.is_focused(window),
                width: None,
            },
            cx.listener(|this, event: &gpui_kit::MouseDownEvent, window, cx| {
                this.grab_seek(event.position.x, window, cx);
            }),
            t,
            cx,
        )
        .into_any_element()
    }

    /// The volume slider (`w-16`).
    fn volume_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let shown = if self.volume.muted { 0. } else { self.volume.level };
        slider(
            Slider {
                id: "player-volume",
                measure: self.volume_track.clone(),
                focus: &self.volume_focus,
                context: "PlayerVolume",
                name: t!("Volume"),
                value: t!("{n}%", n = (shown * 100.).round()),
                at: shown,
                fill_color: None,
                focused: self.volume_focus.is_focused(window),
                width: Some(space(16.)),
            },
            cx.listener(|this, event: &gpui_kit::MouseDownEvent, window, cx| {
                this.grab_volume(event.position.x, window, cx);
            }),
            t,
            cx,
        )
        .into_any_element()
    }
}

/// The properties of a slider drawn by hand.
struct Slider<'a> {
    id: &'static str,
    /// Where the track is drawn, recorded while drawing.
    measure: Rc<Cell<Bounds<Pixels>>>,
    focus: &'a FocusHandle,
    context: &'static str,
    name: SharedString,
    value: SharedString,
    /// How far along the track the thumb is, 0 to 1.
    at: f64,
    fill_color: Option<Hsla>,
    focused: bool,
    width: Option<Rems>,
}

/// A horizontal slider drawn by hand: the track, the part up to `at` from the start edge, a thumb.
fn slider(
    spec: Slider,
    on_down: impl Fn(&gpui_kit::MouseDownEvent, &mut Window, &mut App) + 'static,
    t: &theme::Tokens,
    cx: &mut Context<PlayerView>,
) -> impl IntoElement {
    let Slider {
        id,
        measure,
        focus,
        context,
        name,
        value,
        at,
        fill_color,
        focused,
        width,
    } = spec;
    let rtl = i18n::is_rtl();
    let entity = cx.entity_id();
    let probe = canvas(
        move |bounds, window, _| {
            if measure.get() != bounds {
                measure.set(bounds);
                window.on_next_frame(move |_, cx| cx.notify(entity));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full();
    let at = glint_model::num::nearest_f32(at);
    let fill_color = fill_color.unwrap_or_else(|| t.foreground.opacity(0.7));
    let filled = div()
        .absolute()
        .top(space(2.25))
        .h(space(1.5))
        .rounded_full()
        .bg(fill_color);
    let knob = div()
        .absolute()
        .top(space(1.))
        .size(space(4.))
        .rounded_full()
        .bg(t.primary)
        .border_2()
        .border_color(if focused { t.ring } else { t.background })
        .shadow_sm();
    let (filled, knob) = if rtl {
        (filled.right_0(), knob.right(gpui_kit::relative(at)).mr(space(-2.)))
    } else {
        (filled.left_0(), knob.left(gpui_kit::relative(at)).ml(space(-2.)))
    };
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(name)
        .aria_description(value)
        .test_support()
        .key_context(context)
        .track_focus(focus)
        .tab_stop(true)
        .relative()
        .h(space(6.))
        .when_some(width, |slider, width| slider.w(width).flex_none())
        .when(width.is_none(), Styled::w_full)
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, on_down)
        .child(probe)
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .top(space(2.25))
                .h(space(1.5))
                .rounded_full()
                .bg(t.muted),
        )
        .child(filled.w(gpui_kit::relative(at)))
        .child(knob)
}
