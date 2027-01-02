//! The types of files, what can be in each of them, and how a new file is put together.

use crate::clip::{Clip, Kind, Sound, Stream, Video};
use crate::encoders::Codec;
use crate::ffmpeg::{Options, owned};
use crate::sounds::SoundCodec;

/// What a type of file takes as it is, and what is made of all else.
#[derive(Debug, Clone, Copy)]
pub struct Takes<Becomes> {
    /// Whether it takes what is written as this codec.
    pub fits: fn(&str) -> bool,
    /// What all others become.
    pub becomes: Becomes,
}

/// What a type of file can have in it.
#[derive(Debug, Clone, Copy)]
pub struct Container {
    /// Moving pictures, if it can have one.
    pub picture: Option<Takes<Codec>>,
    /// Sounds.
    pub sound: Takes<SoundCodec>,
    /// Subtitles that are letters, if it can have some.
    pub subtitles: Option<Takes<&'static str>>,
    /// What else can be in it: the cover of a song, or the fonts for subtitles.
    pub extra: Option<Kind>,
    /// Whether it is built as an MP4 is.
    pub is_mp4: bool,
    /// What ffmpeg is told of the whole file.
    pub args: &'static [&'static str],
}

const fn takes<Becomes>(fits: fn(&str) -> bool, becomes: Becomes) -> Takes<Becomes> {
    Takes { fits, becomes }
}

/// Any codec that has a name.
const fn any(codec: &str) -> bool {
    !codec.is_empty()
}

/// Uncompressed samples as a MOV can have them: `pcm_s16le`.
fn is_plain(codec: &str) -> bool {
    let samples = codec.strip_prefix("pcm_s").or_else(|| codec.strip_prefix("pcm_f"));
    let bits = samples.and_then(|samples| samples.strip_suffix("le").or_else(|| samples.strip_suffix("be")));
    bits.is_some_and(|bits| bits.len() == 2 && bits.bytes().all(|digit| digit.is_ascii_digit()))
}

/// One that has only sounds of this kind.
const SOUND_ALONE: Container = Container {
    picture: None,
    sound: takes(|codec| codec == "mp3", SoundCodec::Mp3),
    subtitles: None,
    extra: None,
    is_mp4: false,
    args: &[],
};

/// MP4.
pub static MP4: Container = Container {
    picture: Some(takes(|codec| matches!(codec, "h264" | "hevc" | "av1"), Codec::H264)),
    sound: takes(
        |codec| matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac"),
        SoundCodec::Aac,
    ),
    subtitles: Some(takes(|codec| codec == "mov_text", "mov_text")),
    extra: Some(Kind::Cover),
    is_mp4: true,
    // What it begins with is written last. In front, a video can be watched while it still comes over the internet.
    args: &["-f", "mp4", "-movflags", "+faststart"],
};

/// `WebM`.
pub static WEBM: Container = Container {
    picture: Some(takes(|codec| matches!(codec, "vp8" | "vp9" | "av1"), Codec::Vp9)),
    sound: takes(|codec| matches!(codec, "opus" | "vorbis"), SoundCodec::Opus),
    subtitles: Some(takes(|codec| codec == "webvtt", "webvtt")),
    extra: None,
    is_mp4: false,
    args: &[],
};

/// MKV, which takes nearly all there is.
pub static MKV: Container = Container {
    picture: Some(takes(any, Codec::H264)),
    sound: takes(any, SoundCodec::Aac),
    subtitles: Some(takes(
        |codec| {
            matches!(
                codec,
                "subrip" | "ass" | "ssa" | "webvtt" | "hdmv_pgs_subtitle" | "dvd_subtitle" | "dvb_subtitle"
            )
        },
        "srt",
    )),
    extra: Some(Kind::Attachment),
    is_mp4: false,
    args: &[],
};

/// Apple's MOV.
pub static MOV: Container = Container {
    picture: Some(takes(
        |codec| matches!(codec, "h264" | "hevc" | "prores" | "dnxhd" | "mjpeg"),
        Codec::H264,
    )),
    sound: takes(
        |codec| matches!(codec, "aac" | "mp3" | "ac3" | "eac3" | "alac") || is_plain(codec),
        SoundCodec::Aac,
    ),
    subtitles: Some(takes(|codec| codec == "mov_text", "mov_text")),
    extra: None,
    is_mp4: true,
    // The second one keeps what Apple's cameras write: the device, the place and the time there.
    args: &["-movflags", "+faststart+use_metadata_tags"],
};

static MP3: Container = Container {
    extra: Some(Kind::Cover),
    ..SOUND_ALONE
};

static M4A: Container = Container {
    sound: takes(|codec| matches!(codec, "aac" | "alac"), SoundCodec::Aac),
    extra: Some(Kind::Cover),
    is_mp4: true,
    args: &["-movflags", "+faststart"],
    ..SOUND_ALONE
};

static FLAC: Container = Container {
    sound: takes(|codec| codec == "flac", SoundCodec::Flac),
    extra: Some(Kind::Cover),
    ..SOUND_ALONE
};

static WAV: Container = Container {
    sound: takes(
        |codec| matches!(codec, "pcm_u8" | "pcm_s16le" | "pcm_s24le" | "pcm_s32le" | "pcm_f32le"),
        SoundCodec::Pcm,
    ),
    // A usual one can't say that it has more than 4 GB. Only those that do are written in the newer way.
    args: &["-rf64", "auto"],
    ..SOUND_ALONE
};

static OPUS: Container = Container {
    sound: takes(|codec| codec == "opus", SoundCodec::Opus),
    ..SOUND_ALONE
};

static OGG: Container = Container {
    sound: takes(|codec| matches!(codec, "vorbis" | "opus" | "flac"), SoundCodec::Vorbis),
    ..SOUND_ALONE
};

/// Any other type, as `avi`. It takes what was in such a file before.
static OTHER: Container = Container {
    picture: Some(takes(any, Codec::H264)),
    sound: takes(any, SoundCodec::Mp3),
    subtitles: Some(takes(any, "srt")),
    extra: None,
    is_mp4: false,
    args: &[],
};

/// Another one that takes no MP3.
static OTHER_WITH_AAC: Container = Container {
    sound: takes(any, SoundCodec::Aac),
    ..OTHER
};

/// Those that files are made into, by their types. Two have another name besides.
static MADE: [(&str, &Container); 12] = [
    ("mp4", &MP4),
    ("m4v", &MP4),
    ("webm", &WEBM),
    ("mkv", &MKV),
    ("mov", &MOV),
    ("mp3", &MP3),
    ("m4a", &M4A),
    ("m4b", &M4A),
    ("flac", &FLAC),
    ("wav", &WAV),
    ("opus", &OPUS),
    ("ogg", &OGG),
];

fn made_as(kind: &str) -> Option<&'static Container> {
    MADE.iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, container)| *container)
}

/// What a file of the type `kind` can have in it.
#[must_use]
pub fn container_of(kind: &str) -> &'static Container {
    made_as(kind).unwrap_or(match kind {
        "flv" | "3gp" => &OTHER_WITH_AAC,
        _ => &OTHER,
    })
}

/// The type of a file that takes the place of the `clip` once all of it is encoded anew. Old types aren't written then.
#[must_use]
pub fn type_anew(clip: &Clip) -> String {
    let kind = clip.file.kind();
    if made_as(&kind).is_some() {
        kind
    } else if clip.video().is_some() {
        "mp4".to_owned()
    } else if kind.starts_with("aif") {
        "wav".to_owned()
    } else {
        "m4a".to_owned()
    }
}

/// The codec for a picture that doesn't fit into a file. H.264 can't show what needs an HDR screen.
#[must_use]
pub fn codec_for(video: Option<&Video>, to: &Container) -> Codec {
    let codec = to.picture.map_or(Codec::H264, |picture| picture.becomes);
    let is_hdr = video.is_some_and(|video| video.hdr.is_some());
    if is_hdr && codec == Codec::H264 {
        Codec::Hevc
    } else {
        codec
    }
}

/// Whether a picture can be copied into such a file.
#[must_use]
pub fn fits_picture(video: &Video, to: &Container) -> bool {
    video.is_timed && to.picture.is_some_and(|picture| (picture.fits)(&video.of.codec))
}

/// Whether a sound can be copied into such a file.
#[must_use]
pub fn fits_sound(sound: &Sound, to: &Container) -> bool {
    (to.sound.fits)(&sound.of.codec)
}

/// Whether a `stream` can be copied into such a file.
#[must_use]
pub fn fits(stream: &Stream, to: &Container) -> bool {
    match stream {
        Stream::Video(video) => fits_picture(video, to),
        Stream::Sound(sound) => fits_sound(sound, to),
        Stream::Other(Kind::Subtitle, of) => to.subtitles.is_some_and(|subtitles| (subtitles.fits)(&of.codec)),
        Stream::Other(kind, _) => to.extra == Some(*kind),
    }
}

/// Whether such a file can have what a `stream` has, copied or written another way.
fn can_have(stream: &Stream, to: &Container) -> bool {
    match stream {
        Stream::Video(_) => to.picture.is_some(),
        Stream::Sound(_) => true,
        // Those of discs are pictures, which can't be written as letters.
        Stream::Other(Kind::Subtitle, of) => {
            let is_text = matches!(&*of.codec, "subrip" | "ass" | "ssa" | "webvtt" | "mov_text" | "text");
            fits(stream, to) || (to.subtitles.is_some() && is_text)
        }
        Stream::Other(..) => fits(stream, to),
    }
}

/// What such a file can have of what is in a `clip`. One for sound alone has a single track.
#[must_use]
pub fn streams_for<'a>(clip: &'a Clip, to: &Container) -> Vec<&'a Stream> {
    let mut sounds = 0;
    let all = clip.streams.iter().filter(|stream| {
        let is_sound = stream.kind() == Kind::Audio;
        sounds += u32::from(is_sound);
        can_have(stream, to) && !(is_sound && to.picture.is_none() && sounds > 1)
    });
    all.collect()
}

/// What becomes of what is in a clip. All that isn't said here is copied.
pub struct Making<'a> {
    /// What is done with the picture.
    pub picture: &'a dyn Fn(&Video) -> Options,
    /// What is done with a sound.
    pub sound: &'a dyn Fn(&Sound) -> Options,
    /// What is said about subtitles besides.
    pub subtitles: Options,
    /// The number of the input that a stream comes from.
    pub from: fn(Kind) -> u32,
}

impl Default for Making<'_> {
    fn default() -> Self {
        Self {
            picture: &|_| Options::copy(),
            sound: &|_| Options::copy(),
            subtitles: Options::default(),
            from: |_| 0,
        }
    }
}

/// The letters by which ffmpeg knows the kinds of streams.
const fn letter_of(kind: Kind) -> char {
    match kind {
        Kind::Video | Kind::Cover => 'v',
        Kind::Audio => 'a',
        Kind::Subtitle => 's',
        Kind::Attachment => 't',
        Kind::Data => 'd',
    }
}

/// The arguments that put what is in a `clip` into a new file.
#[must_use]
pub fn stream_args(clip: &Clip, to: &Container, making: &Making<'_>) -> Vec<String> {
    let mut args = Vec::new();
    let mut letters = Vec::new();
    for stream in streams_for(clip, to) {
        let (kind, letter) = (stream.kind(), letter_of(stream.kind()));
        let number = letters.iter().filter(|other| **other == letter).count();
        letters.push(letter);
        args.push("-map".to_owned());
        args.push(format!("{}:{}", (making.from)(kind), stream.of().index));
        args.extend(become_of(stream, to, making).args(&format!("{letter}:{number}")));
    }
    args.extend(owned(to.args));
    args
}

fn become_of(stream: &Stream, to: &Container, making: &Making<'_>) -> Options {
    match stream {
        Stream::Video(video) => known((making.picture)(video), video, to),
        Stream::Sound(sound) => (making.sound)(sound),
        Stream::Other(Kind::Subtitle, _) => {
            let anew = to.subtitles.filter(|_| !fits(stream, to));
            let codec = anew.map_or("copy", |subtitles| subtitles.becomes);
            Options::default().with("c", codec).and(making.subtitles.clone())
        }
        Stream::Other(Kind::Cover, of) => {
            // An MP4 can't have any other.
            let is_known = !to.is_mp4 || matches!(&*of.codec, "mjpeg" | "png" | "bmp");
            Options::default()
                .with("c", if is_known { "copy" } else { "mjpeg" })
                .with("disposition", "attached_pic")
        }
        Stream::Other(..) => Options::copy(),
    }
}

/// Apple's players and Windows' only know H.265 in an MP4 when it is called `hvc1` there.
#[must_use]
pub fn known(options: Options, video: &Video, to: &Container) -> Options {
    let codec = options.get("c").unwrap_or_default();
    let is_hevc = if options.is_copy() {
        video.of.codec == "hevc"
    } else {
        codec.contains("hevc") || codec.contains("x265")
    };
    if to.is_mp4 && is_hevc {
        options.with("tag", "hvc1")
    } else {
        options
    }
}
