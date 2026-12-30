//! What the player asks of the thing that plays, and what it hears back; the numbers it works out around that.
//!
//! The real engine is Media Foundation's media engine ([`super::mf`]); a test uses a fake (`super::fake`).
//! Both are an [`Engine`]: the view sends it [`Command`]s (never waiting for an answer) and reads the
//! [`Event`]s it sends back on a channel, and takes the newest picture with [`Engine::take_frame`].

use glint_model::format::format_number;
use glint_win::media::engine::EngineError;
use gpui_kit::RenderImage;
use std::sync::Arc;

/// Video, or sound alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Pictures and sound.
    Video,
    /// Sound only: the engine makes no frames.
    Audio,
}

/// What the view asks the engine to do. Asking never waits.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// `play()`.
    Play,
    /// `pause()`.
    Pause,
    /// Go to `seconds`.
    Seek(f64),
    /// `volume`, 0 to 1.
    Volume(f64),
    /// `muted`.
    Muted(bool),
    /// How fast it plays (1 is normal speed).
    Rate(f64),
    /// The biggest box, in device pixels, a picture is wanted in: the engine scales to it on the GPU, so what is
    /// copied out grows with the preview, not with the video.
    Frame {
        /// Width in device pixels.
        width: u32,
        /// Height in device pixels.
        height: u32,
    },
    /// Look for FFmpeg once more, which a video's sound needs ([`Sound::NeedsFfmpeg`]). The video goes on where it is.
    TrySound,
}

/// What there is to hear of a file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    /// It has no sound.
    #[default]
    None,
    /// Its sound plays.
    Plays,
    /// Windows can't decode the video's sound, and FFmpeg, which may, isn't installed.
    NeedsFfmpeg,
    /// Neither can decode the video's sound.
    Unplayable,
    /// Windows has no device to play the video's sound on.
    NoDevice,
}

/// What the engine learned about the file once it could read its start (`loadedmetadata`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Facts {
    /// Seconds; 0 when it isn't known (a stream).
    pub duration: f64,
    /// The video's size in pixels, 0 for sound.
    pub width: u32,
    /// The video's height in pixels.
    pub height: u32,
    /// There is a picture to show.
    pub has_video: bool,
    /// What there is to hear.
    pub sound: Sound,
}

/// What the engine tells the view, in order.
#[derive(Debug)]
pub enum Event {
    /// The file is open: its length and shape (`loadedmetadata`, `durationchange`).
    Loaded(Facts),
    /// Where it is, in seconds (`timeupdate`; sent about twenty times a second while it plays, and at once after
    /// a seek).
    Time(f64),
    /// It plays, or it stopped (`playing`, `pause`).
    Playing(bool),
    /// It reached the end (`ended`).
    Ended,
    /// It is waiting for data (`waiting`), or has it again.
    Waiting(bool),
    /// A new picture is ready: [`Engine::take_frame`] has it.
    Frame,
    /// It can't be played (`error`), or the engine couldn't be set up for it.
    Failed(PlayError),
}

/// Why a file can't be played.
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    /// The thread the engine plays on couldn't be started.
    #[error("the player's thread couldn't be started")]
    Thread(#[source] std::io::Error),
    /// Windows' media engine couldn't open or play the file.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

/// A picture of the video, already scaled to the size it is drawn at, in the BGRA GPUI draws.
#[derive(Clone)]
pub struct Frame {
    /// The pixels.
    pub image: Arc<RenderImage>,
    /// Its size in device pixels.
    pub width: u32,
    /// Its height in device pixels.
    pub height: u32,
}

/// Something that plays a file. The view owns one; letting go of it stops the sound and frees everything.
pub trait Engine {
    /// Asks it to do something. Never waits.
    fn send(&self, command: Command);
    /// The newest picture, once: asking again gives nothing until the next [`Event::Frame`].
    fn take_frame(&self) -> Option<Frame>;
}

/// An engine and the channel its events come on.
pub struct Opened {
    /// The engine.
    pub engine: Box<dyn Engine>,
    /// Its events.
    pub events: async_channel::Receiver<Event>,
}

/// The speeds the speed button goes through (Chromium's own menu, less 0.25 and 1.75).
pub const SPEEDS: [f64; 6] = [0.5, 0.75, 1., 1.25, 1.5, 2.];

/// The speed after `rate` in [`SPEEDS`], and the first after the last.
#[must_use]
pub fn next_speed(rate: f64) -> f64 {
    SPEEDS
        .iter()
        .copied()
        .find(|speed| *speed > rate + 1e-9)
        .unwrap_or(SPEEDS[0])
}

/// `1×`, `1.25×`: a speed as the button says it.
#[must_use]
pub fn speed_label(rate: f64) -> String {
    format!("{}×", format_number((rate * 100.).round() / 100.))
}

/// 3:07, or 1:02:09, from milliseconds.
#[must_use]
pub fn clock_ms(ms: u64) -> String {
    let s = ms / 1000;
    let (h, m, sec) = (s / 3600, (s % 3600) / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// [`clock_ms`] of a time in seconds (negative and not-a-number times are 0).
#[must_use]
pub fn clock(seconds: f64) -> String {
    if seconds.is_finite() && seconds > 0. {
        clock_ms(glint_model::num::saturating_u64(seconds * 1000.))
    } else {
        clock_ms(0)
    }
}

/// How far across a track of `width` the pointer at `x` is (0 to 1), from the track's `start` edge; the track
/// runs from the right edge in right to left.
#[must_use]
pub fn across(x: f32, left: f32, width: f32, rtl: bool) -> f64 {
    if width <= 0. {
        return 0.;
    }
    let fraction = f64::from(((x - left) / width).clamp(0., 1.));
    if rtl { 1. - fraction } else { fraction }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_times_read() {
        assert_eq!(clock_ms(0), "0:00");
        assert_eq!(clock_ms(187_000), "3:07");
        assert_eq!(clock_ms(3_729_000), "1:02:09");
        assert_eq!(clock_ms(59_999), "0:59");
        assert_eq!(clock(f64::NAN), "0:00");
        assert_eq!(clock(-4.), "0:00");
        assert_eq!(clock(61.5), "1:01");
    }

    #[test]
    fn the_speed_button_goes_round() {
        assert_eq!(next_speed(1.), 1.25);
        assert_eq!(next_speed(2.), 0.5);
        assert_eq!(next_speed(0.9), 1.);
        assert_eq!(speed_label(1.), "1×");
        assert_eq!(speed_label(1.25), "1.25×");
        assert_eq!(speed_label(0.5), "0.5×");
    }

    #[test]
    fn a_pointer_across_a_track_gives_a_fraction_that_mirrors_in_arabic() {
        assert_eq!(across(150., 100., 200., false), 0.25);
        assert_eq!(across(150., 100., 200., true), 0.75);
        assert_eq!(across(50., 100., 200., false), 0.);
        assert_eq!(across(900., 100., 200., false), 1.);
        assert_eq!(across(5., 0., 0., false), 0.);
    }
}
