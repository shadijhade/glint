//! How a video becomes smaller: what of it fits below a size, and what that does to its picture.

use super::parts::{Part, length_of};
use crate::clip::{Clip, Sound, Stream, Video};
use crate::containers::{Container, MKV, Making, fits_sound, stream_args};
use crate::encoders::{Aim, Codec, Quality};
use crate::ffmpeg::{Command, Options, Tell, make, owned, untold};
use crate::filters::{picture_options, side_of};
use crate::sounds::sound_options;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::math::pow;
use glint_plugin::{js, say};
use std::rc::Rc;

/// The usual short sides of a picture.
pub const SIDES: [f64; 7] = [2_160.0, 1_440.0, 1_080.0, 720.0, 480.0, 360.0, 240.0];

/// How many bits a second an H.264 needs to look good, with 1920 × 1080 pixels and 30 pictures a second.
const GOOD: f64 = 1_900_000.0;

/// With fewer bits a second, nothing can be made out in a picture.
const LEAST: f64 = 40_000.0;

/// How a picture will look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Looks {
    /// As before, to most eyes.
    Good,
    /// Softer than before.
    Soft,
    /// One sees what is missing.
    Poor,
}

/// What of a size goes to what.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Share {
    /// Bits a second for the picture.
    pub picture: f64,
    /// And for the sound.
    pub sound: f64,
    /// The short side of the picture.
    pub side: f64,
    /// How it will look.
    pub looks: Looks,
}

/// What the `video` of a clip can have below `limit` bytes, unless it is too long for that. A `side` of 0 leaves the choice
/// to this.
#[must_use]
pub fn share_of(clip: &Clip, video: &Video, limit: f64, codec: Codec, side: f64) -> Option<Share> {
    // Where everything is in the file has to be written there, too.
    let all = (limit * 8.0 * 0.98 - 40_000.0) / clip.seconds - 6_000.0;
    let sound = if clip.sounds().next().is_some() {
        sound_share(all)
    } else {
        0.0
    };
    let picture = all - sound;
    if picture < LEAST {
        return None;
    }
    let richness = |side: f64| picture / bits_for_good(video, side, codec);
    // With fewer than about half of the bits that it needs, a picture looks better when it is made smaller. So says VMAF.
    let own = side_of(video);
    let mut sides = vec![own];
    sides.extend(SIDES.into_iter().filter(|one| *one < own));
    let fits = |one: &f64| {
        if side > 0.0 {
            *one <= side
        } else {
            richness(*one) >= 0.45
        }
    };
    let best = sides.iter().copied().find(fits).or_else(|| sides.last().copied())?;
    // On a screen, one that was made smaller than 1080p is seen as large as before, and looks softer than that.
    let rich = richness(own.min(1_080.0).max(best));
    Some(Share {
        picture,
        sound,
        side: best,
        looks: if rich >= 1.0 {
            Looks::Good
        } else if rich >= 0.25 {
            Looks::Soft
        } else {
            Looks::Poor
        },
    })
}

/// The more there is for all, the more of it the sound gets.
fn sound_share(all: f64) -> f64 {
    if all < 300_000.0 {
        48_000.0
    } else if all < 600_000.0 {
        64_000.0
    } else if all < 1_500_000.0 {
        96_000.0
    } else {
        128_000.0
    }
}

/// How many bits a second a picture needs to look good. That grows slower than the number of its pixels.
fn bits_for_good(video: &Video, side: f64, codec: Codec) -> f64 {
    // How many a codec needs for the same picture, against H.264.
    let needs = match codec {
        Codec::H264 => 1.0,
        Codec::Hevc | Codec::Vp9 => 0.65,
        Codec::Av1 => 0.6,
    };
    let rate = Some(video.frames_per_second).filter(|rate| *rate > 0.0).unwrap_or(30.0);
    let pixels = video.width * video.height * pow(side / side_of(video), 2.0) * rate;
    GOOD * needs * pow(pixels / (1_920.0 * 1_080.0 * 30.0), 0.75)
}

/// What is to become of a video.
#[derive(Clone)]
pub struct Smaller {
    /// How good its picture is to be, or how large.
    pub aim: Aim,
    /// The longest that the short side of its picture may be, if that matters.
    pub side: Option<f64>,
    /// What is done with a sound.
    pub sound: Rc<dyn Fn(&Sound) -> Options>,
}

/// Encodes a video, or a `part` of it. A sound that has fewer bits already is copied.
#[must_use]
pub fn shrunk(clip: &Clip, to: &Container, encoder: &str, smaller: &Smaller, part: Option<Part>) -> Command {
    let making = Making {
        picture: &|video| picture_options(video, encoder, smaller.aim, smaller.side),
        sound: &|sound| {
            let options = (smaller.sound)(sound);
            let most = options.get("b").map_or(f64::NAN, js::number);
            let is_small = sound.of.bits_per_second.is_some_and(|bits| bits <= most);
            if is_small && fits_sound(sound, to) {
                Options::copy()
            } else {
                options
            }
        },
        ..Making::default()
    };
    let mut args = Vec::new();
    if let Some(Part { from, to }) = part {
        args.extend(["-ss".to_owned(), js::text(from), "-to".to_owned(), js::text(to)]);
    }
    args.extend(owned(&["-i", &clip.file.path]));
    args.extend(stream_args(clip, to, &making));
    Command::of(args)
}

/// The `clip` with nothing but its picture and its first sound, for a file that has to stay below a size.
#[must_use]
pub fn bare(clip: &Clip) -> Clip {
    let video = clip.video().cloned().map(Stream::Video);
    let sound = clip.sounds().next().cloned().map(Stream::Sound);
    Clip {
        streams: video.into_iter().chain(sound).collect(),
        ..clip.clone()
    }
}

/// Writes a video of a `share` at `path`. What comes out larger than `limit` bytes is made again with fewer bits.
///
/// # Errors
///
/// When it doesn't get small enough, or ffmpeg can't write it.
pub async fn make_below(
    path: &str,
    limit: f64,
    share: Share,
    command_for: impl Fn(&Smaller) -> Command,
    tell: &Tell,
) -> Done {
    let sound: Rc<dyn Fn(&Sound) -> Options> = Rc::new(move |sound| {
        Options::default()
            .with("c", "aac")
            .with("b", js::text(share.sound))
            .with("ac", js::text(sound.channels.min(2.0)))
    });
    let mut bits = share.picture;
    for _ in 0..3 {
        let smaller = Smaller {
            aim: Aim::Bits(bits),
            side: Some(share.side),
            sound: Rc::clone(&sound),
        };
        let bytes = make(path, command_for(&smaller), tell).await?;
        if bytes <= limit {
            return Ok(());
        }
        bits *= limit / bytes * 0.95;
    }
    Err(Fault::said(say!(
        "It doesn't get small enough. Take fewer lines, or allow more"
    )))
}

/// Writes a smaller video at `path`, unless it comes out as large as the `clip` that it is made of.
///
/// # Errors
///
/// When it does, or ffmpeg can't write it.
pub async fn make_smaller(path: &str, clip: &Clip, command: Command, tell: &Tell) -> Done {
    let bytes = make(path, command, tell).await?;
    if bytes > clip.file.size * 0.98 {
        return Err(Fault::said(say!("It doesn't get smaller with these settings")));
    }
    Ok(())
}

/// What a video of a `quality` is to become. A `side` of 0 leaves its picture as large as it is.
#[must_use]
pub fn of_quality(quality: Quality, side: f64, to: &Container) -> Smaller {
    let codec = to.sound.becomes;
    Smaller {
        aim: Aim::Quality(quality),
        side: Some(side).filter(|side| *side > 0.0),
        sound: Rc::new(move |sound| sound_options(codec, sound, quality)),
    }
}

/// About how many bytes a video comes to. Three short parts of it are encoded for that, and thrown away.
///
/// # Errors
///
/// When ffmpeg can't.
pub async fn estimate(clip: &Clip, encoder: &str, smaller: &Smaller) -> Done<f64> {
    let bytes_of = async |part: Option<Part>| {
        let Command { mut args, input } = shrunk(clip, &MKV, encoder, smaller, part);
        args.extend(owned(&["-f", "matroska"]));
        // Windows throws away what is written to `NUL`.
        make("NUL", Command { args, input }, &untold()).await
    };
    // Parts say nothing about a video when nobody knows how long it is.
    if clip.seconds <= 0.0 {
        return bytes_of(None).await;
    }
    let parts = samples_of(clip.seconds);
    let mut bytes = 0.0;
    for part in &parts {
        bytes += bytes_of(Some(*part)).await?;
    }
    Ok(js::round(bytes / length_of(parts) * clip.seconds))
}

/// Parts that stand for all of so many seconds.
fn samples_of(seconds: f64) -> Vec<Part> {
    if seconds <= 12.0 {
        return vec![Part { from: 0.0, to: seconds }];
    }
    let begins = [0.1, 0.45, 0.8].map(|at| at * seconds);
    begins.map(|from| Part { from, to: from + 3.0 }).to_vec()
}
