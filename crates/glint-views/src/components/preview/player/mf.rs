//! The real engine: glint-win's Media Foundation media engine, on a thread of its own.
//!
//! The engine plays on the thread that serves its inbox (`glint_win::media::engine`). This module starts that thread
//! and has it leave each picture in a slot as an image GPUI draws, so the view only holds an [`MfEngine`], which sends
//! the engine commands and reads the slot. Dropping the handle stops the thread, and the engine pauses and shuts down
//! first, so a closed preview never goes on playing.
//!
//! A video's sound that Windows can't decode is decoded by FFmpeg while the video plays.
//!
//! Nothing here is called from a GPUI callback with a GPUI window in hand.

use super::engine::{Command, Engine, Event, Facts, Frame, Kind, Opened, PlayError, Sound};
use crate::unheard::{Unheard, unheard};
use glint_core::media_tools::{self, FfmpegSound};
use glint_model::errors::WithSources;
use glint_win::media::engine::{self as media_engine, Decoder, Listener, Remote};
use gpui_kit::RenderImage;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The newest picture, and whether the view has been told about it.
#[derive(Default)]
struct Slot {
    frame: Mutex<Option<Frame>>,
}

/// The handle the view holds. Dropping it stops the thread, and with it the sound.
pub struct MfEngine {
    remote: Remote,
    slot: Arc<Slot>,
}

impl Engine for MfEngine {
    fn send(&self, command: Command) {
        self.remote.send(engine_command(&command));
    }

    fn take_frame(&self) -> Option<Frame> {
        self.slot.frame.lock().ok().and_then(|mut frame| frame.take())
    }
}

/// Opens `path` on a thread of its own. The result is at once; whether Windows can play the file comes as an
/// event ([`Event::Loaded`] or [`Event::Failed`]).
#[must_use]
pub fn open(path: &Path, kind: Kind) -> Opened {
    let (remote, inbox) = media_engine::channel();
    let (events, heard) = async_channel::unbounded();
    let slot = Arc::new(Slot::default());
    let link = Link {
        path: path.to_path_buf(),
        events: events.clone(),
        slot: slot.clone(),
        needs_ffmpeg: Cell::new(false),
    };
    let kind = engine_kind(kind);
    let started = std::thread::Builder::new()
        .name("glint-player".into())
        .spawn(move || inbox.play(&link.path, kind, &link));
    if let Err(error) = started {
        // `heard` is still here, and the channel unbounded: the view hears it once it reads the events.
        unheard(events.try_send(Event::Failed(PlayError::Thread(error))), Unheard::Left);
    }
    Opened {
        engine: Box::new(MfEngine { remote, slot }),
        events: heard,
    }
}

/// Where the thread puts what it has to say, and gets the sound that Windows can't decode.
struct Link {
    path: PathBuf,
    events: async_channel::Sender<Event>,
    slot: Arc<Slot>,
    /// Whether FFmpeg was wanted for the video's sound and isn't installed.
    needs_ffmpeg: Cell<bool>,
}

impl Link {
    fn emit(&self, event: Event) {
        // The channel is unbounded: a send fails only once the view has let go of the player.
        unheard(self.events.try_send(event), Unheard::Left);
    }

    /// Leaves a picture for the view, and says so unless it hasn't taken the last one yet.
    fn show(&self, frame: Frame) {
        let fresh = match self.slot.frame.lock() {
            Ok(mut slot) => slot.replace(frame).is_none(),
            Err(_) => false,
        };
        if fresh {
            self.emit(Event::Frame);
        }
    }
}

impl Listener for Link {
    fn heard(&self, event: media_engine::Event) {
        match event {
            // The view learns of it from `Loaded`, which says there is no video.
            media_engine::Event::NoDevice(error) => {
                glint_core::crash::note(format_args!("a video plays without pictures: {}", WithSources(&error)));
            }
            // And of this one, which says what there is to hear.
            media_engine::Event::NoSound(error) => {
                glint_core::crash::note(format_args!("a video plays without its sound: {}", WithSources(&error)));
            }
            media_engine::Event::Loaded(facts) => {
                self.emit(Event::Loaded(facts_of(&facts, self.needs_ffmpeg.get())));
            }
            media_engine::Event::Time(at) => self.emit(Event::Time(at.as_secs_f64())),
            media_engine::Event::Playing(playing) => self.emit(Event::Playing(playing)),
            media_engine::Event::Ended => self.emit(Event::Ended),
            media_engine::Event::Waiting(waiting) => self.emit(Event::Waiting(waiting)),
            media_engine::Event::Frame(frame) => {
                let (width, height) = (frame.width(), frame.height());
                if let Some(image) = bgra_image(width, height, frame.into_bgra()) {
                    self.show(Frame { image, width, height });
                }
            }
            media_engine::Event::Failed(error) => self.emit(Event::Failed(error.into())),
        }
    }

    fn is_closed(&self) -> bool {
        self.events.is_closed()
    }

    fn decoder(&self) -> Option<Box<dyn Decoder>> {
        let sound = FfmpegSound::of(&self.path);
        self.needs_ffmpeg.set(matches!(sound, Err(media_tools::Error::Tool(_))));
        match sound {
            Ok(sound) => Some(Box::new(sound)),
            Err(media_tools::Error::Tool(_)) => None,
            Err(error) => {
                glint_core::crash::note(format_args!(
                    "FFmpeg can't read a video's sound: {}",
                    WithSources(&error)
                ));
                None
            }
        }
    }
}

/// The player's kind of file, as the engine takes it.
fn engine_kind(kind: Kind) -> media_engine::Kind {
    match kind {
        Kind::Video => media_engine::Kind::Video,
        Kind::Audio => media_engine::Kind::Audio,
    }
}

/// The view's command, as the engine takes it.
fn engine_command(command: &Command) -> media_engine::Command {
    match *command {
        Command::Play => media_engine::Command::Play,
        Command::Pause => media_engine::Command::Pause,
        Command::Seek(seconds) => media_engine::Command::Seek(time_at(seconds)),
        Command::Volume(volume) => media_engine::Command::Volume(volume),
        Command::Muted(muted) => media_engine::Command::Muted(muted),
        Command::Rate(rate) => media_engine::Command::Rate(rate),
        Command::Frame { width, height } => media_engine::Command::Frame { width, height },
        Command::TrySound => media_engine::Command::TrySound,
    }
}

/// A time in seconds from the start as a duration: negative and not-a-number times are the start, and a time too
/// long for a duration is the longest one.
fn time_at(seconds: f64) -> Duration {
    Duration::try_from_secs_f64(seconds.max(0.)).unwrap_or(Duration::MAX)
}

/// What the engine learned about the file, as the view reads it. `needs_ffmpeg` is whether FFmpeg wasn't there for a sound
/// that Windows can't decode.
fn facts_of(facts: &media_engine::Facts, needs_ffmpeg: bool) -> Facts {
    Facts {
        duration: facts.duration.map_or(0., |length| length.as_secs_f64()),
        width: facts.width,
        height: facts.height,
        has_video: facts.has_video,
        sound: match facts.sound {
            media_engine::Sound::None => Sound::None,
            media_engine::Sound::Plays => Sound::Plays,
            media_engine::Sound::Unplayable if needs_ffmpeg => Sound::NeedsFfmpeg,
            media_engine::Sound::Unplayable => Sound::Unplayable,
            media_engine::Sound::NoDevice => Sound::NoDevice,
        },
    }
}

/// Pixels in GPUI's order (BGRA) as an image to draw.
#[must_use]
pub fn bgra_image(width: u32, height: u32, bytes: Vec<u8>) -> Option<Arc<RenderImage>> {
    // GPUI keeps its pictures as BGRA in a buffer typed RGBA: the bytes are not swapped.
    let buffer = image::RgbaImage::from_raw(width, height, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_become_an_image_of_the_right_size() {
        let image = bgra_image(2, 1, vec![0, 0, 255, 255, 255, 0, 0, 255]).expect("an image");
        assert_eq!(image.size(0).width.0, 2);
        assert_eq!(image.as_bytes(0).map(<[u8]>::len), Some(8));
        assert!(bgra_image(2, 2, vec![0; 4]).is_none(), "too few pixels");
    }

    #[test]
    fn a_seek_goes_to_a_time_from_the_start() {
        assert_eq!(time_at(1.5), Duration::from_millis(1500));
        assert_eq!(time_at(-4.), Duration::ZERO);
        assert_eq!(time_at(f64::NAN), Duration::ZERO);
        assert_eq!(time_at(f64::INFINITY), Duration::MAX);
    }

    #[test]
    fn a_length_reads_in_seconds_and_an_unknown_one_as_0() {
        let stream = media_engine::Facts::default();
        assert_eq!(facts_of(&stream, false).duration, 0.);
        let song = media_engine::Facts {
            duration: Some(Duration::from_millis(2500)),
            ..stream
        };
        assert_eq!(facts_of(&song, false).duration, 2.5);
    }

    #[test]
    fn a_sound_needs_ffmpeg_only_while_nothing_else_plays_it() {
        let heard = |sound, needs_ffmpeg| {
            let facts = media_engine::Facts {
                sound,
                ..Default::default()
            };
            facts_of(&facts, needs_ffmpeg).sound
        };
        assert_eq!(heard(media_engine::Sound::Unplayable, true), Sound::NeedsFfmpeg);
        assert_eq!(heard(media_engine::Sound::Unplayable, false), Sound::Unplayable);
        assert_eq!(heard(media_engine::Sound::Plays, true), Sound::Plays);
        assert_eq!(heard(media_engine::Sound::NoDevice, true), Sound::NoDevice);
    }
}
