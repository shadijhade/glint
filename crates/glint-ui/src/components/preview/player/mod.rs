//! Video and audio played with Media Foundation, with the waveform and scrubbing.
//!
//! - [`PlayerView`]: the picture, play, seek bar, time, volume, speed.
//! - A file that can't play: the engine's [`Event::Failed`] and `media_tools::cant_play`.
//! - [`wave`]: the waveform (Media Foundation decodes, [`PlayerView`] draws).
//! - [`scrub::Scrub`]: scrubbing over a grid tile.
//!
//! The engine is Media Foundation's `IMFMediaEngine` in frame-server mode, on a thread of its
//! own ([`mf`]): it plays the sound itself and hands over frames, scaled on the GPU to the size they are drawn at,
//! which the view draws as an image. A recording uses the same engine as audio only. The engine is behind the
//! [`Engine`] trait ([`sources::PlayerSources::open`]) so the tests use a fake. Letting go of the view lets go of
//! the engine, which pauses and shuts down: a closed preview makes no sound.
//!
//! A codec Windows lacks (HEVC, AV1, VP9 without their Store extension…) makes the
//! engine say [`Event::Failed`]; a local video then shows `media_tools::cant_play`'s card, which has FFmpeg make a copy
//! that plays, and the player plays the copy. The engine's own error decides, not ffprobe's guess (`media_probe`'s
//! `playable` goes by a list of codecs of its own, not by what Windows has).
//!
//! Keys (when the picture, the seek bar or the waveform has the focus): Space or K play and pause; the Left and
//! Right arrows seek 5 seconds (the way the bar points: they swap in Arabic), J and L 10; Up and Down the volume; M
//! mutes; Home and End go to the start and the end. On the volume slider the arrows change the volume. Click the
//! picture to play and pause. The keys are bound by [`bind_keys`] (the first view made does it) in the contexts
//! `"Player"` and `"PlayerVolume"`, deeper than Quick Look's, so they win there. (The transcript of what speech search
//! heard went with speech search in 0.12.) There is no fullscreen button: Quick Look's Maximize is the way to a bigger
//! player.
//!
//! # Wiring (for the preview pane)
//!
//! - `choose.rs`'s `Some(PreviewKind::Video)` and `Some(PreviewKind::Audio)` arms give
//!   `Body::Player(Kind)`; the frame builds it with
//!   `cx.new(|cx| PlayerView::new(entry.clone(), Kind::Video, window, cx))` (or `Kind::Audio`). It does what
//!   `PictureView` does for a file in an archive (extracts it first, with the same spinner), so archived media
//!   take this arm too (the fallback for them is `Body::Icon` today).
//! - The frame builds a new body for a new file and drops the old one, which stops
//!   it; nothing is called. (A body kept for the same file needs nothing either.)
//! - A frame no longer shown goes to `picture::retire`, which lets it go of the GPU.
//! - A tile that shows a video lays a [`scrub::Scrub`] over itself (see its notes).

mod draw;
pub mod engine;
#[cfg(test)]
mod fake;
pub mod mf;
pub mod scrub;
pub mod sources;
#[cfg(test)]
mod tests;
pub mod wave;

pub use engine::{Command, Engine, Event, Facts, Frame, Kind, Opened};
pub use scrub::Scrub;
pub use sources::{PlayerSources, player_sources};

use super::picture::{measuring, release_retired, retire};
use super::states::{Waiting, centered};
use crate::dialogs::media_tools::{self, CantPlay, CantPlayEvent};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use engine::{across, clock, next_speed, speed_label};
use glint_model::entries::{FileEntry, is_archived};
use glint_model::file_types::{kind_of, type_label};
use glint_model::paths::into_text;
use gpui_kit::{
    ClickEvent, KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, RenderImage, Size,
    StyledImage as _, Task, actions, canvas, img,
};
use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

actions!(
    glint_player,
    [
        TogglePlay,
        SeekLeft,
        SeekRight,
        SeekBack10,
        SeekForward10,
        VolumeUp,
        VolumeDown,
        VolumeLeft,
        VolumeRight,
        ToggleMute,
        ToStart,
        ToEnd,
    ]
);

/// The seconds the arrows seek.
const SEEK_SMALL: f64 = 5.;
/// And J and L.
const SEEK_BIG: f64 = 10.;
/// How much the volume keys change the volume.
const VOLUME_STEP: f64 = 0.1;
/// The width of a recording's controls and waveform (`max-w-sm`).
const NARROW: f32 = 96.;

struct Bound;

impl Global for Bound {}

/// Binds the player's keys (once; the first [`PlayerView`] does it). The contexts are deeper than Quick Look's, so
/// Space and the arrows are the player's while it has the focus.
pub fn bind_keys(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let player = Some("Player");
    let volume = Some("PlayerVolume");
    cx.bind_keys([
        KeyBinding::new("space", TogglePlay, player),
        KeyBinding::new("k", TogglePlay, player),
        KeyBinding::new("left", SeekLeft, player),
        KeyBinding::new("right", SeekRight, player),
        KeyBinding::new("j", SeekBack10, player),
        KeyBinding::new("l", SeekForward10, player),
        KeyBinding::new("up", VolumeUp, player),
        KeyBinding::new("down", VolumeDown, player),
        KeyBinding::new("m", ToggleMute, player),
        KeyBinding::new("home", ToStart, player),
        KeyBinding::new("end", ToEnd, player),
        KeyBinding::new("left", VolumeLeft, volume),
        KeyBinding::new("right", VolumeRight, volume),
        KeyBinding::new("up", VolumeUp, volume),
        KeyBinding::new("down", VolumeDown, volume),
        KeyBinding::new("m", ToggleMute, volume),
    ]);
}

/// What the player shows.
enum Phase {
    /// A file in an archive is being copied out to play.
    Extracting,
    /// The engine has the file (loading or playing).
    Playing,
    /// Windows can't play it: the card that makes a copy that it can.
    Cant(Entity<CantPlay>),
    /// It can't be played, and why.
    Failed(SharedString),
}

/// What the pointer is dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Seek,
    Volume,
}

/// Where playback is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Playback {
    Paused,
    Playing,
    /// It reached the end and has not been started again.
    Ended,
}

/// The sound level, and whether it is switched off.
#[derive(Clone, Copy)]
struct Volume {
    /// 0 to 1.
    level: f64,
    muted: bool,
}

/// A video or a recording, playing.
pub struct PlayerView {
    entry: FileEntry,
    kind: Kind,
    /// On this PC's disk: the waveform works only on such files.
    local: bool,
    sources: PlayerSources,
    phase: Phase,
    engine: Option<Box<dyn Engine>>,
    /// The playable copy `CantPlay` made, when it did (`copy`).
    copy: Option<String>,
    facts: Facts,
    loaded: bool,
    position: f64,
    playback: Playback,
    waiting: bool,
    volume: Volume,
    rate: f64,
    frame: Option<Frame>,
    cover: Option<Arc<RenderImage>>,
    peaks: Option<Arc<Vec<f32>>>,
    /// The space the picture may take, measured while drawing.
    area: Rc<Cell<Size<Pixels>>>,
    /// The box last asked of the engine, in device pixels.
    asked: (u32, u32),
    seek_track: Rc<Cell<Bounds<Pixels>>>,
    volume_track: Rc<Cell<Bounds<Pixels>>>,
    wave_track: Rc<Cell<Bounds<Pixels>>>,
    drag: Option<Drag>,
    /// The time the thumb shows while it is dragged.
    dragged_to: f64,
    focus: FocusHandle,
    seek_focus: FocusHandle,
    volume_focus: FocusHandle,
    wave_focus: FocusHandle,
    /// The spinner for what takes a moment (copying out of an archive, the first frame).
    waiting_card: Entity<Waiting>,
    tasks: Vec<Task<()>>,
    events: Keep<Task<()>>,
    card_watch: Keep<Subscription>,
    _subscriptions: Vec<Subscription>,
}

impl PlayerView {
    /// The player for `entry`, a video or a recording (`kind`). A file in an archive is copied out first; the
    /// engine opens at once, off the UI thread, and the file's own work (the cover, the waveform, the transcript)
    /// starts beside it.
    pub fn new(entry: FileEntry, kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let sources = player_sources(cx);
        let archived = is_archived(&entry);
        let local = !archived;
        let waiting_card = cx.new(|cx| Waiting::new(archived.then(|| t!("Extracting from the archive…")), cx));
        let subscriptions = Vec::new();
        let mut view = PlayerView {
            kind,
            local,
            sources,
            phase: if archived { Phase::Extracting } else { Phase::Playing },
            engine: None,
            copy: None,
            facts: Facts::default(),
            loaded: false,
            position: 0.,
            playback: Playback::Paused,
            waiting: false,
            volume: Volume {
                level: 1.,
                muted: false,
            },
            rate: 1.,
            frame: None,
            cover: None,
            peaks: None,
            area: Rc::new(Cell::new(Size::default())),
            asked: (0, 0),
            seek_track: Rc::new(Cell::new(Bounds::default())),
            volume_track: Rc::new(Cell::new(Bounds::default())),
            wave_track: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            dragged_to: 0.,
            focus: cx.focus_handle(),
            seek_focus: cx.focus_handle(),
            volume_focus: cx.focus_handle(),
            wave_focus: cx.focus_handle(),
            waiting_card,
            tasks: Vec::new(),
            events: Keep::default(),
            card_watch: Keep::default(),
            _subscriptions: subscriptions,
            entry,
        };
        view.begin(window, cx);
        view
    }

    /// Where it is, in seconds.
    pub fn position(&self) -> f64 {
        if self.drag == Some(Drag::Seek) {
            self.dragged_to
        } else {
            self.position
        }
    }

    /// Its length in seconds, 0 until the engine knows.
    #[cfg(test)]
    pub fn duration(&self) -> f64 {
        self.facts.duration
    }

    /// Whether it plays.
    #[cfg(test)]
    pub fn is_playing(&self) -> bool {
        self.playback == Playback::Playing
    }

    /// Whether it reached the end.
    #[cfg(test)]
    pub fn is_ended(&self) -> bool {
        self.playback == Playback::Ended
    }

    /// Whether it is muted.
    #[cfg(test)]
    pub fn is_muted(&self) -> bool {
        self.volume.muted
    }

    /// The speed.
    #[cfg(test)]
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Whether a picture of the video has arrived.
    #[cfg(test)]
    pub fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    /// The waveform's bars once decoded.
    #[cfg(test)]
    pub fn waveform(&self) -> Option<&Arc<Vec<f32>>> {
        self.peaks.as_ref()
    }

    /// Why it can't be played, once the engine said so and no copy was offered.
    #[cfg(test)]
    pub fn failure(&self) -> Option<&str> {
        match &self.phase {
            Phase::Failed(note) => Some(note),
            _ => None,
        }
    }

    /// The card that offers a copy that plays, when Windows couldn't play the video as it is.
    #[cfg(test)]
    pub fn cant_play(&self) -> Option<&Entity<CantPlay>> {
        match &self.phase {
            Phase::Cant(card) => Some(card),
            _ => None,
        }
    }

    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if is_archived(&self.entry) {
            let running = (self.sources.extract)(&self.entry.path);
            self.tasks.push(cx.spawn_in(window, async move |this, cx| {
                let copy = running.await;
                this.update_in(cx, |this, window, cx| match copy {
                    Ok(path) => {
                        this.phase = Phase::Playing;
                        this.start(&path, window, cx);
                    }
                    Err(reason) => this.give_up(SharedString::from(reason), cx),
                })
                .ok();
            }));
        } else {
            let path = self.entry.path.clone();
            self.start(&path, window, cx);
        }
        if self.kind == Kind::Audio && !is_archived(&self.entry) {
            let running = (self.sources.cover)(&self.entry.path);
            self.tasks.push(cx.spawn(async move |this, cx| {
                let cover = running.await;
                this.update(cx, |this, cx| {
                    this.cover = cover;
                    cx.notify();
                })
                .ok();
            }));
        }
        if self.kind == Kind::Audio && self.local && self.entry.size <= wave::MAX_BYTES {
            let running = (self.sources.peaks)(&self.entry.path);
            self.tasks.push(cx.spawn(async move |this, cx| {
                let peaks = running.await;
                this.update(cx, |this, cx| {
                    this.peaks = peaks.filter(|p| !p.is_empty()).map(Arc::new);
                    cx.notify();
                })
                .ok();
            }));
        }
    }

    /// Opens `path` in the engine and listens to it.
    fn start(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        let Opened { engine, events } = (self.sources.open)(path, self.kind);
        self.engine = Some(engine);
        self.phase = Phase::Playing;
        self.events.hold(cx.spawn_in(window, async move |this, cx| {
            while let Ok(first) = events.recv().await {
                // Everything that arrived together is applied together, and drawn once.
                let mut batch = vec![first];
                while let Ok(more) = events.try_recv() {
                    batch.push(more);
                }
                let alive = this.update_in(cx, |this, window, cx| {
                    for event in batch {
                        this.heard(event, window, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    /// Forgets the last file's state.
    fn reset(&mut self) {
        self.engine = None;
        self.retire_frame();
        self.facts = Facts::default();
        self.loaded = false;
        self.position = 0.;
        self.playback = Playback::Paused;
        self.waiting = false;
        self.asked = (0, 0);
        self.volume = Volume {
            level: 1.,
            muted: false,
        };
        self.rate = 1.;
    }

    /// It stopped playing; one that had ended has still ended.
    fn pause_state(&mut self) {
        if self.playback == Playback::Playing {
            self.playback = Playback::Paused;
        }
    }

    fn retire_frame(&mut self) {
        if let Some(frame) = self.frame.take() {
            retire(frame.image);
        }
    }

    /// The engine said something.
    fn heard(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Loaded(facts) => {
                self.facts = facts;
                self.loaded = true;
            }
            Event::Time(seconds) => {
                if self.drag != Some(Drag::Seek) {
                    self.position = seconds;
                }
            }
            Event::Playing(true) => self.playback = Playback::Playing,
            Event::Playing(false) => self.pause_state(),
            Event::Ended => self.playback = Playback::Ended,
            Event::Waiting(waiting) => self.waiting = waiting,
            Event::Frame => {
                if let Some(frame) = self.engine.as_ref().and_then(|engine| engine.take_frame())
                    && let Some(old) = self.frame.replace(frame)
                {
                    retire(old.image);
                }
            }
            Event::Failed(why) => self.failed(&why, window, cx),
        }
    }

    /// Windows can't play it: a local video gets the card that makes a copy that it can (once); anything else
    /// says so.
    fn failed(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        glint_core::crash::note(format_args!("Windows couldn't play a file: {why}"));
        self.engine = None;
        self.pause_state();
        self.retire_frame();
        if self.kind == Kind::Video && self.local && self.copy.is_none() {
            // The copy is made by a tool that takes the path as text.
            let card = media_tools::cant_play(cx, into_text(self.entry.path.clone()), self.entry.size);
            self.card_watch.hold(
                cx.subscribe_in(&card, window, |this, _, event: &CantPlayEvent, window, cx| {
                    let CantPlayEvent::Ready(path) = event;
                    this.copy = Some(path.clone());
                    this.card_watch.hold(None);
                    this.start(Path::new(path), window, cx);
                    cx.notify();
                }),
            );
            self.phase = Phase::Cant(card);
        } else {
            self.give_up(
                if self.kind == Kind::Video {
                    t!("This video can't be played here")
                } else {
                    t!("This recording can't be played here")
                },
                cx,
            );
        }
        cx.notify();
    }

    fn give_up(&mut self, note: SharedString, cx: &mut Context<Self>) {
        self.engine = None;
        self.phase = Phase::Failed(note);
        cx.notify();
    }

    fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Plays (from the start when it had ended).
    pub fn play(&mut self, cx: &mut Context<Self>) {
        if self.engine.is_none() {
            return;
        }
        if self.playback == Playback::Ended {
            self.position = 0.;
            self.send(Command::Seek(0.));
        }
        self.send(Command::Play);
        cx.notify();
    }

    /// Pauses.
    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.send(Command::Pause);
        cx.notify();
    }

    /// Space, K and the play button.
    pub fn toggle_play(&mut self, cx: &mut Context<Self>) {
        if self.playback == Playback::Playing {
            self.pause(cx);
        } else {
            self.play(cx);
        }
    }

    /// Goes to `seconds` (kept inside the file once its length is known).
    pub fn seek(&mut self, seconds: f64, cx: &mut Context<Self>) {
        if self.engine.is_none() || !seconds.is_finite() {
            return;
        }
        let top = if self.facts.duration > 0. {
            self.facts.duration
        } else {
            f64::MAX
        };
        let seconds = seconds.clamp(0., top);
        self.position = seconds;
        if self.playback == Playback::Ended {
            self.playback = Playback::Paused;
        }
        self.send(Command::Seek(seconds));
        cx.notify();
    }

    fn seek_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        let now = self.position();
        self.seek(now + delta, cx);
    }

    /// Sets the volume, 0 to 1; raising it from nothing unmutes.
    pub fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        let volume = volume.clamp(0., 1.);
        self.volume.level = volume;
        self.send(Command::Volume(volume));
        if self.volume.muted && volume > 0. {
            self.volume.muted = false;
            self.send(Command::Muted(false));
        }
        cx.notify();
    }

    /// The mute button and M.
    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.volume.muted = !self.volume.muted;
        self.send(Command::Muted(self.volume.muted));
        cx.notify();
    }

    /// The speed button: the next speed.
    pub fn cycle_speed(&mut self, cx: &mut Context<Self>) {
        self.rate = next_speed(self.rate);
        self.send(Command::Rate(self.rate));
        cx.notify();
    }

    /// Asks the engine for pictures the size they are drawn at, when that size has changed.
    fn ask_for_frames(&mut self, scale: f32) {
        if !self.facts.has_video {
            return;
        }
        let area = self.area.get();
        let want = (
            glint_model::num::saturating_u32((f32::from(area.width) * scale).floor().max(0.)),
            glint_model::num::saturating_u32((f32::from(area.height) * scale).floor().max(0.)),
        );
        if want != self.asked && want.0 > 0 && want.1 > 0 {
            self.asked = want;
            self.send(Command::Frame {
                width: want.0,
                height: want.1,
            });
        }
    }

    fn fraction_in(track: &Cell<Bounds<Pixels>>, x: Pixels) -> f64 {
        let bounds = track.get();
        across(
            f32::from(x),
            f32::from(bounds.origin.x),
            f32::from(bounds.size.width),
            i18n::is_rtl(),
        )
    }

    fn grab_seek(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.seek_focus, cx);
        if self.facts.duration <= 0. {
            return;
        }
        self.drag = Some(Drag::Seek);
        self.drag_seek(x, cx);
    }

    fn drag_seek(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let to = Self::fraction_in(&self.seek_track, x) * self.facts.duration;
        self.dragged_to = to;
        self.seek(to, cx);
    }

    fn grab_volume(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.volume_focus, cx);
        self.drag = Some(Drag::Volume);
        self.drag_volume(x, cx);
    }

    fn drag_volume(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let to = Self::fraction_in(&self.volume_track, x);
        self.set_volume(to, cx);
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(drag) = self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        match drag {
            Drag::Seek => self.drag_seek(event.position.x, cx),
            Drag::Volume => self.drag_volume(event.position.x, cx),
        }
    }

    fn release(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.drag.take() == Some(Drag::Seek) {
            self.position = self.dragged_to;
            cx.notify();
        }
    }

    /// A click on the waveform: play from there (it only moves).
    fn click_wave(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.wave_focus, cx);
        if self.facts.duration > 0. {
            let to = Self::fraction_in(&self.wave_track, x) * self.facts.duration;
            self.seek(to, cx);
        }
    }
}

impl Drop for PlayerView {
    fn drop(&mut self) {
        // The engine is dropped with the view and stops; the pictures go back from the GPU.
        self.retire_frame();
        if let Some(cover) = self.cover.take() {
            retire(cover);
        }
    }
}
