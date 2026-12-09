//! Scrubbing a video in the grid: the pointer run across its tile shows the video at that point. The
//! frames come from Windows' own Media Foundation (the codecs File Explorer and Photos use), read at
//! evenly spaced points, and made the tile's size, in the BGRA the window draws.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::shell::WindowsError;
use glint_model::num::{nearest_f64, saturating_i64};
use std::path::{Path, PathBuf};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSample, IMFSourceReader, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_SOURCE_READERF_ENDOFSTREAM,
};

/// A video's frames for scrubbing, evenly spaced: each `width` x `height` pixels of opaque BGRA rows.
pub struct VideoFrames {
    pub width: u32,
    pub height: u32,
    /// The video's length in seconds, 0 when it doesn't say.
    pub seconds: f64,
    pub frames: Vec<Vec<u8>>,
}

impl std::fmt::Debug for VideoFrames {
    /// The number of frames, not their pixels.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VideoFrames")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("seconds", &self.seconds)
            .field("frames", &self.frames.len())
            .finish()
    }
}

/// Why a video's frames couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `what` says what failed.
    #[error("{what}: {error}")]
    Windows { what: &'static str, error: WindowsError },
    /// Windows gave no attributes, and no error.
    #[error("Media Foundation")]
    NoAttributes,
    #[error("The video has no picture")]
    NoPicture,
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// `count` frames of the video at `path`, evenly spaced, each `width` pixels wide.
///
/// # Errors
///
/// Any error from `frames`, or from the task that runs it.
pub async fn video_frames(path: PathBuf, count: u32, width: u32) -> Result<VideoFrames, Error> {
    spawn_blocking(move || frames(&path, count.clamp(1, 24), width.clamp(32, 512))).await?
}

/// The frames of the video at `path`, evenly spaced, read with Media Foundation.
///
/// # Errors
///
/// When Media Foundation isn't there or can't start, or the video can't be read, decoded or has no picture.
fn frames(path: &Path, count: u32, width: u32) -> Result<VideoFrames, Error> {
    use crate::mfapi::{mf_shutdown, mf_startup};
    use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_LITE};

    glint_win::com::mta();
    // SAFETY: Media Foundation is started here and stopped below on every way out, on this one thread, where
    // `read_video` makes and uses every interface.
    unsafe {
        crate::mfapi::keep_started();
        mf_startup(MF_VERSION, MFSTARTUP_LITE).map_err(failed("Media Foundation didn't start"))?;
        let result = read_video(path, count, width);
        let _ = mf_shutdown();
        result
    }
}

fn failed(what: &'static str) -> impl Fn(windows::core::Error) -> Error {
    move |e| Error::Windows { what, error: e.into() }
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

/// The frames of the video at `path`, evenly spaced.
///
/// # Errors
///
/// When the video can't be opened, decoded or read, or has no picture.
///
/// # Safety
/// COM and Media Foundation must be started on this thread and stay started until it returns.
unsafe fn read_video(path: &Path, count: u32, width: u32) -> Result<VideoFrames, Error> {
    use windows::Win32::Media::MediaFoundation::{MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_PD_DURATION};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::core::GUID;

    // SAFETY: the caller started Media Foundation; the interfaces are made and used on this thread only.
    unsafe {
        let (reader, current) = open_reader(path)?;
        let size = current
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map_err(failed("Media Foundation"))?;
        let (src_w, src_h) = ((size >> 32) as usize, (size & 0xFFFF_FFFF) as usize);
        if src_w == 0 || src_h == 0 {
            return Err(Error::NoPicture);
        }
        // A negative stride: the rows come bottom up.
        let Ok(row_bytes) = i32::try_from(src_w * 4) else {
            return Err(Error::NoPicture);
        };
        let stride = current
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map_or(row_bytes, u32::cast_signed);
        let duration: u64 = reader
            .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0.cast_unsigned(), &MF_PD_DURATION)
            .ok()
            .and_then(|v| u64::try_from(&v).ok())
            .unwrap_or(0);
        let geometry = Geometry {
            src_w,
            src_h,
            stride,
            out_w: width as usize,
            out_h: ((width as usize * src_h) / src_w).max(1),
        };
        let mut frames: Vec<Vec<u8>> = Vec::with_capacity(count as usize);
        for i in 0..count {
            // The middle of each stretch, so the first frame isn't a black lead-in.
            let at = saturating_i64(nearest_f64(duration) * (f64::from(i) + 0.5) / f64::from(count));
            let _ = reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at));
            let pixels = match next_sample(&reader) {
                Some(sample) => sample_pixels(&sample, geometry)?,
                // Past what can be read: the last frame again.
                None => frames
                    .last()
                    .cloned()
                    .unwrap_or_else(|| vec![0; geometry.out_w * geometry.out_h * 4]),
            };
            frames.push(pixels);
        }
        Ok(VideoFrames {
            width,
            height: u32::try_from(geometry.out_h).unwrap_or(u32::MAX),
            seconds: nearest_f64(duration) / 10_000_000.0,
            frames,
        })
    }
}

/// A reader of the video's first stream, decoded straight to RGB whatever the video's own format, and the
/// media type it gives.
///
/// # Errors
///
/// When the video can't be opened or decoded to RGB.
///
/// # Safety
/// COM and Media Foundation must be started on this thread.
unsafe fn open_reader(path: &Path) -> Result<(IMFSourceReader, IMFMediaType), Error> {
    use windows::Win32::Media::MediaFoundation::{
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MFMediaType_Video,
        MFVideoFormat_RGB32,
    };
    use windows::core::PCWSTR;
    // Looked up, not linked (mfapi.rs): Windows' N editions have no Media Foundation.
    use crate::mfapi::{mf_create_attributes, mf_create_media_type, mf_create_source_reader_from_url};

    // SAFETY: the caller started Media Foundation. The path ends in a NUL and outlives the reader's creation.
    unsafe {
        let mut attributes = None;
        mf_create_attributes(&raw mut attributes, 1).map_err(failed("Media Foundation"))?;
        let attributes = attributes.ok_or(Error::NoAttributes)?;
        attributes
            .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
            .map_err(failed("Media Foundation"))?;
        let wide: Vec<u16> = glint_win::text::wide(path);
        let reader = mf_create_source_reader_from_url(PCWSTR(wide.as_ptr()), &attributes)
            .map_err(failed("Windows can't read this video"))?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
        let wanted = mf_create_media_type().map_err(failed("Media Foundation"))?;
        wanted
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
            .map_err(failed("Media Foundation"))?;
        wanted
            .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
            .map_err(failed("Media Foundation"))?;
        reader
            .SetCurrentMediaType(stream, None, &wanted)
            .map_err(failed("Windows can't decode this video"))?;
        let current = reader.GetCurrentMediaType(stream).map_err(failed("Media Foundation"))?;
        Ok((reader, current))
    }
}

/// The next frame the reader gives, trying a few times; None past the end of what can be read.
///
/// # Safety
/// COM and Media Foundation must be started on this thread.
unsafe fn next_sample(reader: &IMFSourceReader) -> Option<IMFSample> {
    let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
    for _ in 0..8 {
        let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
        // SAFETY: the caller started Media Foundation; the three out pointers are to locals.
        let read = unsafe {
            reader.ReadSample(
                stream,
                0,
                None,
                Some(&raw mut flags),
                Some(&raw mut stamp),
                Some(&raw mut sample),
            )
        };
        if read.is_err() {
            break;
        }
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
///
/// # Safety
/// COM and Media Foundation must be started on this thread.
unsafe fn sample_pixels(sample: &IMFSample, geometry: Geometry) -> Result<Vec<u8>, Error> {
    // SAFETY: `data` and `len` are what a successful `Lock` wrote: `len` bytes that stay valid until `Unlock`, after
    // which `data` isn't used.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().map_err(failed("Media Foundation"))?;
        let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
        buffer
            .Lock(&raw mut data, None, Some(&raw mut len))
            .map_err(failed("Media Foundation"))?;
        let bytes = std::slice::from_raw_parts(data, len as usize);
        let scaled = scale(bytes, geometry);
        let _ = buffer.Unlock();
        Ok(scaled)
    }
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
        let read = frames(&video, 4, 64);
        let _ = std::fs::remove_dir_all(&dir);
        let read = read.expect("the video's frames");
        assert_eq!((read.width, read.height), (64, 48));
        assert!((read.seconds - 2.0).abs() < 0.1, "{} seconds", read.seconds);
        assert_eq!(read.frames.len(), 4);
        assert!(read.frames.iter().all(|frame| frame.len() == 64 * 48 * 4));
        assert!(
            read.frames
                .iter()
                .flatten()
                .skip(3)
                .step_by(4)
                .all(|&alpha| alpha == 255),
            "opaque"
        );
        assert_ne!(
            read.frames[0], read.frames[3],
            "frames from different points of the video"
        );
    }
}
