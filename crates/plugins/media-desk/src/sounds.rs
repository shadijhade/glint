//! Ways to encode a sound.

use crate::clip::Sound;
use crate::encoders::Quality;
use crate::ffmpeg::Options;
use glint_plugin::js;

/// What a sound can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundCodec {
    /// As in an MP4.
    Aac,
    /// The oldest, which plays everywhere.
    Mp3,
    /// The smallest.
    Opus,
    /// As in an Ogg.
    Vorbis,
    /// Without loss.
    Flac,
    /// As it is heard, number for number.
    Pcm,
}

/// What takes a `sound` along into another file of the type `kind` that it is in. It is copied, but for two kinds in an AVI:
/// ffmpeg would write wrong times for them, and they would play too fast.
#[must_use]
pub fn taken_along(sound: &Sound, kind: &str) -> Options {
    let is_mistimed = kind == "avi" && matches!(&*sound.of.codec, "aac" | "mp2");
    if is_mistimed {
        sound_options(SoundCodec::Mp3, sound, Quality::High)
    } else {
        Options::copy()
    }
}

/// What makes a `sound` one of this `codec`.
#[must_use]
pub fn sound_options(codec: SoundCodec, sound: &Sound, quality: Quality) -> Options {
    let (channels, is_deep) = (sound.channels, sound.bits > 16.0);
    let options = Options::default();
    // So many bits for each channel in a second, by the quality.
    let bits = |high: f64, good: f64, small: f64, channels: f64| js::text(quality.of(high, good, small) * channels);
    match codec {
        SoundCodec::Aac => options
            .with("c", "aac")
            .with("b", bits(128_000.0, 80_000.0, 48_000.0, channels)),
        SoundCodec::Opus => {
            // It knows no speakers at the sides. When ffmpeg is told how many there are, it takes those at the back.
            let channels = if [1.0, 2.0, 6.0, 8.0].contains(&channels) {
                channels
            } else {
                2.0
            };
            options
                .with("c", "libopus")
                .with("b", bits(96_000.0, 64_000.0, 40_000.0, channels))
                .with("ac", js::text(channels))
                .with("ar", 48_000)
        }
        // The best of LAME's qualities is 0, and the best of Vorbis' is 10.
        SoundCodec::Mp3 => options.with("c", "libmp3lame").with("q", quality.of(0, 2, 5)),
        SoundCodec::Vorbis => options.with("c", "libvorbis").with("q", quality.of(8, 6, 3)),
        SoundCodec::Flac => options
            .with("c", "flac")
            .with("sample_fmt", if is_deep { "s32" } else { "s16" }),
        SoundCodec::Pcm => options.with("c", if is_deep { "pcm_s24le" } else { "pcm_s16le" }),
    }
}
