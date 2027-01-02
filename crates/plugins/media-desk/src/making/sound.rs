//! What can be done with the sound of a video while its picture stays as it is.

use crate::clip::{Clip, Kind, Sound};
use crate::containers::{Making, container_of, fits_sound, stream_args};
use crate::encoders::Quality;
use crate::ffmpeg::{Command, Options, owned};
use crate::sounds::sound_options;
use glint_plugin::js;

/// The type of file that takes a sound as it is. An MKA takes all that no other does.
#[must_use]
pub fn type_for(sound: &Sound) -> &'static str {
    match &*sound.of.codec {
        "aac" | "alac" => "m4a",
        "mp3" => "mp3",
        "opus" => "opus",
        "vorbis" => "ogg",
        "flac" => "flac",
        "ac3" => "ac3",
        "eac3" => "eac3",
        "dts" => "dts",
        codec if codec.starts_with("pcm_") => "wav",
        _ => "mka",
    }
}

/// Takes one sound out of a clip, into a file of the type `kind`. It is copied if that can have it as it is.
#[must_use]
pub fn taken_out(clip: &Clip, sound: &Sound, kind: &str) -> Command {
    let to = container_of(kind);
    let options = if fits_sound(sound, to) {
        Options::copy()
    } else {
        sound_options(to.sound.becomes, sound, Quality::High)
    };
    let mut args = owned(&["-i", &clip.file.path, "-map", &format!("0:{}", sound.of.index)]);
    args.extend(options.args("a:0"));
    args.extend(owned(to.args));
    Command::of(args)
}

/// Copies all of a clip but its sounds.
#[must_use]
pub fn silenced(clip: &Clip) -> Command {
    let mut args = owned(&["-i", &clip.file.path]);
    args.extend(copies_of(clip, |kind| kind != Kind::Audio));
    Command::of(args)
}

/// The arguments that copy the streams of some kinds.
fn copies_of(clip: &Clip, is_copied: impl Fn(Kind) -> bool) -> Vec<String> {
    let mut some = clip.clone();
    some.streams.retain(|stream| is_copied(stream.kind()));
    stream_args(&some, container_of(&clip.file.kind()), &Making::default())
}

/// How another sound is put into a video.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dubbing {
    /// Whether the video's own sound can still be heard.
    pub is_mixed: bool,
    /// How loud the other one is, where 1 is as it was.
    pub volume: f64,
    /// Whether it begins again when it ends before the video does.
    pub is_repeated: bool,
}

/// Puts the first sound of the clip `other` into a `clip`, which stays as long as it is. Without a sound there, there is
/// nothing to put in.
#[must_use]
pub fn dubbed(clip: &Clip, other: &Clip, dubbing: Dubbing) -> Option<Command> {
    let added = other.sounds().next()?;
    let to = container_of(&clip.file.kind());
    let one = format!("[1:{}]volume={}", added.of.index, js::text(dubbing.volume));
    let graph = match clip.sounds().next().filter(|_| dubbing.is_mixed) {
        // The sum of two sounds can be too loud for the file. The last filter holds that down.
        Some(own) => format!(
            "[0:{}]apad[own];{one},apad[other];[own][other]amix=normalize=0,alimiter=level=0[sound]",
            own.of.index
        ),
        None => format!("{one}[sound]"),
    };
    let loops = if dubbing.is_repeated { "-1" } else { "0" };
    let both = Sound {
        channels: 2.0,
        ..added.clone()
    };
    let options =
        Options::default()
            .with("ar", 48_000)
            .with("ac", 2)
            .and(sound_options(to.sound.becomes, &both, Quality::High));
    let mut args = owned(&["-i", &clip.file.path, "-stream_loop", loops, "-i", &other.file.path]);
    args.extend(owned(&["-filter_complex", &graph]));
    args.extend(copies_of(clip, |kind| !matches!(kind, Kind::Audio | Kind::Attachment)));
    args.extend(owned(&["-map", "[sound]"]));
    args.extend(options.args("a:0"));
    // ffmpeg can't write a sound behind the fonts for subtitles.
    args.extend(copies_of(clip, |kind| kind == Kind::Attachment));
    args.extend(["-t".to_owned(), js::text(clip.seconds)]);
    Some(Command::of(args))
}

/// Lets the sounds of a clip begin so many seconds later, or earlier if there are less than none.
#[must_use]
pub fn shifted(clip: &Clip, later: f64) -> Command {
    let (path, kind) = (&*clip.file.path, clip.file.kind());
    let to = container_of(&kind);
    let mut args = owned(&["-i", path]);
    if kind == "avi" {
        // An AVI can't say that its sound begins later. Silence before it does the same.
        let filter = if later > 0.0 {
            format!("adelay={}:all=1", js::text(later * 1_000.0))
        } else {
            format!("atrim=start={},asetpts=PTS-STARTPTS", js::text(-later))
        };
        let making = Making {
            sound: &|sound| {
                Options::default()
                    .with("filter", &filter)
                    .and(sound_options(to.sound.becomes, sound, Quality::High))
            },
            ..Making::default()
        };
        args.extend(stream_args(clip, to, &making));
        return Command::of(args);
    }
    let (how, by) = if later > 0.0 {
        ("-itsoffset", later)
    } else {
        ("-ss", -later)
    };
    args.extend(owned(&[how, &js::text(by), "-i", path]));
    let making = Making {
        sound: &|_| Options::copy().with("copypriorss", 0),
        from: |kind| u32::from(kind == Kind::Audio),
        ..Making::default()
    };
    args.extend(stream_args(clip, to, &making));
    Command::of(args)
}
