//! Makes another type of file of a video or a sound. What the new type can have as it is, is copied.

use crate::clip::Clip;
use crate::containers::{
    Container, Making, codec_for, container_of, fits, fits_picture, fits_sound, stream_args, streams_for,
};
use crate::encoders::{Aim, Codec, Quality};
use crate::ffmpeg::{Command, Options, owned};
use crate::filters::{gif_filter, picture_options};
use crate::sounds::sound_options;
use glint_plugin::say;
use std::fmt;

/// What a clip can become.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target(&'static str);

impl Target {
    /// Videos, and a GIF, which is a picture that moves.
    pub const PICTURES: [Self; 5] = [Self("mp4"), Self("webm"), Self("mkv"), Self("mov"), Self("gif")];
    /// Sounds alone.
    pub const SOUNDS: [Self; 5] = [Self("mp3"), Self("m4a"), Self("opus"), Self("flac"), Self("wav")];
    /// What videos become unless somebody has chosen something else.
    pub const MP4: Self = Self("mp4");
    /// And what sounds become.
    pub const MP3: Self = Self("mp3");

    /// Its type: "mp4".
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }

    /// The one with this `name`.
    #[must_use]
    pub fn by(name: &str) -> Option<Self> {
        let all = Self::PICTURES.into_iter().chain(Self::SOUNDS);
        all.into_iter().find(|target| target.name() == name)
    }

    /// What can be in it. A GIF is no such file.
    #[must_use]
    pub fn container(self) -> Option<&'static Container> {
        (self.0 != "gif").then(|| container_of(self.0))
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// The codec with which the picture of a clip has to be encoded anew for this container, if that is so.
#[must_use]
pub fn needed_codec(clip: &Clip, to: &Container) -> Option<Codec> {
    let video = clip
        .video()
        .filter(|video| to.picture.is_some() && !fits_picture(video, to))?;
    Some(codec_for(Some(video), to))
}

/// Makes a clip fit into this container. An `encoder` makes its picture anew. Without one, that is copied.
#[must_use]
pub fn converted(clip: &Clip, to: &Container, quality: Quality, encoder: Option<&str>) -> Command {
    let making = Making {
        picture: &|video| {
            encoder.map_or_else(Options::copy, |encoder| {
                picture_options(video, encoder, Aim::Quality(quality), None)
            })
        },
        sound: &|sound| {
            if fits_sound(sound, to) {
                Options::copy()
            } else {
                sound_options(to.sound.becomes, sound, quality)
            }
        },
        ..Making::default()
    };
    // Old files don't say when a picture is to be seen, which others need. ffmpeg can add that.
    let mut args = owned(&["-fflags", "+genpts", "-i", &clip.file.path]);
    args.extend(owned(&["-map_metadata", &format!("0:{}", clip.tags_at)]));
    args.extend(stream_args(clip, to, &making));
    Command::of(args)
}

/// Makes a picture that moves, without sound, over and over again. Without a video there is none.
#[must_use]
pub fn moving_gif(clip: &Clip, width: f64, frames_per_second: f64) -> Option<Command> {
    let video = clip.video()?;
    let filter = gif_filter(video, width, frames_per_second);
    let from = format!("0:{}", video.of.index);
    Some(Command::of(owned(&[
        "-i",
        &clip.file.path,
        "-map",
        &from,
        "-vf",
        &filter,
        "-loop",
        "0",
    ])))
}

/// Why nothing is made of a clip, if that is so.
#[must_use]
pub fn hindrance_of(clip: &Clip, target: Target) -> Option<String> {
    let to = target.container();
    let has_picture = to.is_none_or(|to| to.picture.is_some());
    if has_picture && clip.video().is_none() {
        return Some(say!("There is no picture in it"));
    }
    let to = to?;
    if !has_picture && clip.sounds().next().is_none() {
        return Some(say!("There is no sound in it"));
    }
    let is_one = clip.file.kind() == target.name() && streams_for(clip, to).into_iter().all(|stream| fits(stream, to));
    is_one.then(|| say!("It is one already"))
}
