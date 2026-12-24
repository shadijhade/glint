//! A recording's waveform under its player: how loud each stretch of it is, and where it is playing.
//!
//! Media Foundation's source reader decodes the file, on a thread of its own, to 16-bit sound at 22,050 Hz (a tenth of
//! the data a recording usually has), and [`Peaks`] keeps the loudest sample of every 1,024 frames, which
//! [`Peaks::finish`] folds into the 480 bars. Recordings over [`MAX_BYTES`] aren't decoded.

use glint_model::num::{nearest_f32, nearest_f64, saturating_usize};
use gpui_kit::{Bounds, Hsla, IntoElement, Pixels, Styled as _, canvas, fill, point, px, size};
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFAudioFormat_PCM, MFMediaType_Audio,
};
// Looked up, not linked (glint-win's media.rs): Windows' N editions have no Media Foundation.
use glint_win::CallError;
use glint_win::media::{self, SourceReader, Startup};

/// Recordings up to this size are decoded for their waveform (`MAX_BYTES`).
pub const MAX_BYTES: u64 = 80 * 1024 * 1024;
/// How many bars the waveform has (`BARS`).
pub const BARS: usize = 480;
/// Frames of sound the loudest sample is kept for, before the blocks are folded into bars.
const BLOCK: usize = 1024;

/// The loudest sample of stretches of a recording, as it is decoded.
pub struct Peaks {
    channels: usize,
    in_block: usize,
    loudest: f32,
    blocks: Vec<f32>,
}

impl Peaks {
    /// For sound of `channels` channels (only the first two count).
    #[must_use]
    pub fn new(channels: usize) -> Self {
        Peaks {
            channels: channels.max(1),
            in_block: 0,
            loudest: 0.,
            blocks: Vec::new(),
        }
    }

    /// One sample, 0 to 1 (its size, not its sign), of `channel` in the frame being read. Samples come in frame
    /// order: channel 0, 1, … then the next frame.
    pub fn sample(&mut self, channel: usize, level: f32) {
        if channel < 2 && level > self.loudest {
            self.loudest = level;
        }
        if channel + 1 == self.channels {
            self.in_block += 1;
            if self.in_block == BLOCK {
                self.blocks.push(self.loudest);
                self.loudest = 0.;
                self.in_block = 0;
            }
        }
    }

    /// The bars: the loudest block in each of `bars` equal stretches, as a fraction of the loudest of all. Empty
    /// when no sound was read.
    pub fn finish(mut self, bars: usize) -> Vec<f32> {
        if self.in_block > 0 {
            self.blocks.push(self.loudest);
        }
        let n = self.blocks.len();
        if n == 0 || bars == 0 {
            return Vec::new();
        }
        let folded: Vec<f32> = (0..bars)
            .map(|bar| {
                let lo = bar * n / bars;
                let hi = ((bar + 1) * n / bars).max(lo + 1).min(n);
                self.blocks[lo..hi].iter().copied().fold(0., f32::max)
            })
            .collect();
        // `reduce(max) || 1`: a silent recording stays flat.
        let top = folded.iter().copied().fold(0., f32::max);
        let top = if top > 0. { top } else { 1. };
        folded.into_iter().map(|v| v / top).collect()
    }
}

/// How loud one sample of `bits` bits is, 0 to 1 (PCM integers; 8-bit sound is unsigned).
fn level(bytes: &[u8], bits: usize) -> f32 {
    match (bits, bytes) {
        (8, [b, ..]) => (f32::from(*b) - 128.).abs() / 128.,
        (16, [lo, hi, ..]) => f32::from(i16::from_le_bytes([*lo, *hi])).abs() / 32768.,
        (24, [a, b, c, ..]) => nearest_f32((i32::from_le_bytes([0, *a, *b, *c]) >> 8).unsigned_abs()) / 8_388_608.,
        (32, [a, b, c, d, ..]) => nearest_f32(f64::from(i32::from_le_bytes([*a, *b, *c, *d])).abs()) / 2f32.powi(31),
        _ => 0.,
    }
}

/// Why a recording's waveform couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum WaveError {
    /// Media Foundation didn't start, or it couldn't open the file, find its sound, or decode it.
    #[error(transparent)]
    Call(#[from] CallError),
    /// Windows decoded the sound to samples of a size the waveform doesn't read.
    #[error("Windows decoded the sound to {0}-bit samples, which the waveform doesn't read")]
    SampleSize(usize),
    /// Windows' decoding of the sound failed before its end.
    #[error("Windows stopped decoding the sound before its end")]
    Stopped,
    /// The file gave no samples to draw.
    #[error("the file gave no samples to draw")]
    NoSamples,
}

/// The recording's waveform: [`BARS`] bars from 0 to 1. On a thread that has nothing else of COM's or Media
/// Foundation's.
///
/// # Errors
///
/// When Media Foundation can't start, or `decode` fails.
pub fn peaks_of(path: &Path) -> Result<Vec<f32>, WaveError> {
    glint_win::com::mta();
    let _running = media::start(Startup::Lite)?;
    // Media Foundation stays started until `_running` is dropped, after `decode` has dropped what it made.
    decode(path)
}

/// Reads the sound through a source reader into [`Peaks`].
///
/// # Errors
///
/// When Windows can't read the file, it has no sound, or reading its samples fails.
fn decode(path: &Path) -> Result<Vec<f32>, WaveError> {
    let reader = SourceReader::open(path, None)?;
    let stream = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0.cast_unsigned();
    reader.select(MF_SOURCE_READER_ALL_STREAMS.0.cast_unsigned(), false)?;
    reader.select(stream, true)?;
    // 16-bit stereo at 22,050 Hz if the converter can; else whatever PCM the decoder gives.
    let wanted = |small: bool| -> Result<IMFMediaType, CallError> {
        let kind = media::create_media_type()?;
        media::set_guid(&kind, &MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        media::set_guid(&kind, &MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        if small {
            media::set_u32(&kind, &MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
            media::set_u32(&kind, &MF_MT_AUDIO_SAMPLES_PER_SECOND, 22_050)?;
            media::set_u32(&kind, &MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        }
        Ok(kind)
    };
    let set = |small: bool| wanted(small).and_then(|kind| reader.set_media_type(stream, &kind));
    if set(true).is_err() {
        set(false)?;
    }
    let current = reader.media_type(stream)?;
    let channels = media::u32_of(&current, &MF_MT_AUDIO_NUM_CHANNELS).unwrap_or(2).max(1) as usize;
    let bits = media::u32_of(&current, &MF_MT_AUDIO_BITS_PER_SAMPLE).unwrap_or(16) as usize;
    if ![8, 16, 24, 32].contains(&bits) {
        return Err(WaveError::SampleSize(bits));
    }
    fold(channels, bits, |take| {
        let (flags, sample) = reader.read_sample(stream)?;
        if let Some(sample) = sample {
            sample.read_bytes(|bytes| take(bytes))?;
        }
        Ok(flags)
    })
}

/// The waveform of the sound `read` gives, `bits` bits a sample, until it says the sound has ended. Each call of
/// `read` hands the bytes of a sample, when there is one, to the function it is given, and returns the source
/// reader's flags.
///
/// # Errors
///
/// When `read` fails, the flags say decoding failed ([`WaveError::Stopped`]), or there were no samples.
fn fold(
    channels: usize,
    bits: usize,
    mut read: impl FnMut(&mut dyn FnMut(&[u8])) -> Result<u32, CallError>,
) -> Result<Vec<f32>, WaveError> {
    let width = bits / 8;
    let mut peaks = Peaks::new(channels);
    let mut counter = 0usize;
    loop {
        let flags = read(&mut |bytes| {
            for one in bytes.chunks_exact(width) {
                peaks.sample(counter % peaks.channels, level(one, bits));
                counter += 1;
            }
        })?;
        if flags & MF_SOURCE_READERF_ERROR.0.cast_unsigned() != 0 {
            return Err(WaveError::Stopped);
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned() != 0 {
            break;
        }
    }
    let bars = peaks.finish(BARS);
    if bars.is_empty() {
        Err(WaveError::NoSamples)
    } else {
        Ok(bars)
    }
}

/// How bars stand side by side, in pixels of the screen. Each is on whole ones: a bar that is on parts of them is drawn
/// a little over the next, and where two pale bars meet they are darker.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Spread {
    bars: usize,
    /// From the start of a bar to the next one's.
    step: f32,
    /// Of each bar.
    width: f32,
    /// Before the first one: what is left over is on both sides.
    inset: f32,
}

impl Spread {
    /// For `room` pixels, with `scale` of them to one of the interface's: as many bars as there is room for, up to `most`.
    fn over(room: f32, scale: f32, most: usize) -> Self {
        let gap = scale.round().max(1.);
        let least = (scale * 3.).round().max(gap + 1.);
        let bars = saturating_usize((room / least).floor()).clamp(1, most.max(1));
        let step = (room / nearest_f32(bars)).floor().max(least);
        let taken = step * nearest_f32(bars) - gap;
        Spread {
            bars,
            step,
            width: step - gap,
            inset: ((room - taken) / 2.).floor().max(0.),
        }
    }
}

/// How loud bar `bar` of `bars` is: as the loudest of the `peaks` it stands for.
fn loudness(peaks: &[f32], bar: usize, bars: usize) -> f32 {
    let (from, to) = (bar * peaks.len() / bars, (bar + 1) * peaks.len() / bars);
    peaks
        .get(from..to.max(from + 1))
        .map_or(0., |stretch| stretch.iter().copied().fold(0., f32::max))
}

/// The bars as a canvas to put in a box: each bar's height is its loudness, those before `played` (0 to 1) are in
/// `played_color` and the rest in `rest_color`. Bars run from the end edge in right to left.
#[must_use]
pub fn bars(peaks: Arc<Vec<f32>>, played: f64, rtl: bool, played_color: Hsla, rest_color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds: Bounds<Pixels>, (), window, _| {
            if peaks.is_empty() {
                return;
            }
            let scale = window.scale_factor();
            let on_screen = |at: Pixels| (f32::from(at) * scale).round();
            let (left, top) = (on_screen(bounds.left()), on_screen(bounds.top()));
            let (room, height) = (on_screen(bounds.right()) - left, on_screen(bounds.bottom()) - top);
            let spread = Spread::over(room, scale, peaks.len());
            for bar in 0..spread.bars {
                let place = if rtl { spread.bars - 1 - bar } else { bar };
                let from = left + spread.inset + nearest_f32(place) * spread.step;
                let tall = (loudness(&peaks, bar, spread.bars) * height * 0.95).max(spread.width);
                let under = ((height - tall) / 2.).round();
                let color = if nearest_f64(bar) / nearest_f64(spread.bars) < played {
                    played_color
                } else {
                    rest_color
                };
                let from = point(px(from / scale), px((top + under) / scale));
                let measures = size(px(spread.width / scale), px((height - under * 2.) / scale));
                window.paint_quad(fill(Bounds::new(from, measures), color).corner_radii(px(spread.width / scale / 2.)));
            }
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn bars_stand_on_whole_pixels_with_the_same_gap_at_any_scale() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for room in [1., 7., 100., 333., 480., 1000., 4000.] {
                let spread = Spread::over(room, scale, 480);
                let Spread {
                    bars,
                    step,
                    width,
                    inset,
                } = spread;
                assert!((1..=480).contains(&bars), "{spread:?}");
                for whole in [step, width, inset] {
                    assert!(whole.fract() == 0., "{spread:?} in {room} at {scale}");
                }
                assert!(width >= 1. && step > width, "{spread:?}");
                let taken = inset + step * nearest_f32(bars) - (step - width);
                assert!(room < 10. || taken <= room, "{spread:?} in {room} at {scale}");
            }
        }
        // Three pixels to a bar and its gap, and wider ones once there are no more of them.
        assert_eq!(Spread::over(300., 1., 480).bars, 100);
        assert_eq!(Spread::over(4000., 1., 480).bars, 480);
    }

    #[test]
    fn a_bar_is_as_loud_as_the_loudest_it_stands_for() {
        let peaks = [0.1, 0.9, 0.2, 0.3, 0., 0.4];
        let shown = |bars| (0..bars).map(|bar| loudness(&peaks, bar, bars)).collect::<Vec<_>>();
        assert_eq!(shown(6), peaks);
        assert_eq!(shown(3), [0.9, 0.3, 0.4]);
        assert_eq!(shown(1), [0.9]);
        assert_eq!(loudness(&[], 0, 1), 0.);
    }

    #[test]
    fn bars_are_the_loudest_sample_of_each_stretch_as_a_fraction_of_the_loudest() {
        let mut peaks = Peaks::new(1);
        // Four blocks: quiet, loud, quieter, silent.
        for (block, loudness) in [0.1f32, 0.8, 0.4, 0.].iter().enumerate() {
            for frame in 0..BLOCK {
                peaks.sample(
                    0,
                    if frame == 7 {
                        *loudness
                    } else {
                        0.01 * nearest_f32(block)
                    },
                );
            }
        }
        let bars = peaks.finish(4);
        assert_eq!(bars.len(), 4);
        assert_eq!(bars[1], 1.);
        assert!((bars[0] - 0.125).abs() < 1e-6);
        assert!((bars[2] - 0.5).abs() < 1e-6);
        // The last block's frames were 0.03 each: a quiet floor, not silence.
        assert!((bars[3] - 0.03 / 0.8).abs() < 1e-6);
    }

    #[test]
    fn only_the_first_two_channels_count_and_the_louder_one_wins() {
        let mut peaks = Peaks::new(3);
        // One block where the third channel is loudest, one where the second channel is.
        for _ in 0..BLOCK {
            peaks.sample(0, 0.1);
            peaks.sample(1, 0.05);
            peaks.sample(2, 1.0);
        }
        for _ in 0..BLOCK {
            peaks.sample(0, 0.2);
            peaks.sample(1, 0.5);
            peaks.sample(2, 0.);
        }
        let bars = peaks.finish(2);
        assert!((bars[0] - 0.2).abs() < 1e-6, "{bars:?}: the third channel isn't heard");
        assert_eq!(bars[1], 1.);
    }

    #[test]
    fn fewer_blocks_than_bars_repeat_and_silence_stays_flat() {
        let mut peaks = Peaks::new(1);
        for frame in 0..BLOCK * 2 {
            peaks.sample(0, if frame < BLOCK { 0.5 } else { 0.25 });
        }
        assert_eq!(peaks.finish(4), [1., 1., 0.5, 0.5]);
        let mut silence = Peaks::new(2);
        for _ in 0..100 {
            silence.sample(0, 0.);
            silence.sample(1, 0.);
        }
        assert_eq!(silence.finish(3), [0., 0., 0.]);
        assert_eq!(Peaks::new(2).finish(3), Vec::<f32>::new());
    }

    #[test]
    fn samples_of_each_depth_are_read_as_a_fraction_of_full_scale() {
        assert_eq!(level(&[0x00, 0x80], 16), 1.);
        assert_eq!(level(&[0x00, 0x40], 16), 0.5);
        assert_eq!(level(&[0xFF, 0xFF], 16), 1. / 32768.);
        assert_eq!(level(&[0x00], 8), 1.);
        assert_eq!(level(&[0xC0], 8), 0.5);
        assert_eq!(level(&[0, 0, 0x40], 24), 0.5);
        assert_eq!(level(&[0, 0, 0, 0x40], 32), 0.5);
        assert_eq!(level(&[1], 16), 0.);
        assert_eq!(level(&[1, 2], 12), 0.);
    }

    /// Windows' own sample sounds, read for real: Media Foundation decodes them and they have sound in them.
    #[test]
    #[ignore = "needs Windows' Media Foundation and C:\\Windows\\Media"]
    fn a_real_wav_has_a_waveform() {
        let Some(path) = first_wav() else {
            return;
        };
        let bars = peaks_of(&path).expect("the sample sound decodes");
        assert_eq!(bars.len(), BARS);
        assert!(bars.iter().all(|v| (0. ..=1.).contains(v)));
        assert_eq!(bars.iter().copied().fold(0., f32::max), 1.);
    }

    /// What a read does with a sample: hands its bytes to the function it is given.
    type Take<'a> = &'a mut dyn FnMut(&[u8]);

    /// A fake source reader's reads: each one's flags, and the 16-bit levels of its sample when it has one.
    fn reads(script: Vec<(u32, Option<Vec<i16>>)>) -> impl FnMut(Take<'_>) -> Result<u32, CallError> {
        let mut script = script.into_iter();
        move |take| {
            let (flags, sample) = script.next().expect("no read after the sound has ended");
            if let Some(levels) = sample {
                take(&levels.iter().flat_map(|level| level.to_le_bytes()).collect::<Vec<u8>>());
            }
            Ok(flags)
        }
    }

    #[test]
    fn decoding_that_fails_partway_is_an_error_not_a_shorter_waveform() {
        let (error, end) = (
            MF_SOURCE_READERF_ERROR.0.cast_unsigned(),
            MF_SOURCE_READERF_ENDOFSTREAM.0.cast_unsigned(),
        );
        let loud = || Some(vec![i16::MAX; 2 * BLOCK]);
        let whole = fold(1, 16, reads(vec![(0, loud()), (end, loud())]));
        assert!(whole.is_ok_and(|bars| bars.len() == BARS));
        // The first part decoded, then decoding failed: not that part stretched over all the bars.
        let stopped = fold(1, 16, reads(vec![(0, loud()), (error, None)]));
        assert!(matches!(stopped, Err(WaveError::Stopped)), "{stopped:?}");
        let with_a_sample = fold(1, 16, reads(vec![(error, loud())]));
        assert!(matches!(with_a_sample, Err(WaveError::Stopped)), "{with_a_sample:?}");
    }

    /// A file that isn't there has no waveform, and the error names the call that failed.
    #[test]
    fn a_missing_file_fails_naming_the_call_that_failed() {
        let missing = std::env::temp_dir().join("glint-wave-test-no-such-file.mp3");
        let Err(WaveError::Call(error)) = peaks_of(&missing) else {
            panic!("a missing file has no waveform");
        };
        assert_eq!(error.call(), "MFCreateSourceReaderFromURL");
    }

    fn first_wav() -> Option<PathBuf> {
        std::fs::read_dir(r"C:\Windows\Media")
            .ok()?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav")))
    }
}
