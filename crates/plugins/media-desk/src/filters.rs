//! What is done with the pictures of a video before they are encoded.

use crate::clip::Video;
use crate::encoders::{Aim, encoding_options};
use crate::ffmpeg::Options;
use glint_plugin::js;

/// Makes light that is meant for an HDR screen look right on others.
const FOR_ALL_SCREENS: &str = "zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=hable:desat=0,\
                               zscale=t=bt709:m=bt709:r=tv,format=yuv420p";

/// What makes of a `video` one of an `encoder`. The short side of its picture gets no longer than `side`.
#[must_use]
pub fn picture_options(video: &Video, encoder: &str, aim: Aim, side: Option<f64>) -> Options {
    let is_deep = keeps_depth(video, encoder);
    Options::default()
        .with("filter", filter_for(video, is_deep, side))
        .and(encoding_options(encoder, aim, is_deep))
}

/// The short side of a picture. It is what people mean by "1080p", also with a video that stands upright.
#[must_use]
pub const fn side_of(video: &Video) -> f64 {
    video.width.min(video.height)
}

/// Whether colors keep more than 8 bits. Few devices can play an H.264 that has them.
#[must_use]
pub fn keeps_depth(video: &Video, encoder: &str) -> bool {
    video.bits > 8 && !encoder.contains("264")
}

/// The filter that makes the pictures of a `video` right for an encoder. HDR needs one that `is_deep`. Their short side
/// gets no longer than `side`.
#[must_use]
pub fn filter_for(video: &Video, is_deep: bool, side: Option<f64>) -> String {
    let side = side.filter(|side| *side < side_of(video)).map(js::text);
    // Both sides have to be even.
    let scale = match side {
        Some(side) if video.width < video.height => format!("scale={side}:-2"),
        Some(side) => format!("scale=-2:{side}"),
        None => "crop=trunc(iw/2)*2:trunc(ih/2)*2".to_owned(),
    };
    let mut filters = Vec::new();
    if video.is_interlaced {
        // Its lines are of two moments in turn, which shows as combs where something moves.
        filters.push("bwdif=mode=send_frame:deint=interlaced");
    }
    filters.push(&scale);
    if video.hdr.is_some() && !is_deep {
        filters.push(FOR_ALL_SCREENS);
    }
    filters.join(",")
}

/// The filter that makes a moving GIF. It has 256 colors at most, which are chosen for what moves in it.
#[must_use]
pub fn gif_filter(video: &Video, width: f64, frames_per_second: f64) -> String {
    // Its pixels are as wide as they are high. Those of a DVD aren't, so both sides go by the size as it is seen.
    let wide = width.min(video.width);
    let high = js::round(video.height * wide / video.width);
    let [rate, wide, high] = [frames_per_second, wide, high].map(js::text);
    let small = format!("fps={rate},scale={wide}:{high}:flags=lanczos,split[a][b]");
    let colors = "[a]palettegen=stats_mode=diff[colors];[b][colors]paletteuse=dither=sierra2_4a";
    format!("{},{small};{colors}", filter_for(video, false, None))
}
