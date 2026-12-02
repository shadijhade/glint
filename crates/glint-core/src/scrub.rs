//! Scrubbing a video in the grid: the pointer run across its tile shows the video at that point. The
//! frames come from Windows' own Media Foundation (the codecs File Explorer and Photos use), read at
//! evenly spaced points, and made the tile's size, in the BGRA the window draws.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::shell::WindowsError;
use glint_model::num::saturating_i64;
use std::path::{Path, PathBuf};

/// A video's frames for scrubbing, evenly spaced: each `width` x `height` pixels of opaque BGRA rows.
pub struct VideoFrames {
    pub width: u32,
    pub height: u32,
    /// The video's length in seconds, 0 when it doesn't say.
    pub seconds: f64,
    pub frames: Vec<Vec<u8>>,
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
pub async fn video_frames(path: PathBuf, count: u32, width: u32) -> Result<VideoFrames, Error> {
    spawn_blocking(move || frames(&path, count.clamp(1, 24), width.clamp(32, 512))).await?
}

fn frames(path: &Path, count: u32, width: u32) -> Result<VideoFrames, Error> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Media::MediaFoundation::{
        MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_PD_DURATION,
        MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFMediaType_Video, MFSTARTUP_LITE, MFVideoFormat_RGB32,
    };
    use windows::core::{GUID, PCWSTR};
    // Looked up, not linked (mfapi.rs): Windows' N editions have no Media Foundation.
    use crate::mfapi::{MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromURL, MFShutdown, MFStartup};
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

    let failed = |what: &'static str| move |e: windows::core::Error| Error::Windows { what, error: e.into() };
    // SAFETY: COM and Media Foundation are started here and stopped below on every way out of the closure that does the
    // work, on this one thread, where every interface is made and used. The path ends in a NUL and outlives the
    // reader's creation. `at` and `len` are what a successful `Lock` wrote: `len` bytes that stay valid until `Unlock`,
    // after which `data` isn't used.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        crate::mfapi::keep_started();
        MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(failed("Media Foundation didn't start"))?;
        let result = (|| -> Result<VideoFrames, Error> {
            let mut attributes = None;
            MFCreateAttributes(&raw mut attributes, 1).map_err(failed("Media Foundation"))?;
            let attributes = attributes.ok_or(Error::NoAttributes)?;
            // Decoded straight to RGB, whatever the video's own format.
            attributes
                .SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)
                .map_err(failed("Media Foundation"))?;
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let reader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attributes)
                .map_err(failed("Windows can't read this video"))?;
            let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0.cast_unsigned();
            let wanted = MFCreateMediaType().map_err(failed("Media Foundation"))?;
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
            let (out_w, out_h) = (width as usize, ((width as usize * src_h) / src_w).max(1));
            let mut frames: Vec<Vec<u8>> = Vec::with_capacity(count as usize);
            for i in 0..count {
                // The middle of each stretch, so the first frame isn't a black lead-in.
                let at = saturating_i64(duration as f64 * (f64::from(i) + 0.5) / f64::from(count));
                let _ = reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(at));
                let mut frame = None;
                for _ in 0..8 {
                    let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
                    if reader
                        .ReadSample(
                            stream,
                            0,
                            None,
                            Some(&raw mut flags),
                            Some(&raw mut stamp),
                            Some(&raw mut sample),
                        )
                        .is_err()
                    {
                        break;
                    }
                    if let Some(sample) = sample {
                        frame = Some(sample);
                        break;
                    }
                    if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                        break;
                    }
                }
                let pixels = match frame {
                    Some(sample) => {
                        let buffer = sample.ConvertToContiguousBuffer().map_err(failed("Media Foundation"))?;
                        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
                        buffer
                            .Lock(&raw mut at, None, Some(&raw mut len))
                            .map_err(failed("Media Foundation"))?;
                        let data = std::slice::from_raw_parts(at, len as usize);
                        let scaled = scale(data, src_w, src_h, stride, out_w, out_h);
                        let _ = buffer.Unlock();
                        scaled
                    }
                    // Past what can be read: the last frame again.
                    None => frames.last().cloned().unwrap_or_else(|| vec![0; out_w * out_h * 4]),
                };
                frames.push(pixels);
            }
            Ok(VideoFrames {
                width,
                height: u32::try_from(out_h).unwrap_or(u32::MAX),
                seconds: duration as f64 / 10_000_000.0,
                frames,
            })
        })();
        let _ = MFShutdown();
        if com {
            CoUninitialize();
        }
        result
    }
}

/// BGRX rows (`stride` bytes apart, bottom up when negative) to `out_w`×`out_h` opaque BGRA, each pixel the
/// average of the source pixels it covers (a box filter: smooth, and quick at these sizes).
fn scale(src: &[u8], src_w: usize, src_h: usize, stride: i32, out_w: usize, out_h: usize) -> Vec<u8> {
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
            let (mut b, mut g, mut r, mut n) = (0u32, 0u32, 0u32, 0u32);
            // At most a 4×4 sample of what it covers keeps big frames quick.
            let (sy, sx) = (((y1 - y0) / 4).max(1), ((x1 - x0) / 4).max(1));
            let mut y = y0;
            while y < y1 {
                let base = row(y);
                let mut x = x0;
                while x < x1 {
                    if let Some(p) = src.get(base + x * 4..base + x * 4 + 3) {
                        b += u32::from(p[0]);
                        g += u32::from(p[1]);
                        r += u32::from(p[2]);
                        n += 1;
                    }
                    x += sx;
                }
                y += sy;
            }
            let at = (oy * out_w + ox) * 4;
            // Each is an average of bytes, so a byte.
            if let (Some(r), Some(g), Some(b)) = (r.checked_div(n), g.checked_div(n), b.checked_div(n)) {
                out[at] = b.to_le_bytes()[0];
                out[at + 1] = g.to_le_bytes()[0];
                out[at + 2] = r.to_le_bytes()[0];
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
        let out = scale(&top_down, 2, 2, 8, 1, 2);
        assert_eq!(out, [255, 0, 0, 255, 0, 0, 255, 255], "blue then red, as BGRA");
        let out = scale(&top_down, 2, 2, -8, 1, 2);
        assert_eq!(out, [0, 0, 255, 255, 255, 0, 0, 255], "bottom up: red first");
    }
}
