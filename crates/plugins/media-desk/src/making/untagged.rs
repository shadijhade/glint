//! Copies a file without what tells about the one who made it.

use crate::clip::{Clip, Kind, tag};
use crate::containers::{Making, container_of, stream_args, streams_for};
use crate::ffmpeg::{Command, owned};
use crate::sounds::taken_along;
use crate::tags::is_of_camera;

/// The tags without which one couldn't tell sounds and subtitles apart, or couldn't have fonts at all.
const fn needed(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Video => &["language"],
        Kind::Audio | Kind::Subtitle => &["language", "title"],
        Kind::Attachment => &["filename", "mimetype"],
        Kind::Cover | Kind::Data => &[],
    }
}

/// Copies a clip without its tags and without what its camera wrote besides. Languages and chapters stay.
#[must_use]
pub fn untagged(whole: &Clip) -> Command {
    let kind = whole.file.kind();
    let to = container_of(&kind);
    let mut clip = whole.clone();
    clip.streams.retain(|stream| !is_of_camera(stream));
    let mut args = owned(&["-i", &clip.file.path]);
    args.extend(owned(&["-map_metadata:g", "-1", "-map_metadata:s", "-1"]));
    let making = Making {
        sound: &|sound| taken_along(sound, &kind),
        ..Making::default()
    };
    args.extend(stream_args(&clip, to, &making));
    for (number, stream) in streams_for(&clip, to).into_iter().enumerate() {
        // The tags of an Ogg's stream are those of all of it.
        let names = if clip.tags_at == "g" {
            needed(stream.kind())
        } else {
            &[]
        };
        for name in names {
            if let Some(value) = tag(&stream.of().tags, name).filter(|value| !value.is_empty()) {
                args.extend([format!("-metadata:s:{number}"), format!("{name}={value}")]);
            }
        }
    }
    // With this, ffmpeg doesn't write its own name into the file.
    args.extend(owned(&["-fflags", "+bitexact"]));
    Command::of(args)
}
