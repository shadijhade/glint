//! How loud a sound is along its time, as a picture.

use crate::clip::Clip;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::picture::Picture;
use glint_plugin::programs::program;

const WIDTH: f64 = 1_600.0;
const HEIGHT: f64 = 200.0;

/// The waves of a sound. It is read to its end for that. ffmpeg draws none when it is broken, or over in a moment.
///
/// # Errors
///
/// When the person stops it.
pub async fn waves_of(clip: &Clip) -> Done<Option<Picture>> {
    let Some(sound) = clip.sounds().next() else {
        return Ok(None);
    };
    let index = sound.of.index;
    let waves = format!("[0:{index}]aformat=channel_layouts=mono,showwavespic=s={WIDTH}x{HEIGHT}:colors=#3b82f6");
    let args = [
        "-nostdin",
        "-loglevel",
        "error",
        "-i",
        &clip.file.path,
        "-lavfi",
        &waves,
        "-frames:v",
        "1",
        "-f",
        "image2pipe",
        "-c:v",
        "png",
        "-",
    ];
    match program("ffmpeg", args).run().await {
        Ok(said) => Ok((!said.bytes.is_empty()).then(|| Picture::of_bytes(said.bytes))),
        Err(Fault::Exited(_)) => Ok(None),
        Err(fault) => Err(fault),
    }
}

/// The `waves` with all pale but what is between two moments, each from 0 to 1.
#[must_use]
pub fn shown_part(waves: &Picture, from: f64, to: f64) -> Picture {
    let (left, right) = ((from * WIDTH).floor(), (to * WIDTH).ceil());
    let ground = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{WIDTH}\" height=\"{HEIGHT}\"/>");
    let part = waves.crop(left, 0.0, right - left, HEIGHT);
    Picture::of_bytes(ground.into_bytes())
        .put(waves, 0.0, 0.0, 30.0)
        .put(&part, left, 0.0, 100.0)
}
