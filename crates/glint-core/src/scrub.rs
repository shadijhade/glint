//! Scrubbing a video in the grid: the pointer run across its tile shows the video at that point. The
//! frames come from Windows' own Media Foundation (the codecs File Explorer and Photos use), read at
//! evenly spaced points, and made the tile's size, in the BGRA the window draws. A plugin that shows a moment of a video
//! gets one of them as large as it is.
//!
//! A frame of a 4K video takes a tenth of a second or two, so they are read one by one for as long as the pointer is on
//! the tile: first the one that it is at, then those nearest to it.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::shell::WindowsError;
use crate::thumbs::Pixels;
use glint_model::num::{nearest_f32, nearest_f64, saturating_i64, saturating_usize};
use glint_win::media::{self, Sample, SourceReader, Startup};
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::Semaphore;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM,
};

/// One of a video's evenly spaced frames for scrubbing: `width` x `height` pixels of opaque BGRA rows.
pub struct VideoFrame {
    /// Which one it is, from 0.
    pub place: usize,
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// The video's length in seconds, 0 when it doesn't say.
    pub seconds: f64,
    /// `width * height * 4` bytes of BGRA.
    pub bgra: Vec<u8>,
}

impl std::fmt::Debug for VideoFrame {
    /// How many bytes it has, not its pixels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrame")
            .field("place", &self.place)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("seconds", &self.seconds)
            .field("bgra", &self.bgra.len())
            .finish()
    }
}

/// Where the pointer is across a video's tile, from 0 to 1. Nobody wants the video's frames once this is dropped.
#[derive(Debug, Default)]
pub struct Pointer(AtomicU32);

impl Pointer {
    /// The pointer is `at` now.
    pub fn move_to(&self, at: f32) {
        self.0.store(at.to_bits(), Ordering::Relaxed);
    }

    fn at(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Which frames of a video are to be read.
#[derive(Debug)]
pub struct Strip {
    /// The video.
    pub path: PathBuf,
    /// How many pixels wide each frame is to be.
    pub width: u32,
    /// For each of the evenly spaced frames, whether it was read before.
    pub there: Vec<bool>,
    /// Where the pointer is on the video's tile, as long as it is there.
    pub pointer: Weak<Pointer>,
}

impl Strip {
    /// The frame to read next: of those that aren't there yet, the one nearest to the pointer. None once the pointer is
    /// gone or all of them are there.
    fn next(&self) -> Option<usize> {
        let count = self.there.len();
        let at = self.pointer.upgrade()?.at();
        nearest(count, place_at(at, count), |place| !self.there[place])
    }
}

/// Which of `count` evenly spaced frames is shown for the pointer `at` across the tile, from 0 to 1.
#[must_use]
pub fn place_at(at: f32, count: usize) -> usize {
    saturating_usize((at.clamp(0.0, 1.0) * nearest_f32(count)).floor()).min(count.saturating_sub(1))
}

/// Of the places from 0 to `count` that `fits` takes, the one nearest to `at`, and the later of two as near.
pub fn nearest(count: usize, at: usize, fits: impl Fn(usize) -> bool) -> Option<usize> {
    (0..count)
        .filter(|place| fits(*place))
        .min_by_key(|place| (place.abs_diff(at), *place < at))
}

/// Why a video's frames couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A Media Foundation call failed.
    #[error("{what}: {error}")]
    Windows {
        /// The call that failed, as a phrase.
        what: &'static str,
        /// What Windows answered.
        error: WindowsError,
    },
    /// The video has no picture stream, none that decodes, or a frame too large to show.
    #[error("The video has no picture")]
    NoPicture,
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Reads the frames of `strip` and hands `frames` each as it comes, the ones nearest to the pointer first. It ends with
/// the last, or after the one it is at once the pointer is gone.
///
/// # Errors
///
/// When Media Foundation isn't there or can't start, when the video can't be read or decoded or has no picture, or when
/// the task that reads it gave no answer.
pub async fn video_frames(strip: Strip, frames: Channel<VideoFrame>) -> Result<(), Error> {
    /// How many videos are read at once, each by a decoder with threads for all cores: the one that the pointer is on, and
    /// the one that it left, which is still at a frame.
    const AT_ONCE: usize = 2;
    // Process-wide, as the pointer is: a window with several panes has one, too.
    static TURNS: Semaphore = Semaphore::const_new(AT_ONCE);
    let turn = TURNS.acquire().await;
    spawn_blocking(move || {
        let _turn = turn;
        read_video(strip, &frames)
    })
    .await?
}

fn failed<E: Into<WindowsError>>(what: &'static str) -> impl Fn(E) -> Error {
    move |e| Error::Windows { what, error: e.into() }
}

/// How many frames are passed over on the way to a moment: 20 seconds of most videos. They are decoded one after another
/// from the last that is whole by itself.
const MOST_PASSED: usize = 1_200;

/// What is to be seen of a video at a moment.
#[derive(Debug)]
pub(crate) struct Moment {
    /// As the camera wrote it.
    pub(crate) pixels: Pixels,
    /// How many quarters it has to be turned to the right to be upright.
    pub(crate) turn: u8,
}

/// The video at `path` so many seconds after its beginning. Without a `second`, the beginning itself is passed over, which
/// is often black. It ends early when nobody has `wanted` it any more.
///
/// # Errors
///
/// When the video can't be read or decoded, or has no picture there.
pub(crate) fn moment(path: &Path, second: Option<f64>, wanted: impl Fn() -> bool) -> Result<Moment, Error> {
    use windows::Win32::Media::MediaFoundation::MF_MT_VIDEO_ROTATION;

    glint_win::com::mta();
    media::keep_started();
    let _running = media::start(Startup::Lite).map_err(failed("Media Foundation didn't start"))?;
    let (reader, current) = open_reader(path)?;
    let (src_w, src_h, stride) = shape(&current)?;
    let duration = nearest_f64(reader.duration().unwrap_or(0));
    let at = second.map_or_else(|| (duration / 10.0).min(10.0 * SECOND), |second| second * SECOND);
    let at = saturating_i64(at.clamp(0.0, duration));
    reader.set_position(at).map_err(failed("Media Foundation"))?;
    let mut sample = next_sample(&reader).ok_or(Error::NoPicture)?;
    if second.is_some() {
        for _ in 0..MOST_PASSED {
            let is_there = sample.time().is_none_or(|(begin, length)| begin + length.max(1) > at);
            if is_there || !wanted() {
                break;
            }
            match next_sample(&reader) {
                Some(next) => sample = next,
                None => break,
            }
        }
    }
    let geometry = Geometry {
        src_w,
        src_h,
        stride,
        out_w: src_w,
        out_h: src_h,
    };
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    let native = reader.native_media_type(stream);
    // How far the camera was turned to the left.
    let degrees = native.and_then(|native| media::u32_of(&native, &MF_MT_VIDEO_ROTATION));
    Ok(Moment {
        pixels: Pixels {
            width: u32::try_from(src_w).unwrap_or(u32::MAX),
            height: u32::try_from(src_h).unwrap_or(u32::MAX),
            bgra: sample_pixels(&sample, geometry)?,
        },
        turn: u8::try_from(degrees.unwrap_or(0) / 90 % 4).unwrap_or(0),
    })
}

/// What `scale` needs to know of the frames: the source's size and stride, and the size they become.
#[derive(Clone, Copy)]
struct Geometry {
    src_w: usize,
    src_h: usize,
    stride: i32,
    out_w: usize,
    out_h: usize,
}

/// How many units of Media Foundation's a second has.
const SECOND: f64 = 10_000_000.0;

/// The most pixels one frame may have: 512 by 2048 at the widest tile, or 4 MiB as BGRA.
const MAX_FRAME_PIXELS: usize = 1 << 20;

/// The size of each frame: `width` wide, as tall as the video's shape makes it.
///
/// # Errors
///
/// [`Error::NoPicture`] when the video's size is zero, or the frame would have more than
/// [`MAX_FRAME_PIXELS`] pixels.
fn output_size(width: u32, src_w: usize, src_h: usize) -> Result<(usize, usize), Error> {
    let out_w = width as usize;
    let out_h = out_w
        .checked_mul(src_h)
        .and_then(|scaled| scaled.checked_div(src_w))
        .map_or(0, |height| height.max(1));
    match out_w.checked_mul(out_h) {
        Some(pixels) if pixels > 0 && pixels <= MAX_FRAME_PIXELS => Ok((out_w, out_h)),
        _ => Err(Error::NoPicture),
    }
}

/// Reads the frames of `strip` that somebody wants, and hands `frames` each.
///
/// # Errors
///
/// When Media Foundation isn't there or can't start, or the video can't be opened, decoded or read, or has no picture.
fn read_video(mut strip: Strip, frames: &Channel<VideoFrame>) -> Result<(), Error> {
    // The pointer may have gone on while others were read.
    if strip.next().is_none() {
        return Ok(());
    }
    glint_win::com::mta();
    media::keep_started();
    // Media Foundation stays started until this is dropped, after all that is made below.
    let _running = media::start(Startup::Lite).map_err(failed("Media Foundation didn't start"))?;
    let (reader, current) = open_reader(&strip.path)?;
    // A decoder that can't be told gives the same frames, and takes longer.
    let _ = reader.decode_single_pictures(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned());
    let (src_w, src_h, stride) = shape(&current)?;
    let duration = nearest_f64(reader.duration().unwrap_or(0));
    let width = strip.width.clamp(32, 512);
    let (out_w, out_h) = output_size(width, src_w, src_h)?;
    let geometry = Geometry {
        src_w,
        src_h,
        stride,
        out_w,
        out_h,
    };
    while let Some(place) = strip.next() {
        strip.there[place] = true;
        // The middle of each stretch, so the first frame isn't a black lead-in.
        let at = duration * (nearest_f64(place) + 0.5) / nearest_f64(strip.there.len());
        // A frame that can't be read at its point would be shown as if it were from it.
        reader
            .set_position(saturating_i64(at))
            .map_err(failed("Media Foundation"))?;
        // There is none past what can be read of the video. The frame nearest to it is shown there.
        let Some(sample) = next_sample(&reader) else {
            continue;
        };
        let frame = VideoFrame {
            place,
            width,
            height: u32::try_from(out_h).unwrap_or(u32::MAX),
            seconds: duration / SECOND,
            bgra: sample_pixels(&sample, geometry)?,
        };
        if frames.send(frame).is_err() {
            break;
        }
    }
    Ok(())
}

/// How wide and high the frames of a video of this type are, and how many bytes there are from one row to the next: less
/// than none when the rows come bottom up.
///
/// # Errors
///
/// When it has no picture.
fn shape(of: &IMFMediaType) -> Result<(usize, usize, i32), Error> {
    use windows::Win32::Media::MediaFoundation::{MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE};

    let size = media::u64_of(of, &MF_MT_FRAME_SIZE).map_err(failed("Media Foundation"))?;
    let (width, height) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
    match i32::try_from(width * 4) {
        Ok(row) if width > 0 && height > 0 => {
            let stride = media::u32_of(of, &MF_MT_DEFAULT_STRIDE).map_or(row, u32::cast_signed);
            Ok((width, height, stride))
        }
        _ => Err(Error::NoPicture),
    }
}

/// A reader of the video's first stream, decoded straight to RGB whatever the video's own format, and the
/// media type it gives.
///
/// # Errors
///
/// When the video can't be opened or decoded to RGB.
fn open_reader(path: &Path) -> Result<(SourceReader, IMFMediaType), Error> {
    use windows::Win32::Media::MediaFoundation::{
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MFMediaType_Video,
        MFVideoFormat_RGB32,
    };

    let attributes = media::create_attributes(1).map_err(failed("Media Foundation"))?;
    media::set_u32(&attributes, &MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).map_err(failed("Media Foundation"))?;
    let reader = SourceReader::open(path, Some(&attributes)).map_err(failed("Windows can't read this video"))?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    let wanted = media::create_media_type().map_err(failed("Media Foundation"))?;
    media::set_guid(&wanted, &MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(failed("Media Foundation"))?;
    media::set_guid(&wanted, &MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(failed("Media Foundation"))?;
    reader
        .set_media_type(stream, &wanted)
        .map_err(failed("Windows can't decode this video"))?;
    let current = reader.media_type(stream).map_err(failed("Media Foundation"))?;
    Ok((reader, current))
}

/// The next frame the reader gives, trying a few times; None past the end of what can be read.
fn next_sample(reader: &SourceReader) -> Option<Sample> {
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    for _ in 0..8 {
        let Ok((flags, sample)) = reader.read_sample(stream) else {
            break;
        };
        if sample.is_some() {
            return sample;
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            break;
        }
    }
    None
}

/// The frame's pixels, scaled to the size of the tile.
///
/// # Errors
///
/// When the frame can't be read or locked.
fn sample_pixels(sample: &Sample, geometry: Geometry) -> Result<Vec<u8>, Error> {
    sample
        .read_bytes(|bytes| scale(bytes, geometry))
        .map_err(failed("Media Foundation"))
}

/// BGRX rows (`stride` bytes apart, bottom up when negative) to `out_w`×`out_h` opaque BGRA, each pixel the
/// average of the source pixels it covers (a box filter: smooth, and quick at these sizes).
fn scale(src: &[u8], geometry: Geometry) -> Vec<u8> {
    let Geometry {
        src_w,
        src_h,
        stride,
        out_w,
        out_h,
    } = geometry;
    let pitch = stride.unsigned_abs() as usize;
    let row = |y: usize| -> usize { if stride < 0 { (src_h - 1 - y) * pitch } else { y * pitch } };
    let mut out = vec![0u8; out_w * out_h * 4];
    for oy in 0..out_h {
        let (y0, y1) = (
            oy * src_h / out_h,
            ((oy + 1) * src_h / out_h).max(oy * src_h / out_h + 1).min(src_h),
        );
        for ox in 0..out_w {
            let (x0, x1) = (
                ox * src_w / out_w,
                ((ox + 1) * src_w / out_w).max(ox * src_w / out_w + 1).min(src_w),
            );
            let (mut blue, mut green, mut red, mut count) = (0u32, 0u32, 0u32, 0u32);
            // At most a 4×4 sample of what it covers keeps big frames quick.
            let (step_y, step_x) = (((y1 - y0) / 4).max(1), ((x1 - x0) / 4).max(1));
            let mut y = y0;
            while y < y1 {
                let base = row(y);
                let mut x = x0;
                while x < x1 {
                    if let Some(p) = src.get(base + x * 4..base + x * 4 + 3) {
                        blue += u32::from(p[0]);
                        green += u32::from(p[1]);
                        red += u32::from(p[2]);
                        count += 1;
                    }
                    x += step_x;
                }
                y += step_y;
            }
            let at = (oy * out_w + ox) * 4;
            // Each is an average of bytes, so a byte.
            if let (Some(red), Some(green), Some(blue)) = (
                red.checked_div(count),
                green.checked_div(count),
                blue.checked_div(count),
            ) {
                out[at] = blue.to_le_bytes()[0];
                out[at + 1] = green.to_le_bytes()[0];
                out[at + 2] = red.to_le_bytes()[0];
            }
            out[at + 3] = 255;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::Error::Gone;
    use std::sync::Arc;

    #[test]
    fn scales_bgrx_to_opaque_bgra_either_way_up() {
        // 2×2: top row blue, bottom row red (BGRX).
        let top_down = [255, 0, 0, 0, 255, 0, 0, 0, 0, 0, 255, 0, 0, 0, 255, 0];
        let out = scale(
            &top_down,
            Geometry {
                src_w: 2,
                src_h: 2,
                stride: 8,
                out_w: 1,
                out_h: 2,
            },
        );
        assert_eq!(out, [255, 0, 0, 255, 0, 0, 255, 255], "blue then red, as BGRA");
        let out = scale(
            &top_down,
            Geometry {
                src_w: 2,
                src_h: 2,
                stride: -8,
                out_w: 1,
                out_h: 2,
            },
        );
        assert_eq!(out, [0, 0, 255, 255, 255, 0, 0, 255], "bottom up: red first");
    }

    #[test]
    fn a_frame_too_large_to_show_is_refused() {
        // 1 wide and 100,000 tall would be 512 by 51,200,000 pixels at the tile's widest.
        assert!(matches!(output_size(512, 1, 100_000), Err(Error::NoPicture)));
        assert!(matches!(output_size(512, 0, 1), Err(Error::NoPicture)), "no width");
    }

    #[test]
    fn a_portrait_video_keeps_its_shape() {
        let portrait = output_size(512, 1080, 1920).expect("an ordinary portrait video");
        assert_eq!(portrait, (512, 910));
        let landscape = output_size(320, 1920, 1080).expect("an ordinary landscape video");
        assert_eq!(landscape, (320, 180));
    }

    /// Has FFmpeg make a video at `path`, and says whether it is there and did.
    fn makes(path: &Path, args: &[&str]) -> bool {
        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error"])
            .args(args)
            .arg(path)
            .status();
        let is_made = made.is_ok_and(|status| status.success());
        if !is_made {
            eprintln!("no FFmpeg to make a test video: skipped");
        }
        is_made
    }

    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video"]
    fn a_moment_of_a_real_video_is_the_one_asked_for() {
        let scratch = crate::testing::Scratch::new("scrub-moment");
        let video = scratch.path().join("red then blue.mp4");
        let colors = ["color=red", "color=blue"].map(|color| format!("{color}:size=320x240:duration=2:rate=25"));
        let [red, blue] = colors.each_ref().map(String::as_str);
        // One key frame, so that all others are only read on the way from there.
        let args = [
            ["-f", "lavfi", "-i", red],
            ["-f", "lavfi", "-i", blue],
            ["-filter_complex", "concat=n=2:v=1", "-g", "1000"],
            ["-pix_fmt", "yuv420p", "-c:v", "libx264"],
        ];
        if !makes(&video, &args.concat()) {
            return;
        }
        let at = |path: &Path, second| {
            let moment = moment(path, second, || true).expect("a frame");
            let Pixels { width, height, bgra } = moment.pixels;
            let [blue, _, red, alpha] = bgra[..4] else {
                panic!("no pixel")
            };
            assert_eq!(alpha, 255);
            (width, height, moment.turn, if blue > red { "blue" } else { "red" })
        };
        assert_eq!(at(&video, Some(0.5)), (320, 240, 0, "red"));
        assert_eq!(at(&video, Some(1.9)), (320, 240, 0, "red"));
        assert_eq!(at(&video, Some(2.1)), (320, 240, 0, "blue"));
        assert_eq!(at(&video, Some(100.0)), (320, 240, 0, "blue"), "its end");
        assert_eq!(at(&video, None), (320, 240, 0, "red"));
        let turned = scratch.path().join("turned.mp4");
        let video = video.to_str().expect("a name in text");
        assert!(makes(&turned, &["-display_rotation", "-90", "-i", video, "-c", "copy"]));
        assert_eq!(at(&turned, Some(0.5)), (320, 240, 1, "red"));
    }

    #[test]
    #[ignore = "needs FFmpeg on the PATH to make a test video"]
    fn a_real_video_gives_evenly_spaced_frames_of_the_width_asked_for() {
        let dir = std::env::temp_dir().join(format!("glint-scrub-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a temp folder");
        let video = dir.join("test clip.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args([
                "-y",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=320x240:rate=30",
            ])
            // Every frame a key frame, as a seek reads from the key frame before its point.
            .args(["-g", "1", "-pix_fmt", "yuv420p", "-c:v", "libx264"])
            .arg(&video)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            eprintln!("no FFmpeg to make a test video: skipped");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        // The pointer is in the third quarter.
        let pointer = Arc::new(Pointer::default());
        pointer.move_to(0.6);
        let read = read(&video, vec![false; 4], &pointer);
        let _ = std::fs::remove_dir_all(&dir);
        let read = read.expect("the video's frames");
        let places: Vec<_> = read.iter().map(|frame| frame.place).collect();
        assert_eq!(places, [2, 3, 1, 0], "the one under the pointer first");
        for frame in &read {
            assert_eq!((frame.width, frame.height), (64, 48));
            assert!((frame.seconds - 2.0).abs() < 0.1, "{} seconds", frame.seconds);
            assert_eq!(frame.bgra.len(), 64 * 48 * 4);
            assert!(
                frame.bgra.iter().skip(3).step_by(4).all(|&alpha| alpha == 255),
                "opaque"
            );
        }
        assert_ne!(read[0].bgra, read[3].bgra, "frames from different points of the video");
    }

    /// The frames of the video at `path` that aren't `there` yet, in the order they were read.
    ///
    /// # Errors
    ///
    /// Any of [`read_video`]'s.
    fn read(path: &Path, there: Vec<bool>, pointer: &Arc<Pointer>) -> Result<Vec<VideoFrame>, Error> {
        let strip = Strip {
            path: path.to_owned(),
            width: 64,
            there,
            pointer: Arc::downgrade(pointer),
        };
        let (sender, frames) = std::sync::mpsc::channel();
        read_video(strip, &Channel::new(move |frame| sender.send(frame).map_err(|_| Gone)))?;
        Ok(frames.iter().collect())
    }

    #[test]
    fn a_video_that_the_pointer_has_left_is_not_opened() {
        let nowhere = Path::new(r"C:\nowhere\at\all.mp4");
        let pointer = Arc::new(Pointer::default());
        assert!(read(nowhere, vec![false; 10], &pointer).is_err(), "it was opened");
        assert!(
            read(nowhere, vec![true; 10], &pointer).is_ok(),
            "all of its frames were there"
        );
        let gone = Strip {
            path: nowhere.to_owned(),
            width: 64,
            there: vec![false; 10],
            pointer: Weak::new(),
        };
        assert!(read_video(gone, &Channel::new(|_| Ok(()))).is_ok());
    }

    #[test]
    fn the_frames_nearest_to_the_pointer_are_read_first() {
        let pointer = Arc::new(Pointer::default());
        let mut strip = Strip {
            path: PathBuf::new(),
            width: 64,
            there: vec![false; 5],
            pointer: Arc::downgrade(&pointer),
        };
        let mut read = |at: f32| {
            pointer.move_to(at);
            let next = strip.next();
            if let Some(place) = next {
                strip.there[place] = true;
            }
            next
        };
        assert_eq!([read(0.5), read(0.5), read(0.5)], [Some(2), Some(3), Some(1)]);
        // It moved on, to the end of the tile and back to its beginning.
        assert_eq!([read(0.99), read(0.0), read(0.0)], [Some(4), Some(0), None]);
    }

    #[test]
    fn the_pointer_picks_the_tenth_it_is_in() {
        assert_eq!(
            [0.0, 0.099, 0.1, 0.999, 5.0].map(|at| place_at(at, 10)),
            [0, 0, 1, 9, 9]
        );
        assert_eq!(place_at(f32::NAN, 10), 0);
        assert_eq!(place_at(0.5, 0), 0);
    }
}
