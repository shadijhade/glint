//! Drawing the player: the picture or the cover, the waveform, the seek bar, the time, the volume and the speed.

use super::cover::Cover;
use super::engine::{Facts, Kind, clock, speed_label};
use super::{
    CARD, CARD_COVER, CARD_PADDING, NARROW, Phase, Playback, PlayerView, SEEK_BIG, SEEK_SMALL, SeekBack10,
    SeekForward10, SeekLeft, SeekRight, ToEnd, ToStart, ToggleMute, TogglePlay, VOLUME_STEP, VolumeDown, VolumeLeft,
    VolumeRight, VolumeUp, silent, wave,
};
use crate::components::file_grid::thumbnail::picture_of;
use crate::components::keyed::keyed;
use crate::components::preview::look::ends_a_drag;
use crate::components::preview::picture::{drawn_in, measuring, release_retired};
use crate::components::preview::previewer::{Framed, Previewer};
use crate::components::preview::room::Room;
use crate::components::preview::states::middle;
use crate::components::preview::trouble::{Told, cant_show};
use crate::kit::prelude::*;
use crate::{actions, i18n, t, theme};
use glint_model::file_types::{kind_of, type_label};
use glint_model::grid::LARGEST_THUMB;
use glint_model::num::nearest_f32;
use gpui_kit::{ClickEvent, DevicePixels, MouseButton, MouseMoveEvent, ObjectFit, Pixels, Size, canvas, img, size};
use std::cell::Cell;
use std::rc::Rc;

/// The height of the waveform, in `space` steps.
const WAVE: f32 = 14.;
/// The space around a video, whose cover answers the pointer anywhere on it.
const STAGE: &str = "player-stage";

impl Previewer for PlayerView {
    fn is_ready(&self, _: &App) -> bool {
        match self.phase {
            Phase::Extracting => false,
            // Without its cover it would show an icon for a moment.
            Phase::Covered | Phase::Playing => !self.cover.is_coming(),
            Phase::Cant(_) | Phase::Failed(_) => true,
        }
    }

    fn framed(&self, window: &Window, _: &App) -> Option<Framed> {
        let plays = !matches!(self.phase, Phase::Cant(_) | Phase::Failed(_));
        if self.kind != Kind::Video || !plays || (self.loaded && !self.facts.has_video) {
            return None;
        }
        let Facts { width, height, .. } = self.facts;
        let density = window.scale_factor();
        let own = (width > 0 && height > 0).then(|| size(width, height).map(|side| px(nearest_f32(side) / density)));
        Some(Framed {
            own,
            stand_in: self.cover.here().map(|cover| size_of_cover(cover.size(), density)),
            space: self.area.get().size,
        })
    }

    /// The video holds the box: only a press that didn't drag it plays or pauses.
    fn holds_box(&self, at: Point<Pixels>, _: &App) -> bool {
        self.fills_the_box() && self.has_stage() && self.area.get().contains(&at)
    }

    fn suspend(&mut self, cx: &mut Context<Self>) {
        // One that is still being taken out of an archive stays quiet too.
        self.plays_at_once = false;
        self.pause(cx);
    }

    fn seek_by(&mut self, seconds: f64, cx: &mut Context<Self>) -> bool {
        let plays = matches!(self.phase, Phase::Playing);
        if plays {
            self.go_by(seconds, cx);
        }
        plays
    }

    fn is_past_cover(&self) -> bool {
        !matches!(self.phase, Phase::Covered)
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        release_retired(window);
        let t = theme::tokens(cx).clone();
        let narrow = self.kind == Kind::Audio;
        match &self.phase {
            Phase::Extracting if !self.has_stage() => return self.in_its_place(self.waiting_card.clone()),
            Phase::Cant(card) => {
                let cant = middle("player-cant-play", Role::Group, type_label(&self.entry), cx)
                    .p(space(3.))
                    .child(card.clone());
                return self.in_its_place(cant);
            }
            Phase::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.begin(window, cx)));
                return self.in_its_place(cant_show(&self.entry, told, cx));
            }
            Phase::Covered | Phase::Extracting | Phase::Playing => {}
        }
        self.ask_for_frames(window.scale_factor());
        let name = self.entry.name.clone();
        let label = if narrow {
            t!("Recording: {name}", name = name)
        } else {
            t!("Video: {name}", name = name)
        };
        let top: AnyElement = if narrow {
            self.cover_view(window, cx)
        } else {
            self.video_view(window, cx)
        };
        let little = self.room.is_little(cx);
        let on_card = self.is_on_card();
        let controls = self.controls(&t, window, cx);
        let to_the_edge = self.fills_the_box();
        // With little room a video has all of it, and a recording is its cover and its controls.
        let controls = if little && !narrow {
            let wide = div().w(space(60.)).max_w_full().child(controls);
            self.room.over_the_foot(wide, window, cx).into_any_element()
        } else if to_the_edge {
            let row = div().flex_none().w_full().px(space(3.)).pb(space(2.));
            row.child(controls).into_any_element()
        } else {
            controls
        };
        let wave = (narrow && !little).then(|| self.wave_view(&t, window, cx)).flatten();
        let offer = if little { None } else { self.offer_view(cx) };
        let padding = match (little, narrow) {
            _ if to_the_edge => 0.,
            (true, _) => 1.5,
            _ if on_card => CARD_PADDING,
            (false, true) => 6.,
            (false, false) => 3.,
        };
        let parts = if on_card {
            vec![self.card(top, controls, wave)]
        } else {
            [Some(top), Some(controls), wave, offer].into_iter().flatten().collect()
        };
        Room::around(col())
            .id("player")
            .role(Role::Group)
            .aria_label(label)
            .test_support()
            .size_full()
            .min_h_0()
            .items_center()
            .justify_center()
            .gap(space(if to_the_edge { 2. } else { 3. }))
            .p(space(padding))
            .text_size(theme::size::SM)
            .text_color(t.muted_foreground)
            .on_action(cx.listener(|this, _: &TogglePlay, window, cx| this.toggle_play(window, cx)))
            .on_action(cx.listener(|this, _: &SeekLeft, _, cx| {
                this.go_by(if i18n::is_rtl() { SEEK_SMALL } else { -SEEK_SMALL }, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekRight, _, cx| {
                this.go_by(if i18n::is_rtl() { -SEEK_SMALL } else { SEEK_SMALL }, cx);
            }))
            .on_action(cx.listener(|this, _: &SeekBack10, _, cx| this.go_by(-SEEK_BIG, cx)))
            .on_action(cx.listener(|this, _: &SeekForward10, _, cx| this.go_by(SEEK_BIG, cx)))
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
            .children(parts)
            .into_any_element()
    }
}

impl PlayerView {
    /// Whether it is a video in Quick Look's box, which has the video's shape: it goes to the box's edges.
    fn fills_the_box(&self) -> bool {
        self.kind == Kind::Video && self.room.is_quick_looks()
    }

    /// Whether the file is on screen, or a video's cover, which stays while the video is copied out of an archive.
    fn has_stage(&self) -> bool {
        match self.phase {
            Phase::Covered | Phase::Playing => true,
            Phase::Extracting => self.cover.here().is_some(),
            Phase::Cant(_) | Phase::Failed(_) => false,
        }
    }

    /// Whether it is a recording on Quick Look's card, which is wide and low: what plays it is beside its cover there.
    fn is_on_card(&self) -> bool {
        self.kind == Kind::Audio && self.room.is_quick_looks()
    }

    /// `told`, which is there in place of the player. A card is as high as what is in it: over this one it is no lower
    /// than over the player.
    fn in_its_place(&self, told: impl IntoElement) -> AnyElement {
        if !self.is_on_card() {
            return told.into_any_element();
        }
        col()
            .size_full()
            .min_h(space(CARD_COVER + CARD_PADDING * 2.))
            .justify_center()
            .child(told)
            .into_any_element()
    }

    /// A recording on a card: its cover, and beside that its waveform over its controls.
    fn card(&self, cover: AnyElement, controls: AnyElement, wave: Option<AnyElement>) -> AnyElement {
        // The waveform's place is kept while it is read, so that nothing moves when it comes.
        let coming = self.peaks.is_coming();
        let coming = coming.then(|| div().h(space(WAVE)).into_any_element());
        let beside = col()
            .flex_1()
            .min_w_0()
            .gap(space(2.))
            .children(wave.or(coming))
            .child(controls);
        row_start()
            .w_full()
            .max_w(space(CARD))
            .gap(space(5.))
            .child(cover)
            .child(beside)
            .into_any_element()
    }

    /// The most a recording's controls and waveform take across: all there is beside its cover on a card.
    fn most_across(&self) -> Option<Rems> {
        (self.kind == Kind::Audio && !self.is_on_card()).then(|| space(NARROW))
    }

    /// The video: black behind the frame, the frame fitted in the space there is and never enlarged. Its cover until then,
    /// if it began with that.
    fn video_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = window.scale_factor();
        let measuring = measuring(self.area.clone(), cx.entity_id());
        let to_the_edge = self.fills_the_box();
        let cover = self.cover.here();
        let beside = (to_the_edge && (self.frame.is_some() || cover.is_some())).then(black);
        let has_no_cover = matches!(self.phase, Phase::Covered) && self.is_ready(cx);
        let stage = if let Some(frame) = self.frame.clone() {
            // One image pixel to one device pixel: the engine made it the size it is drawn at.
            let (w, h) = (
                px(nearest_f32(frame.width) / scale),
                px(nearest_f32(frame.height) / scale),
            );
            div()
                .flex_none()
                .overflow_hidden()
                .when(!to_the_edge, |stage| stage.rounded(theme::size::RADIUS_SM))
                .bg(black())
                .child(img(frame.image).object_fit(ObjectFit::Fill).w(w).h(h))
                .into_any_element()
        } else if let Some(cover) = cover {
            self.video_cover(cover, scale, cx)
        } else if has_no_cover || self.has_no_picture() {
            picture_of(&self.entry, px(88.), cx).into_any_element()
        } else {
            self.waiting_card.clone().into_any_element()
        };
        div()
            .id("player-video")
            .role(Role::Group)
            .aria_label(t!("Picture of {name}", name = self.entry.name.clone()))
            .test_support()
            .key_context("Player")
            .track_focus(&self.focus)
            .group(STAGE)
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .cursor_pointer()
            .when_some(beside, Styled::bg)
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                // A drag moved the box.
                if !to_the_edge || !ends_a_drag(event) {
                    window.focus(&this.focus, cx);
                    this.toggle_play(window, cx);
                }
            }))
            .child(measuring)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(stage),
            )
            .children(focus_ring(&self.focus, window, cx))
            .into_any_element()
    }

    /// Whether it is a "video" with no picture in it.
    fn has_no_picture(&self) -> bool {
        self.loaded && !self.facts.has_video
    }

    /// A video's `cover` where the video will be. A sign that a press plays the video comes with the pointer, and once it
    /// was pressed a spinner if the first frame takes a moment.
    fn video_cover(&self, cover: &Cover, density: f32, cx: &App) -> AnyElement {
        let little = self.room.is_little(cx);
        let own = size_of_cover(cover.size(), density);
        let drawn = drawn_in(own, self.area.get().size, density);
        let plate = div()
            .flex()
            .items_center()
            .justify_center()
            .size(space(if little { 10. } else { 14. }))
            .rounded_full()
            .bg(black().opacity(0.55));
        let sign = if matches!(self.phase, Phase::Covered) {
            let play = icon(IconName::Play).size(space(7.)).text_color(white());
            let with_pointer = plate.opacity(0.).group_hover(STAGE, |plate| plate.opacity(1.));
            // With little room the controls come with the pointer, and Play is one of them.
            (!little).then(|| with_pointer.child(play).into_any_element())
        } else {
            let loading = plate
                .id("player-loading")
                .role(Role::Status)
                .aria_label(t!("Loading {name}", name = self.entry.name.clone()))
                .test_support()
                .child(Spinner::new().large().color(white()));
            let is_late = self.waiting_card.read(cx).is_late() && !self.has_no_picture();
            is_late.then(|| loading.into_any_element())
        };
        let picture = img(cover.drawn_at(drawn.to_device_pixels(density)))
            .object_fit(ObjectFit::Fill)
            .size_full()
            .when(!self.fills_the_box(), |picture| picture.rounded(theme::size::RADIUS_SM));
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(drawn.width)
            .h(drawn.height)
            .child(
                div()
                    .id("player-cover")
                    .role(Role::Image)
                    .aria_label(t!("Cover"))
                    .test_support()
                    .absolute()
                    .size_full()
                    .child(picture),
            )
            .children(sign)
            .into_any_element()
    }

    /// A song's cover, or its kind's icon.
    fn cover_view(&self, window: &Window, cx: &App) -> AnyElement {
        let on_card = self.is_on_card();
        if let Some(cover) = self.cover.here() {
            let side = if on_card {
                space(CARD_COVER)
            } else if self.room.is_little(cx) {
                rems(6.)
            } else {
                rems(11.)
            };
            let across = side.to_pixels(window.rem_size());
            let picture = cover.drawn_at(size(across, across).to_device_pixels(window.scale_factor()));
            return div()
                .id("player-cover")
                .role(Role::Image)
                .aria_label(t!("Cover"))
                .test_support()
                .size(side)
                .flex_none()
                .overflow_hidden()
                .rounded(theme::size::RADIUS)
                .shadow(theme::elevation::raised(cx))
                .child(img(picture).object_fit(ObjectFit::Cover).size_full())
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
            // On a card it stands where a cover would, so that what is beside it is in one place from song to song.
            .when(on_card, |tile| {
                tile.size(space(CARD_COVER))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(theme::size::RADIUS)
                    .bg(tone.color.opacity(0.1))
            })
            .when(!on_card || !self.cover.is_coming(), |tile| {
                tile.child(icon(kind_icon(kind.icon)).size(px(64.)).text_color(tone.color))
            })
            .into_any_element()
    }

    /// The bars under a recording's player; nothing until they are decoded (or when the file is too big).
    fn wave_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let peaks = self.peaks.here().cloned()?;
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
                .relative()
                .h(space(WAVE))
                .w_full()
                .when_some(self.most_across(), Styled::max_w)
                .cursor_pointer()
                .rounded(theme::size::RADIUS_SM)
                .border_1()
                .border_color(if focused { t.ring } else { t.background.opacity(0.) })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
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

    /// Play, the time, the seek bar, the sound and the speed.
    fn controls(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let little = self.room.is_little(cx);
        let play = small_button(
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
        .on_click(cx.listener(|this, _, window, cx| this.toggle_play(window, cx)));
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
            .when_some(self.most_across(), Styled::max_w)
            .gap(space(0.5))
            .child(self.seek_view(t, window, cx))
            .child(
                row_start()
                    .items_center()
                    .gap(space(1.))
                    .child(play)
                    .child(timer)
                    .child(div().flex_1())
                    .children(self.sound_view(little, t, window, cx))
                    .children((!little).then_some(speed)),
            )
            .into_any_element()
    }

    /// Mute and the volume, or why there is no sound.
    fn sound_view(
        &mut self,
        little: bool,
        t: &theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if let Some(why) = self.why_silent() {
            return vec![silent::sign(why, !little && self.offer.is_some(), t)];
        }
        let muted = self.volume.muted || self.volume.level <= 0.;
        let mute = small_button(
            "player-mute",
            if muted {
                IconName::VolumeX
            } else if self.volume.level < 0.5 {
                IconName::Volume1
            } else {
                IconName::Volume2
            },
            if muted { t!("Unmute") } else { t!("Mute") },
        )
        .on_click(cx.listener(|this, _, _, cx| this.toggle_mute(cx)));
        let volume = (!little).then(|| self.volume_view(t, window, cx));
        std::iter::once(mute.into_any_element()).chain(volume).collect()
    }

    /// The seek bar: a track, what has played, and a thumb.
    fn seek_view(&mut self, t: &theme::Tokens, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let duration = self.facts.duration;
        let played = if duration > 0. {
            (self.position() / duration).clamp(0., 1.)
        } else {
            0.
        };
        let keys: [&dyn Action; 2] = [&actions::QuickLookSeekLeft, &actions::QuickLookSeekRight];
        slider(
            Slider {
                id: "player-seek",
                measure: self.seek_track.clone(),
                focus: &self.seek_focus,
                context: "Player",
                name: t!("Seek"),
                tip: Some(keyed("In Quick Look, {0} and {1} go back and on", &keys)),
                value: self.time_text(),
                at: played,
                fill_color: Some(t.primary),
                focused: self.seek_focus.is_focused(window),
                width: None,
            },
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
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
                tip: None,
                value: t!("{n}%", n = (shown * 100.).round()),
                at: shown,
                fill_color: None,
                focused: self.volume_focus.is_focused(window),
                width: Some(space(16.)),
            },
            cx.listener(|this, event: &MouseDownEvent, window, cx| {
                this.grab_volume(event.position.x, window, cx);
            }),
            t,
            cx,
        )
        .into_any_element()
    }
}

/// One of the controls that is an icon, named by `label`.
fn small_button(id: &'static str, glyph: IconName, label: SharedString) -> Button {
    Button::new(id)
        .ghost()
        .compact()
        .icon(glyph)
        .accessibility_label(label.clone())
        .tooltip(label)
}

/// How large a video's cover of `pixels` is by itself, on a screen with `density` of its own pixels to each of these.
/// One as large as Windows makes them was made smaller than its video, and has more than any space for it, as that has.
pub(super) fn size_of_cover(pixels: Size<DevicePixels>, density: f32) -> Size<Pixels> {
    let was_larger = pixels.width.max(pixels.height) >= DevicePixels::from(LARGEST_THUMB);
    let times = if was_larger { 16. } else { 1. };
    pixels.map(|side| px(nearest_f32(side.0.max(1)) * times / density))
}

/// The properties of a slider drawn by hand.
struct Slider<'a> {
    id: &'static str,
    /// Where the track is drawn, recorded while drawing.
    measure: Rc<Cell<Bounds<Pixels>>>,
    focus: &'a FocusHandle,
    context: &'static str,
    name: SharedString,
    /// What its tooltip says.
    tip: Option<SharedString>,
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
    on_down: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    t: &theme::Tokens,
    cx: &mut Context<PlayerView>,
) -> impl IntoElement {
    let Slider {
        id,
        measure,
        focus,
        context,
        name,
        tip,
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
    let at = nearest_f32(at);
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
        .shadow(theme::elevation::raised(cx));
    let (filled, knob) = if rtl {
        (filled.right_0(), knob.right(relative(at)).mr(space(-2.)))
    } else {
        (filled.left_0(), knob.left(relative(at)).ml(space(-2.)))
    };
    div()
        .id(id)
        .role(Role::Slider)
        .aria_label(name)
        .aria_description(value)
        .test_support()
        .key_context(context)
        .track_focus(focus)
        .relative()
        .h(space(6.))
        .when_some(tip, |slider, tip| {
            slider.tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
        })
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
        .child(filled.w(relative(at)))
        .child(knob)
}
