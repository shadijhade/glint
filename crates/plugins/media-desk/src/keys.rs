//! The pictures that a video can begin with. Most say only what is different from those before them. Without encoding it
//! anew, a video can begin only with one that stands for itself: a key frame.

use crate::clip::Clip;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::programs::{Running, program};

/// Whether ffmpeg can begin with each key frame of a file. In a WMV, it begins with one from seconds before.
#[must_use]
pub fn finds_keys(clip: &Clip) -> bool {
    clip.format != "asf"
}

/// A picture that a video can begin with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// When it is to be seen, in seconds.
    pub at: f64,
    /// Where ffmpeg has to begin to read for it.
    pub from: f64,
}

/// By how much a moment can be off that somebody typed.
const NEARLY: f64 = 0.001;

/// How far before a moment a key frame is looked for in turn.
const BACK: [f64; 3] = [10.0, 100.0, f64::INFINITY];

/// The last key frame until `second`.
///
/// # Errors
///
/// When ffprobe can't read the file.
pub async fn key_until(clip: &Clip, second: f64) -> Done<Key> {
    let until = second + NEARLY;
    let mut first = Pictures::from(clip, until).await?;
    if let Some((at, true)) = first.next().await?
        && at <= until
    {
        // The index of a file leads to it at once.
        return Ok(Key {
            at,
            from: at + NEARLY / 2.0,
        });
    }
    drop(first);
    // What was made to be sent has no index, such as the files of camcorders. There, ffmpeg only finds a place near it.
    for back in BACK {
        let mut pictures = Pictures::from(clip, until - back).await?;
        let mut last = None;
        while let Some((at, is_key)) = pictures.next().await? {
            if at > until {
                break;
            }
            if is_key {
                last = Some(at);
            }
        }
        if let Some(at) = last {
            return Ok(Key {
                at,
                from: (at - 0.1).max(0.0),
            });
        }
    }
    Ok(Key { at: 0.0, from: 0.0 })
}

/// The first key frame from `second` on, if there is one.
///
/// # Errors
///
/// When ffprobe can't read the file.
pub async fn key_from(clip: &Clip, second: f64) -> Done<Option<Key>> {
    let mut pictures = Pictures::from(clip, second).await?;
    while let Some((at, is_key)) = pictures.next().await? {
        if is_key && at >= second - NEARLY {
            drop(pictures);
            return key_until(clip, at).await.map(Some);
        }
    }
    Ok(None)
}

/// Behind the end of any video, in seconds. Now and then ffprobe says nothing at all when it isn't told an end.
const END: u32 = 999_999;

/// The pictures of a video, in the order in which the file has them.
struct Pictures {
    probe: Running,
    start: f64,
}

impl Pictures {
    /// Those from about this `second` on.
    async fn from(clip: &Clip, second: f64) -> Done<Self> {
        let index = clip.video().map_or(0, |video| video.of.index).to_string();
        let from = format!("{}%{END}", js::text((second + clip.start).max(0.0)));
        let args = [
            "-v",
            "error",
            "-select_streams",
            &index,
            "-read_intervals",
            &from,
            "-show_entries",
            "packet=pts_time,dts_time,flags",
            "-of",
            "csv=p=0",
            &clip.file.path,
        ];
        Ok(Self {
            probe: program("ffprobe", args).start().await?,
            start: clip.start,
        })
    }

    /// When the next one is to be seen, and whether it stands for itself.
    async fn next(&mut self) -> Done<Option<(f64, bool)>> {
        while let Some(line) = self.probe.line().await? {
            let mut parts = line.split(',');
            let (Some(shown), Some(read), Some(flags)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            let clock = js::number(if shown == "N/A" { read } else { shown });
            if !clock.is_nan() {
                return Ok(Some((clock - self.start, flags.starts_with('K'))));
            }
        }
        Ok(None)
    }
}
