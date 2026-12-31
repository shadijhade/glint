//! A fake engine and fake sources for the player's tests: what was asked of the engine is recorded, and the test
//! says what the engine answers.

use super::cover::Cover;
use super::engine::{Command, Engine, Event, Facts, Frame, Kind, Opened, PlayError, Sound};
use super::sources::PlayerSources;
use crate::components::preview::sources::{ArchiveError, Fut};
use crate::components::settings::Backend;
use glint_core::archive::Failure;
use glint_core::scrub::VideoFrame;
use glint_win::media::engine::{EngineError, MediaError};
use gpui_kit::{App, RenderImage};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

/// What the tests see of the engine the view opened.
#[derive(Default)]
pub(super) struct Opening {
    /// Every command sent, in order.
    pub commands: Mutex<Vec<Command>>,
    /// The picture [`Engine::take_frame`] gives next.
    pub frame: Mutex<Option<Frame>>,
    /// Where the test speaks for the engine.
    pub events: RefCell<Option<async_channel::Sender<Event>>>,
    /// The path and kind it was opened with, one entry for each open.
    pub opened: RefCell<Vec<(PathBuf, Kind)>>,
    /// Set when the view let the engine go.
    pub dropped: Mutex<bool>,
    /// It plays and pauses when it is told to, and says so by itself.
    pub obeys: Cell<bool>,
}

impl Opening {
    /// Speaks for the engine.
    pub(super) fn say(&self, event: Event) {
        if let Some(events) = self.events.borrow().as_ref() {
            events.try_send(event).ok();
        }
    }

    /// Hands the view a picture and says there is one.
    pub(super) fn show(&self, image: Arc<RenderImage>, width: u32, height: u32) {
        if let Ok(mut slot) = self.frame.lock() {
            *slot = Some(Frame { image, width, height });
        }
        self.say(Event::Frame);
    }

    /// The commands sent so far.
    pub(super) fn sent(&self) -> Vec<Command> {
        self.commands.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// Whether this command was ever sent.
    pub(super) fn was_sent(&self, command: &Command) -> bool {
        self.sent().contains(command)
    }

    /// The last command of a kind, tested by `pick`.
    pub(super) fn last<T>(&self, pick: impl Fn(&Command) -> Option<T>) -> Option<T> {
        self.sent().iter().rev().find_map(pick)
    }

    /// Whether the engine has been let go of.
    pub(super) fn is_dropped(&self) -> bool {
        self.dropped.lock().is_ok_and(|d| *d)
    }
}

struct Fake {
    opening: Rc<Opening>,
}

impl Engine for Fake {
    fn send(&self, command: Command) {
        if self.opening.obeys.get() && matches!(command, Command::Play | Command::Pause) {
            self.opening.say(Event::Playing(command == Command::Play));
        }
        if let Ok(mut sent) = self.opening.commands.lock() {
            sent.push(command);
        }
    }

    fn take_frame(&self) -> Option<Frame> {
        self.opening.frame.lock().ok().and_then(|mut f| f.take())
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        if let Ok(mut dropped) = self.opening.dropped.lock() {
            *dropped = true;
        }
    }
}

/// A picture of one colour, for a frame.
pub(super) fn picture(width: u32, height: u32, bgra: [u8; 4]) -> Arc<RenderImage> {
    let bytes: Vec<u8> = bgra
        .iter()
        .copied()
        .cycle()
        .take(width as usize * height as usize * 4)
        .collect();
    super::mf::bgra_image(width, height, bytes).expect("a picture")
}

/// A song's facts.
pub(super) fn song(duration: f64) -> Facts {
    Facts {
        duration,
        width: 0,
        height: 0,
        has_video: false,
        sound: Sound::Plays,
    }
}

/// A video's facts.
pub(super) fn film(duration: f64, width: u32, height: u32) -> Facts {
    Facts {
        duration,
        width,
        height,
        has_video: true,
        sound: Sound::Plays,
    }
}

/// A frame of a video that takes `seconds`, as core reads it for a tile's scrub: its red grows with its `place`.
pub(super) fn frame(place: u8, seconds: f64) -> VideoFrame {
    VideoFrame {
        place: place.into(),
        width: 4,
        height: 2,
        seconds,
        bgra: [30, 20, place * 10, 255].repeat(8),
    }
}

/// The engine stopping with `error`, as Windows' does on a file it can't play.
pub(super) fn stopped(error: MediaError) -> Event {
    Event::Failed(PlayError::Engine(EngineError::Stopped { error, code: None }))
}

/// What the fake sources answer.
#[derive(Default)]
pub(super) struct Answers {
    /// The waveform's bars.
    pub peaks: RefCell<Option<Vec<f32>>>,
    /// The files whose waveform and whose cover were asked for.
    pub drawn: RefCell<Vec<PathBuf>>,
    pub covered: RefCell<Vec<PathBuf>>,
    /// A song's cover, or the picture of a video.
    pub cover: RefCell<Option<Arc<RenderImage>>>,
    /// The temp copy an archived file is extracted to, or why it wasn't.
    pub extracted: RefCell<Option<Result<PathBuf, Failure>>>,
    /// The length in seconds of the videos whose frames a tile's scrub reads. They can't be read without one.
    pub frames: Cell<Option<f64>>,
    /// What installs FFmpeg, for a player that is made after it is set.
    pub tools: RefCell<Option<Arc<dyn Backend>>>,
}

/// Has every player from now on play with a fake engine, for the tests of what a player is in. A recording has a cover
/// and a waveform. What it gives stops the player that was opened last, as a file does that can't be played.
pub(in crate::components::preview) fn plays_all(cx: &mut App) -> impl Fn() + use<> {
    let (opening, answers) = (Rc::new(Opening::default()), Answers::default());
    opening.obeys.set(true);
    *answers.cover.borrow_mut() = Some(picture(64, 64, [1, 2, 3, 255]));
    *answers.peaks.borrow_mut() = Some(vec![0.5; 10]);
    super::sources::init_with(cx, sources(&opening, &Rc::new(answers)));
    move || opening.say(stopped(MediaError::Decode))
}

/// Fake sources that open [`Opening`]s and answer from [`Answers`].
pub(super) fn sources(opening: &Rc<Opening>, answers: &Rc<Answers>) -> PlayerSources {
    let open_in = opening.clone();
    let (peaks, cover, extract, frames) = (answers.clone(), answers.clone(), answers.clone(), answers.clone());
    let still = answers.clone();
    PlayerSources {
        open: Rc::new(move |path, kind| {
            open_in.opened.borrow_mut().push((path.to_path_buf(), kind));
            let (sender, events) = async_channel::unbounded();
            *open_in.events.borrow_mut() = Some(sender);
            if let Ok(mut dropped) = open_in.dropped.lock() {
                *dropped = false;
            }
            Opened {
                engine: Box::new(Fake {
                    opening: open_in.clone(),
                }),
                events,
            }
        }),
        peaks: Rc::new(move |path| {
            peaks.drawn.borrow_mut().push(path.to_path_buf());
            let bars = peaks.peaks.borrow().clone();
            Box::pin(async move { bars })
        }),
        cover: Rc::new(move |path| {
            cover.covered.borrow_mut().push(path.to_path_buf());
            let cover = cover.cover.borrow().clone();
            Box::pin(async move { cover.map(Cover::new) })
        }),
        still: Rc::new(move |video| {
            still.covered.borrow_mut().push(video.path.clone());
            let still = still.cover.borrow().clone();
            Box::pin(async move { still.map(Cover::new) })
        }),
        extract: Rc::new(move |_| -> Fut<Result<PathBuf, ArchiveError>> {
            let made = match extract.extracted.borrow().clone() {
                Some(answer) => answer.map_err(|failure| ArchiveError::Archive(failure.into())),
                None => Err(ArchiveError::Archive(glint_core::archive::Error::NotInArchive)),
            };
            Box::pin(async move { made })
        }),
        frames: Rc::new(move |strip| {
            let (sender, read) = async_channel::unbounded();
            if let Some(seconds) = frames.frames.get() {
                for (place, _) in (0u8..).zip(strip.there).filter(|(_, there)| !there) {
                    sender.try_send(frame(place, seconds)).ok();
                }
            }
            read
        }),
        tools: answers.tools.borrow().clone(),
    }
}
