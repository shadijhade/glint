//! Encodes pieces of videos or of sounds anew, one after another, all in the shape of the first one.

use super::pieces::{Piece, chapter_args, chapters_of, extras_from_second, none_from_before, tag_args};
use crate::clip::{Clip, Sound, Video, tag};
use crate::containers::{Container, Making, known, stream_args};
use crate::encoders::{Aim, Quality, encoding_options};
use crate::ffmpeg::{Command, Options, owned};
use crate::filters::{filter_for, keeps_depth, picture_options};
use crate::sounds::sound_options;
use glint_plugin::js;
use std::fmt::Write as _;
use std::rc::Rc;

/// Encodes one piece, with all that its file has besides the picture and the sound.
#[must_use]
pub fn piece_anew(piece: &Piece, to: &Container, encoder: &str) -> Command {
    let clip = &*piece.clip;
    let making = Making {
        picture: &|video| picture_options(video, encoder, Aim::Quality(Quality::High), None),
        sound: &|sound| sound_options(to.sound.becomes, sound, Quality::High),
        subtitles: none_from_before(),
        from: extras_from_second,
    };
    let mut args = input_of(piece, piece.from);
    args.extend(owned(&["-i", &clip.file.path]));
    args.extend(chapter_args(&chapters_of(std::slice::from_ref(piece)), 2));
    args.extend(stream_args(clip, to, &making));
    Command::of(args)
}

/// The arguments that read a piece from a moment on.
fn input_of(piece: &Piece, from: f64) -> Vec<String> {
    let mut args = Vec::new();
    // Where a file begins and ends, ffmpeg knows better: to look for its beginning can lead behind that.
    if from > 0.0 {
        args.extend(["-ss".to_owned(), js::text(from)]);
    }
    if piece.to < piece.clip.seconds {
        args.extend(["-to".to_owned(), js::text(piece.to)]);
    }
    args.extend(owned(&["-i", &piece.clip.file.path]));
    args
}

/// Whether a file says where its key frames are. One that was made to be sent doesn't, such as those of camcorders.
#[must_use]
pub fn has_index(clip: &Clip) -> bool {
    !clip.format.starts_with("mpeg")
}

/// By how many seconds a piece is read too early. Without an index, there may be no key frame where it begins.
fn lead_of(piece: &Piece) -> f64 {
    if has_index(&piece.clip) {
        0.0
    } else {
        piece.from.min(5.0)
    }
}

/// What all pieces are to have in common.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// The picture, if they have one.
    pub video: Option<Video>,
    /// One for each track of sound.
    pub sounds: Vec<Sound>,
}

/// The shape of the first clip, with as many tracks of sound as the one has that has the most.
#[must_use]
pub fn shape_of(clips: &[Rc<Clip>]) -> Shape {
    let mut video = clips.first().and_then(|clip| clip.video()).cloned();
    let mut sounds: Vec<Sound> = Vec::new();
    for clip in clips {
        if clip.sounds().count() > sounds.len() {
            sounds = clip.sounds().cloned().collect();
        }
    }
    // The new one can be in HDR only when all of them are.
    let hdr = video.as_ref().and_then(|video| video.hdr);
    let is_mixed = clips.iter().any(|clip| clip.video().and_then(|video| video.hdr) != hdr);
    if let Some(video) = video.as_mut().filter(|_| is_mixed) {
        video.hdr = None;
        video.bits = 8;
    }
    Shape { video, sounds }
}

/// Encodes pieces into one file of this `shape`. If they have a picture, that is done with the `encoder`.
#[must_use]
pub fn pieces_anew(pieces: &[Piece], shape: &Shape, to: &Container, encoder: &str) -> Command {
    let is_deep = shape.video.as_ref().is_some_and(|video| keeps_depth(video, encoder));
    let mut graph: Vec<String> = Vec::new();
    let mut args = Vec::new();
    for (number, piece) in pieces.iter().enumerate() {
        args.extend(input_of(piece, piece.from - lead_of(piece)));
        graph.extend(evened(piece, number, shape, is_deep));
    }
    graph.push(joined(pieces.len(), shape));
    args.extend(chapter_args(&chapters_of(pieces), pieces.len()));
    args.extend(["-filter_complex".to_owned(), graph.join(";")]);
    if let Some(video) = &shape.video {
        let options = encoding_options(encoder, Aim::Quality(Quality::High), is_deep);
        args.extend(owned(&["-map", "[v]"]));
        args.extend(known(options, video, to).args("v:0"));
    }
    for (track, sound) in shape.sounds.iter().enumerate() {
        let language = tag(&sound.of.tags, "language").unwrap_or("und");
        let named = Options::default().with("metadata:s", format!("language={language}"));
        let options = sound_options(to.sound.becomes, sound, Quality::High).and(named);
        args.extend(["-map".to_owned(), format!("[a{track}]")]);
        args.extend(options.args(&format!("a:{track}")));
    }
    args.extend(tag_args(pieces, 0));
    args.extend(owned(to.args));
    Command::of(args)
}

/// The name of the layout for so many speakers. Most become stereo.
fn layout_for(channels: f64) -> &'static str {
    [(1.0, "mono"), (6.0, "5.1"), (8.0, "7.1")]
        .into_iter()
        .find(|(count, _)| (count - channels).abs() < 0.5)
        .map_or("stereo", |(_, name)| name)
}

/// The filters that give the picture and the sounds of one piece the shape of all.
fn evened(piece: &Piece, number: usize, shape: &Shape, is_deep: bool) -> Vec<String> {
    let (clip, length) = (&*piece.clip, piece.part().length());
    let lead = lead_of(piece);
    let within = |a: &str| {
        if has_index(clip) {
            return String::new();
        }
        let (begins, ends) = (js::text(lead), js::text(lead + piece.to - piece.from));
        format!("{a}trim={begins}:{ends},{a}setpts=PTS-{begins}/TB,")
    };
    let own: Vec<&Sound> = clip.sounds().collect();
    let tracks = shape.sounds.iter().enumerate().map(|(track, sound)| {
        let (rate, layout) = (js::text(sound.samples_per_second), layout_for(sound.channels));
        let filter = match own.get(track) {
            Some(own) => format!(
                "[{number}:{}]{}aformat=sample_rates={rate}:channel_layouts={layout}",
                own.of.index,
                within("a")
            ),
            None => format!("anullsrc=r={rate}:cl={layout},atrim=duration={}", js::text(length)),
        };
        format!("{filter}[a{number}_{track}]")
    });
    let mut filters = Vec::new();
    if let (Some(all), Some(own)) = (&shape.video, clip.video()) {
        let rate = Some(all.frames_per_second).filter(|rate| *rate > 0.0).unwrap_or(30.0);
        filters.push(format!(
            "[{number}:{}]{}{},{},fps={}[v{number}]",
            own.of.index,
            within(""),
            filter_for(own, is_deep, None),
            fitted(own, all),
            js::text(rate),
        ));
    }
    filters.extend(tracks);
    filters
}

/// The filter that makes a picture as large as fits into the size of all, with black around it.
fn fitted(own: &Video, all: &Video) -> String {
    let [wide, high] = [all.width, all.height].map(|side| side - side % 2.0);
    let scale = (wide / own.width).min(high / own.height);
    // This is its size as it is seen. ffmpeg would go by that of its pixels, which can be wider than high.
    let seen = [own.width, own.height].map(|side| js::text(2.0 * js::round(side * scale / 2.0)));
    format!(
        "scale={},pad={}:{}:-1:-1,setsar=1",
        seen.join(":"),
        js::text(wide),
        js::text(high)
    )
}

/// The filter that puts all pieces one after another.
fn joined(count: usize, shape: &Shape) -> String {
    let (has_picture, tracks) = (shape.video.is_some(), shape.sounds.len());
    let mut graph = String::new();
    for number in 0..count {
        if has_picture {
            let _ = write!(graph, "[v{number}]");
        }
        for track in 0..tracks {
            let _ = write!(graph, "[a{number}_{track}]");
        }
    }
    let _ = write!(graph, "concat=n={count}:v={}:a={tracks}", u32::from(has_picture));
    if has_picture {
        graph += "[v]";
    }
    for track in 0..tracks {
        let _ = write!(graph, "[a{track}]");
    }
    graph
}
