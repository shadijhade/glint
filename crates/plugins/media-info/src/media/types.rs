//! What is known of a media file: its container, its tracks, its chapters and tags, the subtitles beside it, and what there is to
//! say about all that.

use std::sync::Arc;

/// The types of files with pictures.
pub const VIDEO_TYPES: [&str; 15] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "asf", "flv", "f4v", "3gp", "3g2", "mts", "m2ts", "ogv",
];

/// The types of files with sound alone.
pub const AUDIO_TYPES: [&str; 14] = [
    "mp3", "m4a", "m4b", "flac", "wav", "ogg", "oga", "opus", "wma", "aif", "aiff", "mka", "aac", "caf",
];

/// The types of files with subtitles, which lie beside a video.
pub const SUBTITLE_TYPES: [&str; 8] = ["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "lrc"];

/// Whether a file of this type, in small letters, is one that can be read here.
#[must_use]
pub fn is_media(kind: &str) -> bool {
    VIDEO_TYPES.contains(&kind) || AUDIO_TYPES.contains(&kind)
}

/// What a track is for, as far as its container says that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Flags {
    /// Whether it is there to be played at all.
    pub is_enabled: Option<bool>,
    /// Whether it plays when nobody chooses.
    pub is_default: Option<bool>,
    /// Whether it is shown to everybody, as what is said in another language.
    pub is_forced: Option<bool>,
    /// Whether it is in the language in which it was made.
    pub is_original: Option<bool>,
    /// Whether somebody speaks about what is seen.
    pub is_commentary: Option<bool>,
    /// Whether it is for who hears badly.
    pub is_for_deaf: Option<bool>,
    /// Whether it is for who sees badly.
    pub is_for_blind: Option<bool>,
}

/// Whether whole pictures are drawn, or every second line of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scan {
    /// Whole ones.
    Progressive,
    /// Every second line.
    Interlaced,
}

impl Scan {
    /// As reports have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Progressive => "Progressive",
            Self::Interlaced => "Interlaced",
        }
    }
}

/// Which part of the values for a color is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Range {
    /// As television has it: without the darkest and the brightest.
    Limited,
    /// All.
    Full,
}

impl Range {
    /// As reports have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Limited => "Limited",
            Self::Full => "Full",
        }
    }
}

/// How long each picture stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FpsMode {
    /// As long as every other.
    Constant,
    /// Some longer than others.
    Variable,
}

impl FpsMode {
    /// As reports have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Constant => "CFR",
            Self::Variable => "VFR",
        }
    }
}

/// How the bits of a sound are given out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitrateMode {
    /// As many in each second.
    Constant,
    /// More where there is more to hear.
    Variable,
    /// As many as it takes to lose nothing.
    Lossless,
}

impl BitrateMode {
    /// As reports have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Constant => "CBR",
            Self::Variable => "VBR",
            Self::Lossless => "Lossless",
        }
    }
}

/// The screen that a picture was made on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Mastering {
    /// How bright it gets, in candela for each square meter.
    pub brightest: Option<f64>,
    /// How dark.
    pub darkest: Option<f64>,
    /// Its colors.
    pub primaries: Option<&'static str>,
}

/// What is said of Dolby Vision.
#[derive(Debug, Clone, PartialEq)]
pub struct DolbyVision {
    /// Its profile.
    pub profile: f64,
    /// Its level.
    pub level: f64,
    /// Whether it has the data for each picture.
    pub rpu: bool,
    /// Whether it has a second layer.
    pub el: bool,
    /// Whether it has a first one.
    pub bl: bool,
    /// What other screens can make of it: 1 is HDR10, 2 SDR and 4 HLG.
    pub compatible: Option<f64>,
    /// "Dolby Vision 8.1 (HDR10)".
    pub label: String,
}

/// A track with pictures.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct VideoTrack {
    /// Which of them it is, from 1 on.
    pub index: usize,
    /// Its number in the container.
    pub id: Option<f64>,
    /// "HEVC / H.265".
    pub codec: String,
    /// "hvc1".
    pub codec_id: Option<String>,
    /// "Main 10".
    pub profile: Option<String>,
    /// "5.1".
    pub level: Option<String>,
    /// "High".
    pub tier: Option<&'static str>,
    /// How many pixels it is wide.
    pub width: f64,
    /// How many pixels it is high.
    pub height: f64,
    /// How wide it is to be shown.
    pub display_width: Option<f64>,
    /// How high it is to be shown.
    pub display_height: Option<f64>,
    /// The shape of a pixel.
    pub sar: Option<String>,
    /// The shape of the picture.
    pub dar: Option<String>,
    /// By how many degrees it is to be turned.
    pub rotation: Option<f64>,
    /// How many pictures there are in a second.
    pub fps: Option<f64>,
    /// Whether that is always the same.
    pub fps_mode: Option<FpsMode>,
    /// How many pictures there are.
    pub frame_count: Option<f64>,
    /// How many bits each color of a pixel has.
    pub bit_depth: Option<f64>,
    /// "4:2:0".
    pub chroma: Option<String>,
    /// Whether whole pictures are drawn.
    pub scan: Option<Scan>,
    /// "BT.2020".
    pub primaries: Option<&'static str>,
    /// "PQ (SMPTE ST 2084)".
    pub transfer: Option<&'static str>,
    /// "BT.2020 NCL".
    pub matrix: Option<&'static str>,
    /// Which part of the values is used.
    pub range: Option<Range>,
    /// "HDR10", or what Dolby Vision says of itself.
    pub hdr: Option<String>,
    /// What is said of Dolby Vision, if it has that.
    pub dolby_vision: Option<DolbyVision>,
    /// The screen that it was made on.
    pub mastering: Option<Mastering>,
    /// How bright the brightest pixel is.
    pub max_cll: Option<f64>,
    /// How bright the brightest picture is.
    pub max_fall: Option<f64>,
    /// How many bits it has in a second.
    pub bitrate: Option<f64>,
    /// How many seconds it lasts.
    pub duration: Option<f64>,
    /// How many pictures the next one can look back at.
    pub ref_frames: Option<f64>,
    /// How many bytes it has.
    pub stream_bytes: Option<f64>,
    /// Its language.
    pub language: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// What has written it.
    pub encoder: Option<String>,
    /// What it is for.
    pub flags: Flags,
}

impl VideoTrack {
    /// How wide and how high it is shown.
    #[must_use]
    pub fn shown(&self) -> (f64, f64) {
        let (width, height) = (self.display_width, self.display_height);
        (width.unwrap_or(self.width), height.unwrap_or(self.height))
    }
}

/// A track with sound.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AudioTrack {
    /// Which of them it is, from 1 on.
    pub index: usize,
    /// Its number in the container.
    pub id: Option<f64>,
    /// "AAC".
    pub codec: String,
    /// "mp4a".
    pub codec_id: Option<String>,
    /// "LC".
    pub profile: Option<String>,
    /// How many channels it has.
    pub channels: Option<f64>,
    /// "5.1".
    pub layout: Option<String>,
    /// How many samples each channel has in a second.
    pub sample_rate: Option<f64>,
    /// How many bits each of them has.
    pub bit_depth: Option<f64>,
    /// How many bits it has in a second.
    pub bitrate: Option<f64>,
    /// How those are given out.
    pub bitrate_mode: Option<BitrateMode>,
    /// How large it is beside what it would be as it is.
    pub compression: Option<f64>,
    /// How many seconds it lasts.
    pub duration: Option<f64>,
    /// How many samples there are.
    pub sample_count: Option<f64>,
    /// How many bytes it has.
    pub stream_bytes: Option<f64>,
    /// "Dolby Atmos (JOC)".
    pub spatial: Option<String>,
    /// Its language.
    pub language: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// What has written it.
    pub encoder: Option<String>,
    /// By how much it is to be louder or softer, so that all tracks are as loud.
    pub gain: Option<String>,
    /// The same for the whole album.
    pub album_gain: Option<String>,
    /// What it is for.
    pub flags: Flags,
}

/// A track with subtitles.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubtitleTrack {
    /// Which of them it is, from 1 on.
    pub index: usize,
    /// Its number in the container.
    pub id: Option<f64>,
    /// "`SubRip`".
    pub format: String,
    /// "`S_TEXT/UTF8`".
    pub codec_id: Option<String>,
    /// Its language.
    pub language: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// How many there are.
    pub frame_count: Option<f64>,
    /// What it is for.
    pub flags: Flags,
}

/// A file with subtitles beside a video.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sidecar {
    /// What it is called.
    pub name: String,
    /// Where it is.
    pub path: String,
    /// "`SubRip`".
    pub format: String,
    /// How many bytes it has.
    pub size: f64,
    /// Its language.
    pub language: Option<String>,
    /// Whether it is for what is said in another language alone.
    pub is_forced: bool,
    /// Whether it is for who hears badly.
    pub is_for_deaf: bool,
    /// How many there are.
    pub cues: Option<f64>,
    /// The folder beside the video that it is in.
    pub folder: Option<String>,
}

impl Sidecar {
    /// Where it is beside the video: "Subs/English.srt".
    #[must_use]
    pub fn place(&self) -> String {
        let folder = self.folder.as_ref();
        folder.map_or_else(|| self.name.clone(), |folder| format!("{folder}/{}", self.name))
    }
}

/// A chapter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chapter {
    /// Which of them it is, from 1 on.
    pub index: usize,
    /// At how many seconds it begins.
    pub start: f64,
    /// And where it ends.
    pub end: Option<f64>,
    /// What it is called.
    pub title: Option<String>,
    /// The language of that.
    pub language: Option<String>,
}

/// A file in the container: a font, or a picture.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Attachment {
    /// What it is called.
    pub name: String,
    /// "image/jpeg".
    pub mime: Option<String>,
    /// How many bytes it has.
    pub size: f64,
    /// What is said of it.
    pub description: Option<String>,
}

/// What a tag is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The whole file.
    General,
    /// The pictures.
    Video,
    /// The sound.
    Audio,
    /// The subtitles.
    Subtitle,
}

impl Scope {
    /// As reports have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Subtitle => "Subtitle",
        }
    }

    /// A tag with what it is about: "Artist", "Video / Encoder".
    #[must_use]
    pub fn about(self, key: &str) -> String {
        match self {
            Self::General => key.to_owned(),
            scope => format!("{} / {key}", scope.name()),
        }
    }
}

/// Something that the file says of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// What it is about.
    pub scope: Scope,
    /// What it is called.
    pub key: String,
    /// What it says.
    pub value: String,
}

/// The picture on the outside of a film or an album.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    /// "image/jpeg".
    pub mime: String,
    /// The picture.
    pub bytes: Arc<[u8]>,
    /// What is said of it.
    pub description: Option<String>,
}

/// Where it was filmed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// How far to the north.
    pub lat: f64,
    /// How far to the east.
    pub lon: f64,
    /// How high, in meters.
    pub altitude: Option<f64>,
}

/// How much it matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// It is only to be known.
    Info,
    /// It is something good.
    Good,
    /// It can be in the way.
    Warn,
    /// Something is wrong.
    Bad,
}

impl Severity {
    /// As a page and a report have it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Good => "good",
            Self::Warn => "warn",
            Self::Bad => "bad",
        }
    }
}

/// Something that there is to say about the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// What it is about, for code.
    pub code: &'static str,
    /// How much it matters.
    pub severity: Severity,
    /// What it is about.
    pub label: String,
    /// What there is to say.
    pub detail: String,
}

/// What a file is, by its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// Nothing that can be read here.
    #[default]
    Unknown,
    /// What most videos are.
    Mp4,
    /// What MP4 was made from, with the sign of Apple.
    QuickTime,
    /// MKV and MKA.
    Matroska,
    /// Matroska for the web.
    WebM,
    /// What Windows had first.
    Avi,
    /// The same for sound.
    Wav,
    /// What Apple had for sound.
    Aiff,
    /// MP3, MP2 and MP1.
    Mp3,
    /// FLAC.
    Flac,
    /// Opus, Vorbis and Theora.
    Ogg,
    /// WMV and WMA.
    Asf,
    /// Flash.
    Flv,
    /// Television and Blu-ray.
    MpegTs,
    /// AAC without a container.
    Aac,
    /// What Apple has for sound since.
    Caf,
}

impl Format {
    /// As people call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Mp4 => "MP4",
            Self::QuickTime => "QuickTime",
            Self::Matroska => "Matroska",
            Self::WebM => "WebM",
            Self::Avi => "AVI",
            Self::Wav => "WAV",
            Self::Aiff => "AIFF",
            Self::Mp3 => "MP3",
            Self::Flac => "FLAC",
            Self::Ogg => "Ogg",
            Self::Asf => "ASF",
            Self::Flv => "FLV",
            Self::MpegTs => "MPEG-TS",
            Self::Aac => "AAC",
            Self::Caf => "CAF",
        }
    }
}

/// The container.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Container {
    /// What it is.
    pub format: Format,
    /// "Base Media v2".
    pub profile: Option<String>,
    /// What else can read it.
    pub brands: Option<Vec<String>>,
    /// How many seconds it lasts.
    pub duration: Option<f64>,
    /// How many bits it has in a second.
    pub bitrate: Option<f64>,
    /// Whether it can play before all of it is there.
    pub is_fast: Option<bool>,
    /// When it was made, in milliseconds since 1970.
    pub created: Option<f64>,
    /// What has made it.
    pub writing_app: Option<String>,
    /// What has put it together.
    pub muxing_app: Option<String>,
    /// What it is called.
    pub title: Option<String>,
    /// Whether its type says something else.
    pub is_mismatch: bool,
    /// The sum of its sound.
    pub md5: Option<String>,
}

/// All that is known of a file.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Report {
    /// Where it is.
    pub path: String,
    /// What it is called.
    pub name: String,
    /// Its type.
    pub kind: String,
    /// How many bytes it has.
    pub size: f64,
    /// The container.
    pub container: Container,
    /// The tracks with pictures.
    pub video: Vec<VideoTrack>,
    /// The tracks with sound.
    pub audio: Vec<AudioTrack>,
    /// The tracks with subtitles.
    pub subtitles: Vec<SubtitleTrack>,
    /// The subtitles beside it.
    pub sidecars: Vec<Sidecar>,
    /// The chapters.
    pub chapters: Vec<Chapter>,
    /// The files in it.
    pub attachments: Vec<Attachment>,
    /// What it says of itself.
    pub tags: Vec<Tag>,
    /// The picture on the outside.
    pub cover: Option<Cover>,
    /// Where it was filmed.
    pub place: Option<Place>,
    /// How many bits each pixel has.
    pub bpp: Option<f64>,
    /// "4K UHD".
    pub resolution: Option<String>,
    /// "Hi-Res Lossless".
    pub audio_tier: Option<String>,
    /// What there is to say about it.
    pub notes: Vec<Note>,
}

/// How much is to be found out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wanted {
    /// Only what its beginning says, for a column.
    pub is_quick: bool,
    /// Its picture, too.
    pub has_cover: bool,
    /// The subtitles beside it, too.
    pub has_sidecars: bool,
}
