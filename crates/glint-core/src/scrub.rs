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
use glint_win::media::{self, Area, Sample, SourceReader, Startup};
use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::sync::atomic::{AtomicU32, Ordering};
use tokio::sync::Semaphore;
use windows::Win32::Media::MediaFoundation::{MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_ENDOFSTREAM};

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
    let reader = open_reader(path)?;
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
    let shape = shape(&reader)?;
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    let native = reader.native_media_type(stream);
    // How far the camera was turned to the left.
    let degrees = native.and_then(|native| media::u32_of(&native, &MF_MT_VIDEO_ROTATION));
    Ok(Moment {
        pixels: Pixels {
            width: u32::try_from(shape.width).unwrap_or(u32::MAX),
            height: u32::try_from(shape.height).unwrap_or(u32::MAX),
            bgra: sample_pixels(&sample, shape, (shape.width, shape.height))?,
        },
        turn: u8::try_from(degrees.unwrap_or(0) / 90 % 4).unwrap_or(0),
    })
}

/// Where the picture is in a frame that a decoder gave. The frame can be larger than it, as codecs work in blocks: 426 pixels
/// are 432 in H.264, and 1,080 lines are 1,088.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    /// How many pixels of each row come before it.
    left: usize,
    /// How many rows are above it.
    top: usize,
    /// Its width in pixels.
    width: usize,
    /// Its height in pixels.
    height: usize,
    /// How many rows the whole frame has.
    rows: usize,
    /// How many bytes there are from one row to the next: less than none when the rows come bottom up.
    stride: i32,
}

impl Shape {
    /// That of a frame of so many pixels and rows, of which `shown` is to be seen: all of it without one, or when that isn't
    /// within the frame.
    fn new((width, rows): (usize, usize), stride: i32, shown: Option<Area>) -> Self {
        let part = shown.map(|area| [area.left, area.top, area.width, area.height].map(|pixels| pixels as usize));
        let within =
            part.filter(|[left, top, wide, high]| *wide > 0 && *high > 0 && left + wide <= width && top + high <= rows);
        let [left, top, width, height] = within.unwrap_or([0, 0, width, rows]);
        Self {
            left,
            top,
            width,
            height,
            rows,
            stride,
        }
    }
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
    let reader = open_reader(&strip.path)?;
    // A decoder that can't be told gives the same frames, and takes longer.
    let _ = reader.decode_single_pictures(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned());
    let duration = nearest_f64(reader.duration().unwrap_or(0));
    let width = strip.width.clamp(32, 512);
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
        let shape = shape(&reader)?;
        let size = output_size(width, shape.width, shape.height)?;
        let frame = VideoFrame {
            place,
            width,
            height: u32::try_from(size.1).unwrap_or(u32::MAX),
            seconds: duration / SECOND,
            bgra: sample_pixels(&sample, shape, size)?,
        };
        if frames.send(frame).is_err() {
            break;
        }
    }
    Ok(())
}

/// Where the picture is in the frame that `reader` gave last. It can't be asked before there is one: the decoder finds out how
/// large its frames are, and what is to be seen of them, when it comes to the first. Until then the reader tells what the file
/// says, which can be the size of either.
///
/// # Errors
///
/// When it has no picture.
fn shape(reader: &SourceReader) -> Result<Shape, Error> {
    use windows::Win32::Media::MediaFoundation::{MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE};

    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    let kind = reader.media_type(stream).map_err(failed("Media Foundation"))?;
    let size = media::u64_of(&kind, &MF_MT_FRAME_SIZE).map_err(failed("Media Foundation"))?;
    let (width, rows) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
    match i32::try_from(width * 4) {
        Ok(row) if width > 0 && rows > 0 => {
            let stride = media::u32_of(&kind, &MF_MT_DEFAULT_STRIDE).map_or(row, u32::cast_signed);
            Ok(Shape::new((width, rows), stride, media::shown_of(&kind)))
        }
        _ => Err(Error::NoPicture),
    }
}

/// A reader of the video's first stream, decoded straight to RGB whatever the video's own format.
///
/// # Errors
///
/// When the video can't be opened or decoded to RGB.
fn open_reader(path: &Path) -> Result<SourceReader, Error> {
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
    Ok(reader)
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

/// The pixels of the picture in a frame of this `shape`, scaled to `size`.
///
/// # Errors
///
/// When the frame can't be read or locked.
fn sample_pixels(sample: &Sample, shape: Shape, size: (usize, usize)) -> Result<Vec<u8>, Error> {
    sample
        .read_bytes(|bytes| scale(bytes, shape, size))
        .map_err(failed("Media Foundation"))
}

/// The picture in the BGRX rows of a frame of this `shape` to `out_w`×`out_h` opaque BGRA, each pixel the average of the
/// source pixels it covers (a box filter: smooth, and quick at these sizes).
fn scale(src: &[u8], shape: Shape, (out_w, out_h): (usize, usize)) -> Vec<u8> {
    let Shape {
        left,
        top,
        width: src_w,
        height: src_h,
        rows,
        stride,
    } = shape;
    let pitch = stride.unsigned_abs() as usize;
    // Where the picture's row `y` begins.
    let row = |y: usize| -> usize {
        let y = if stride < 0 { rows - 1 - (top + y) } else { top + y };
        y * pitch + left * 4
    };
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
        let out = scale(&top_down, Shape::new((2, 2), 8, None), (1, 2));
        assert_eq!(out, [255, 0, 0, 255, 0, 0, 255, 255], "blue then red, as BGRA");
        let out = scale(&top_down, Shape::new((2, 2), -8, None), (1, 2));
        assert_eq!(out, [0, 0, 255, 255, 255, 0, 0, 255], "bottom up: red first");
    }

    #[test]
    fn only_what_is_to_be_seen_of_a_frame_is_scaled() {
        // 4×3 pixels, each with its number for its blue, and a fifth after each row that is no pixel.
        let frame: Vec<u8> = [[1, 2, 3, 4, 99], [5, 6, 7, 8, 99], [9, 10, 11, 12, 99]]
            .iter()
            .flatten()
            .flat_map(|blue| [*blue, 0, 0, 0])
            .collect();
        let blues = |stride, left, top, width: u32, height: u32| {
            let shown = Area {
                left,
                top,
                width,
                height,
            };
            let shape = Shape::new((4, 3), stride, Some(shown));
            let out = scale(&frame, shape, (shape.width, shape.height));
            out.iter().step_by(4).copied().collect::<Vec<_>>()
        };
        assert_eq!(blues(20, 1, 1, 2, 2), [6, 7, 10, 11]);
        assert_eq!(blues(-20, 1, 1, 2, 2), [6, 7, 2, 3], "bottom up");
        assert_eq!(blues(20, 0, 0, 3, 1), [1, 2, 3]);
        let whole = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        for (left, top, width, height) in [(0, 0, 4, 3), (3, 0, 2, 3), (0, 0, 4, 4), (0, 0, 0, 3)] {
            assert_eq!(
                blues(20, left, top, width, height),
                whole,
                "{left}, {top}: {width} x {height}"
            );
        }
    }

    /// Where a picture `width` pixels wide isn't red, and blue from its column `split` on. What is beside an edge isn't looked
    /// at, as colors run into each other there.
    fn wrong_color(bgra: &[u8], width: usize, split: usize) -> Option<(usize, usize, [u8; 3])> {
        const BESIDE: usize = 3;
        let height = bgra.len() / 4 / width;
        let inner = |at: usize, end: usize| (BESIDE..end - BESIDE).contains(&at);
        let (pixels, _) = bgra.as_chunks();
        pixels.iter().enumerate().find_map(|(at, &[blue, green, red, _])| {
            let (x, y) = (at % width, at / width);
            let (wanted, other) = if x < split { (red, blue) } else { (blue, red) };
            let is_right = wanted > 200 && other < 60 && green < 60;
            let is_beside = !inner(x, width) || !inner(y, height) || x.abs_diff(split) <= BESIDE;
            (!is_right && !is_beside).then_some((x, y, [red, green, blue]))
        })
    }

    /// Checks that a moment of the video and the frames over its tile are red on the left and blue on the right, that the
    /// moment is `width`×`height` and that the frames have that shape. One that Windows has no decoder for is skipped.
    fn is_red_and_blue(video: &Path, (width, height): (u32, u32), split: usize) {
        let moment = match moment(video, Some(0.04), || true) {
            Err(Error::Windows {
                what: "Windows can't decode this video",
                ..
            }) => {
                eprintln!("Windows has no decoder for {}: skipped", video.display());
                return;
            }
            moment => moment.expect("a frame").pixels,
        };
        assert_eq!((moment.width, moment.height), (width, height), "{}", video.display());
        let wrong = wrong_color(&moment.bgra, width as usize, split);
        assert_eq!(wrong, None, "{}", video.display());
        let pointer = Arc::new(Pointer::default());
        let frames = read(video, vec![false; 2], &pointer).expect("the video's frames");
        assert!(!frames.is_empty(), "{}", video.display());
        for frame in frames {
            assert_eq!(
                (frame.width, frame.height),
                (64, 64 * height / width),
                "{}",
                video.display()
            );
            let wrong = wrong_color(&frame.bgra, 64, 64 * split / width as usize);
            assert_eq!(wrong, None, "over its tile, {}", video.display());
        }
    }

    /// Three frames of H.264. Each has 432×240 pixels, of which 362×222 are to be seen: red ones, and blue ones from the
    /// 192nd on. Right of them and below them is green.
    const PART_OF_A_FRAME: &[u8] = include_bytes!("scrub/fixtures/part-of-a-frame.mp4");

    #[test]
    fn nothing_is_seen_of_what_a_codec_has_around_the_picture() {
        let scratch = crate::testing::Scratch::new("scrub-part");
        let video = scratch.path().join("part.mp4");
        std::fs::write(&video, PART_OF_A_FRAME).expect("a test video");
        is_red_and_blue(&video, (362, 222), 192);
    }

    #[test]
    #[ignore = "needs FFmpeg on the PATH to make test videos"]
    fn a_video_of_a_size_that_its_codec_doesnt_work_with_is_shown_as_it_is() {
        let scratch = crate::testing::Scratch::new("scrub-sizes");
        let (low, full) = ((426, 240), (1920, 1080));
        let kinds = [
            ("h264.mp4", "libx264", low),
            ("h264 full.mp4", "libx264", full),
            ("h265.mp4", "libx265", low),
            ("h265 full.mp4", "libx265", full),
            ("vp9.webm", "libvpx-vp9", low),
        ];
        for (name, codec, (width, height)) in kinds {
            let video = scratch.path().join(name);
            let half = width / 2;
            let picture = format!(
                "color=red:size={width}x{height}:duration=1:rate=10,drawbox=x={half}:w={half}:h={height}:color=blue:t=fill"
            );
            let args = ["-f", "lavfi", "-i", &picture, "-pix_fmt", "yuv420p", "-c:v", codec];
            if !makes(&video, &args) {
                return;
            }
            is_red_and_blue(&video, (width, height), half as usize);
        }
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
