//! Video and audio played with Media Foundation, with the waveform and scrubbing.
//!
//! Letting go of the view lets go of the engine, which pauses and shuts down.
//!
//! A video can begin with its cover (`PlayerView::covered`): the picture Windows has of it, as File Explorer shows it.
//! The file is opened once that is pressed, and the cover stays until the first frame is there.
//!
//! A codec Windows lacks (HEVC, AV1, VP9 without their Store extension…), or a kind of file it doesn't read (FLV, AIFF,
//! APE…), makes the engine say [`Event::Failed`]. `media_tools::cant_play`'s card is shown then, which has FFmpeg make a
//! copy that plays, and the player plays the copy. The engine's own error decides, not ffprobe's guess (`media_probe`'s
//! `playable` goes by a list of codecs of its own, not by what Windows has).
//!
//! A video's sound that Windows lacks a codec for (AC-3 on a new Windows 11, DTS…) needs no copy: FFmpeg decodes it while
//! the video plays (`mf`), and where there is no FFmpeg the player offers to install it (`silent`).

mod cover;
mod draw;
pub mod engine;
#[cfg(test)]
pub(super) mod fake;
pub mod mf;
pub mod scrub;
mod silent;
pub mod sources;
#[cfg(test)]
mod tests;
pub mod wave;

pub use cover::Cover;
pub use engine::{Command, Engine, Event, Facts, Frame, Kind, Opened, PlayError, Sound};
pub use scrub::{Scrub, ShowingChanged};
pub use sources::{PlayerSources, player_sources};

use super::Place;
use super::picture::retire;
use super::room::Room;
use super::sources::Fut;
use super::states::{Waiting, copied_first};
use super::trouble::Trouble;
use crate::dialogs::media_tools::{self, CantPlay, CantPlayEvent};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::{i18n, t};
use engine::{across, next_speed};
use glint_core::archive::PasswordsInUse;
use glint_model::entries::{FileEntry, is_archived, is_off_disk};
use glint_model::errors::WithSources;
use glint_model::paths::into_text;
use glint_win::media::engine::{EngineError, MediaError};
use gpui_kit::{KeyBinding, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Task, actions};
use silent::Offer;
use std::cell::Cell;
use std::path::{Path, PathBuf};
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

/// The seconds the arrows seek, and Ctrl with them where the arrows go to another item (Quick Look).
pub(super) const SEEK_SMALL: f64 = 5.;
/// And J and L.
const SEEK_BIG: f64 = 10.;
/// How much the volume keys change the volume.
const VOLUME_STEP: f64 = 0.1;
/// The width of a recording's controls and waveform, in `space` steps (24 rem).
const NARROW: f32 = 96.;
/// The most a recording takes across Quick Look's card, in `space` steps (40 rem), its cover's side there, and what is
/// kept free around it.
const CARD: f32 = 160.;
const CARD_COVER: f32 = 36.;
const CARD_PADDING: f32 = 5.;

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
    /// Nothing is opened yet: a video's cover is there until it is to play.
    Covered,
    /// A file in an archive is being copied out to play.
    Extracting,
    /// The engine has the file (loading or playing).
    Playing,
    /// Windows can't play it: the card that makes a copy that it can.
    Cant(Entity<CantPlay>),
    /// It can't be played, and why.
    Failed(Trouble),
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

/// What is read of a file beside playing it: its cover, or a recording's waveform.
enum Beside<T> {
    /// It is being read.
    Coming,
    /// There is none, or it isn't read.
    None,
    Here(T),
}

impl<T> Beside<T> {
    fn here(&self) -> Option<&T> {
        match self {
            Beside::Here(it) => Some(it),
            Beside::Coming | Beside::None => None,
        }
    }

    fn is_coming(&self) -> bool {
        matches!(self, Beside::Coming)
    }
}

/// The sound level, and whether it is switched off.
#[derive(Clone, Copy)]
struct Volume {
    /// 0 to 1.
    level: f64,
    muted: bool,
}

impl Default for Volume {
    fn default() -> Self {
        Self {
            level: 1.,
            muted: false,
        }
    }
}

/// How the last song or video was left: the next one starts as loud.
impl Global for Volume {}

/// A video or a recording, playing.
pub struct PlayerView {
    entry: FileEntry,
    kind: Kind,
    /// Its file on disk, or the copy made of one in an archive. None until that is there.
    file: Option<PathBuf>,
    sources: PlayerSources,
    phase: Phase,
    engine: Option<Box<dyn Engine>>,
    /// The playable copy `CantPlay` made, when it did (`copy`).
    copy: Option<String>,
    facts: Facts,
    /// To install FFmpeg, while the video's sound needs that.
    offer: Option<Offer>,
    loaded: bool,
    position: f64,
    playback: Playback,
    /// While a file in an archive plays: Glint doesn't forget the password that opened it.
    in_use: Option<PasswordsInUse>,
    waiting: bool,
    volume: Volume,
    rate: f64,
    frame: Option<Frame>,
    /// A recording's cover, or a video's until its first frame is there.
    cover: Beside<Cover>,
    peaks: Beside<Arc<Vec<f32>>>,
    /// Where the player is, and so where its controls go.
    room: Room,
    /// Plays as soon as there is something to play.
    plays_at_once: bool,
    /// The space the picture may take, measured while drawing.
    area: Rc<Cell<Bounds<Pixels>>>,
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
    /// Of `waiting_card`, whose spinner is on a video's cover once that was pressed.
    waiting_watch: Keep<Subscription>,
    tasks: Vec<Task<()>>,
    events: Keep<Task<()>>,
    card_watch: Keep<Subscription>,
}

impl PlayerView {
    /// The player for `entry`, a video or a recording (`kind`). A file in an archive or on a phone is copied out first; the
    /// engine opens at once, off the UI thread, and the file's own work (the cover, the waveform, the transcript)
    /// starts beside it.
    pub fn new(entry: FileEntry, kind: Kind, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self::unopened(entry, kind, cx);
        view.begin(window, cx);
        view
    }

    /// The player for `entry`, a video, showing its cover until it is to play. Until then it doesn't open the file, or have
    /// it copied out of an archive.
    pub(super) fn covered(entry: FileEntry, cx: &mut Context<Self>) -> Self {
        let mut view = Self::unopened(entry, Kind::Video, cx);
        let still = (view.sources.still)(&view.entry);
        view.read_cover(still, cx);
        view
    }

    fn unopened(entry: FileEntry, kind: Kind, cx: &mut Context<Self>) -> Self {
        bind_keys(cx);
        let sources = player_sources(cx);
        let waiting_card = cx.new(|cx| Waiting::new(&entry, copied_first(&entry), cx));
        PlayerView {
            kind,
            file: None,
            sources,
            phase: Phase::Covered,
            engine: None,
            copy: None,
            facts: Facts::default(),
            offer: None,
            loaded: false,
            position: 0.,
            playback: Playback::Paused,
            in_use: None,
            waiting: false,
            volume: cx.try_global().copied().unwrap_or_default(),
            rate: 1.,
            frame: None,
            cover: Beside::None,
            peaks: Beside::None,
            room: Room::new(cx),
            plays_at_once: false,
            area: Rc::default(),
            asked: (0, 0),
            seek_track: Rc::new(Cell::new(Bounds::default())),
            volume_track: Rc::new(Cell::new(Bounds::default())),
            wave_track: Rc::new(Cell::new(Bounds::default())),
            drag: None,
            dragged_to: 0.,
            focus: cx.focus_handle().tab_stop(true),
            seek_focus: cx.focus_handle().tab_stop(true),
            volume_focus: cx.focus_handle().tab_stop(true),
            wave_focus: cx.focus_handle().tab_stop(true),
            waiting_card,
            tasks: Vec::new(),
            events: Keep::default(),
            card_watch: Keep::default(),
            waiting_watch: Keep::default(),
            entry,
        }
    }

    /// The player drawn at `place`, which says how much room there is for its tools.
    #[must_use]
    pub(super) fn at(mut self, place: Place, cx: &App) -> Self {
        self.room.is_at(place);
        self.plays_at_once = place == Place::QuickLook && crate::state::settings(cx).quick_look.plays;
        self.play_at_once();
        self
    }

    /// Plays what is open, when Quick Look opened it and Settings has it play by itself.
    fn play_at_once(&self) {
        if self.plays_at_once {
            self.send(Command::Play);
        }
    }

    /// Where it is, in seconds.
    #[must_use]
    pub fn position(&self) -> f64 {
        if self.drag == Some(Drag::Seek) {
            self.dragged_to
        } else {
            self.position
        }
    }

    /// Its length in seconds, 0 until the engine knows.
    #[cfg(test)]
    #[must_use]
    pub fn duration(&self) -> f64 {
        self.facts.duration
    }

    /// Whether it plays.
    #[cfg(test)]
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playback == Playback::Playing
    }

    /// Whether it reached the end.
    #[cfg(test)]
    #[must_use]
    pub fn is_ended(&self) -> bool {
        self.playback == Playback::Ended
    }

    /// Whether it is muted.
    #[cfg(test)]
    #[must_use]
    pub fn is_muted(&self) -> bool {
        self.volume.muted
    }

    /// The speed.
    #[cfg(test)]
    #[must_use]
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Whether a picture of the video has arrived.
    #[cfg(test)]
    #[must_use]
    pub fn has_frame(&self) -> bool {
        self.frame.is_some()
    }

    /// The waveform's bars once decoded.
    #[cfg(test)]
    #[must_use]
    pub fn waveform(&self) -> Option<&Arc<Vec<f32>>> {
        self.peaks.here()
    }

    /// Why it can't be played, once the engine said so and no copy was offered.
    #[cfg(test)]
    #[must_use]
    pub fn failure(&self) -> Option<&Trouble> {
        match &self.phase {
            Phase::Failed(trouble) => Some(trouble),
            _ => None,
        }
    }

    /// The card that offers a copy that plays, when Windows couldn't play the file as it is.
    #[cfg(test)]
    #[must_use]
    pub fn cant_play(&self) -> Option<&Entity<CantPlay>> {
        match &self.phase {
            Phase::Cant(card) => Some(card),
            _ => None,
        }
    }

    /// Opens the file to be played, which for one in an archive or on a phone is a copy made first.
    fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.clear();
        if !is_off_disk(&self.entry) {
            self.open(self.entry.path.clone(), window, cx);
            return;
        }
        self.phase = Phase::Extracting;
        let running = (self.sources.extract)(&self.entry.path);
        self.tasks.push(cx.spawn_in(window, async move |this, cx| {
            let copy = running.await;
            this.update_in(cx, |this, window, cx| match copy {
                Ok(path) => this.open(path, window, cx),
                Err(error) => this.give_up(Trouble::from(&error), cx),
            })
            .ok();
        }));
    }

    /// Plays the file at `path`, and reads what is shown beside a recording.
    fn open(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.start(&path, window, cx);
        if self.kind == Kind::Audio {
            let cover = (self.sources.cover)(&path);
            self.read_cover(cover, cx);
            self.read_waveform(&path, cx);
        }
        self.file = Some(path);
    }

    fn read_cover(&mut self, running: Fut<Option<Cover>>, cx: &Context<Self>) {
        self.set_cover(Beside::Coming);
        self.tasks.push(cx.spawn(async move |this, cx| {
            let cover = running.await;
            this.update(cx, |this, cx| {
                this.set_cover(cover.map_or(Beside::None, Beside::Here));
                cx.notify();
            })
            .ok();
        }));
    }

    /// The picture of the cover before it goes back from the GPU.
    fn set_cover(&mut self, cover: Beside<Cover>) {
        if let Beside::Here(before) = std::mem::replace(&mut self.cover, cover) {
            before.retire();
        }
    }

    /// Reads the waveform of the recording at `path`, unless it is a big one.
    fn read_waveform(&mut self, path: &Path, cx: &Context<Self>) {
        if self.entry.size > wave::MAX_BYTES {
            return;
        }
        let running = (self.sources.peaks)(path);
        self.peaks = Beside::Coming;
        self.tasks.push(cx.spawn(async move |this, cx| {
            // What Windows can't play has none, until there is a copy of it.
            let peaks = running.await.filter(|peaks| !peaks.is_empty());
            this.update(cx, |this, cx| {
                this.peaks = peaks.map_or(Beside::None, |peaks| Beside::Here(Arc::new(peaks)));
                cx.notify();
            })
            .ok();
        }));
    }

    /// Opens `path` in the engine and listens to it.
    fn start(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.reset();
        let Opened { engine, events } = (self.sources.open)(path, self.kind);
        self.engine = Some(engine);
        self.phase = Phase::Playing;
        if self.volume.level < 1. {
            self.send(Command::Volume(self.volume.level));
        }
        if self.volume.muted {
            self.send(Command::Muted(true));
        }
        if (self.rate - 1.).abs() > f64::EPSILON {
            self.send(Command::Rate(self.rate));
        }
        self.play_at_once();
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
        self.offer = None;
        self.loaded = false;
        self.position = 0.;
        self.playback = Playback::Paused;
        self.in_use = None;
        self.waiting = false;
        self.asked = (0, 0);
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
                self.offer_ffmpeg(cx);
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
                if let Some(frame) = self.engine.as_ref().and_then(|engine| engine.take_frame()) {
                    if let Some(old) = self.frame.replace(frame) {
                        retire(old.image);
                    }
                    if self.kind == Kind::Video {
                        self.set_cover(Beside::None);
                    }
                }
            }
            Event::Failed(error) => self.failed(&error, window, cx),
        }
        let uses = self.playback == Playback::Playing && is_archived(&self.entry);
        if uses != self.in_use.is_some() {
            self.in_use = uses.then(|| PasswordsInUse::of(&into_text(self.entry.path.clone())));
        }
    }

    /// Windows can't play it. When the file itself is why, the card makes a copy that plays (once); anything else is
    /// said.
    fn failed(&mut self, error: &PlayError, window: &mut Window, cx: &mut Context<Self>) {
        glint_core::crash::note(format_args!("Windows couldn't play a file: {}", WithSources(error)));
        self.engine = None;
        self.pause_state();
        self.retire_frame();
        let trouble = match error {
            PlayError::Thread(_)
            | PlayError::Engine(
                EngineError::ResourceLost
                | EngineError::Stopped {
                    error: MediaError::Aborted | MediaError::Network,
                    ..
                },
            ) => Trouble::broken_off(),
            PlayError::Engine(EngineError::Stopped {
                error: MediaError::Encrypted,
                ..
            }) => Trouble::new(t!("It's copy-protected.")),
            PlayError::Engine(error) if error.is_no_device() => Trouble::new(silent::no_device()).passing(),
            PlayError::Engine(_) => {
                if self.copy.is_none()
                    && let Some(file) = self.file.clone()
                {
                    self.offer_a_copy(file, window, cx);
                    return;
                }
                Trouble::new(t!("It's damaged, or Windows has no codec for it."))
            }
        };
        let headline = match self.kind {
            Kind::Video => t!("This video can't be played here"),
            Kind::Audio => t!("This recording can't be played here"),
        };
        self.give_up(trouble.headed(headline).with_raw(&WithSources(error)), cx);
    }

    /// Shows the card that makes a copy of `file` that plays, and plays the copy once it is made.
    fn offer_a_copy(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // The copy is made by a tool that takes the path as text.
        let card = media_tools::cant_play(cx, into_text(file), self.kind, self.entry.size);
        self.card_watch.hold(
            cx.subscribe_in(&card, window, |this, _, event: &CantPlayEvent, window, cx| {
                let CantPlayEvent::Ready(path) = event;
                this.copy = Some(path.clone());
                this.card_watch.hold(None);
                let path = Path::new(path);
                this.start(path, window, cx);
                if this.kind == Kind::Audio && this.peaks.here().is_none() {
                    this.read_waveform(path, cx);
                }
                cx.notify();
            }),
        );
        self.phase = Phase::Cant(card);
        cx.notify();
    }

    fn give_up(&mut self, trouble: Trouble, cx: &mut Context<Self>) {
        self.engine = None;
        self.phase = Phase::Failed(trouble);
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
    pub fn toggle_play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.phase, Phase::Covered) {
            self.uncover(window, cx);
        } else if self.playback == Playback::Playing {
            self.pause(cx);
        } else {
            self.play(cx);
        }
    }

    /// Opens the video that the cover stands for, and plays it.
    fn uncover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.cover.is_coming() {
            // It isn't waited for any more once the file is opened.
            self.set_cover(Beside::None);
        }
        // Its clock starts now.
        self.waiting_card = cx.new(|cx| Waiting::new(&self.entry, copied_first(&self.entry), cx));
        self.waiting_watch
            .hold(cx.observe(&self.waiting_card, |_, _, cx| cx.notify()));
        self.plays_at_once = true;
        self.begin(window, cx);
        cx.notify();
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

    /// Goes on by `delta` seconds, or back below zero.
    fn go_by(&mut self, delta: f64, cx: &mut Context<Self>) {
        let now = self.position();
        self.seek(now + delta, cx);
    }

    /// Sets the volume, 0 to 1; raising it from nothing unmutes. The next song or video begins as loud, so one whose sound
    /// can't be played leaves it as it is.
    pub fn set_volume(&mut self, volume: f64, cx: &mut Context<Self>) {
        if self.why_silent().is_some() {
            return;
        }
        let volume = volume.clamp(0., 1.);
        self.volume.level = volume;
        self.send(Command::Volume(volume));
        if self.volume.muted && volume > 0. {
            self.volume.muted = false;
            self.send(Command::Muted(false));
        }
        cx.set_global(self.volume);
        cx.notify();
    }

    /// The mute button and M.
    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        if self.why_silent().is_some() {
            return;
        }
        self.volume.muted = !self.volume.muted;
        self.send(Command::Muted(self.volume.muted));
        cx.set_global(self.volume);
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
        let area = self.area.get().size;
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
        self.set_cover(Beside::None);
    }
}
