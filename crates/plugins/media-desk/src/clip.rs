//! What is in a video or in a sound file, as ffprobe tells it.

use crate::ffmpeg::{Command, Tell, make, owned};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::programs::program;
use glint_plugin::{js, say};
use serde_json::Value as Json;
use std::cell::Cell;
use std::rc::Rc;

/// What is written about something, by names, in the order in which the file has them.
pub type Tags = Vec<(String, String)>;

/// A video or a sound file.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// The file.
    pub file: Item,
    /// What ffmpeg calls its type.
    pub format: String,
    /// How long it is, in seconds. It is 0 when there is nothing in it, or nothing that says when it is to be seen.
    pub seconds: f64,
    /// What its clock says when it begins. All other moments here are counted from 0 on.
    pub start: f64,
    /// All that is in it, in its order.
    pub streams: Vec<Stream>,
    /// Its chapters.
    pub chapters: Vec<Chapter>,
    /// What is written about all of it.
    pub tags: Tags,
    /// Where ffmpeg finds these tags: "g" for the file, or "s:0" in an Ogg, where they belong to its first stream.
    pub tags_at: &'static str,
}

/// Something that is in a file: its picture, a sound, or what goes with them.
#[derive(Debug, Clone, PartialEq)]
pub enum Stream {
    /// The moving picture.
    Video(Video),
    /// A sound.
    Sound(Sound),
    /// All else.
    Other(Kind, Basics),
}

/// What a stream is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A moving picture.
    Video,
    /// A sound.
    Audio,
    /// Subtitles.
    Subtitle,
    /// The cover of a song. It is no moving picture.
    Cover,
    /// A file in it, such as a font for the subtitles.
    Attachment,
    /// What is only for programs.
    Data,
}

/// What there is to say of any stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Basics {
    /// Its number in the file.
    pub index: u64,
    /// What ffmpeg calls the way in which it is written.
    pub codec: String,
    /// All that has to be the same in streams that are to follow one another without being encoded anew.
    pub setting: String,
    /// How many bits each second of it has.
    pub bits_per_second: Option<f64>,
    /// How long it is, in seconds, if the file says so. A sound can end before the picture does.
    pub seconds: Option<f64>,
    /// What is written about it.
    pub tags: Tags,
}

/// A way to write light that is brighter than on usual screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hdr {
    /// As on discs and with most streaming.
    Hdr10,
    /// As television and phones have it.
    Hlg,
}

impl Hdr {
    /// What people call it.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Hdr10 => "HDR10",
            Self::Hlg => "HLG",
        }
    }
}

/// A moving picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Video {
    /// What every stream has.
    pub of: Basics,
    /// How wide it is seen: a phone writes its videos lying on their side, and by how much they are to be turned.
    pub width: f64,
    /// And how high.
    pub height: f64,
    /// How many pictures there are in a second. It is 0 when nobody knows.
    pub frames_per_second: f64,
    /// How many bits each color has.
    pub bits: u32,
    /// How its light is written, if that is for an HDR screen.
    pub hdr: Option<Hdr>,
    /// Whether its lines are of two moments in turn.
    pub is_interlaced: bool,
    /// Whether one can tell when each picture is to be seen. If not, it can't be copied into another type of file.
    pub is_timed: bool,
}

/// A sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// What every stream has.
    pub of: Basics,
    /// For how many speakers it is.
    pub channels: f64,
    /// Where these stand, in ffmpeg's words: "5.1(side)".
    pub layout: String,
    /// How many samples there are in a second.
    pub samples_per_second: f64,
    /// How many bits each sample has. It is 0 for codecs that don't count that way.
    pub bits: f64,
}

/// A chapter.
#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    /// When it begins, in seconds.
    pub start: f64,
    /// And when it ends.
    pub end: f64,
    /// What it is called.
    pub title: Option<String>,
}

/// The value of the tag that is called `name`.
#[must_use]
pub fn tag<'a>(tags: &'a Tags, name: &str) -> Option<&'a str> {
    let found = tags.iter().find(|(known, _)| known == name);
    found.map(|(_, value)| &**value)
}

impl Stream {
    /// What every stream has.
    #[must_use]
    pub const fn of(&self) -> &Basics {
        match self {
            Self::Video(Video { of, .. }) | Self::Sound(Sound { of, .. }) | Self::Other(_, of) => of,
        }
    }

    /// What it is.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Video(_) => Kind::Video,
            Self::Sound(_) => Kind::Audio,
            Self::Other(kind, _) => *kind,
        }
    }
}

impl Clip {
    /// Its moving picture, if it has one.
    #[must_use]
    pub fn video(&self) -> Option<&Video> {
        self.streams.iter().find_map(|stream| match stream {
            Stream::Video(video) => Some(video),
            _ => None,
        })
    }

    /// Its sounds.
    pub fn sounds(&self) -> impl Iterator<Item = &Sound> {
        self.streams.iter().filter_map(|stream| match stream {
            Stream::Sound(sound) => Some(sound),
            _ => None,
        })
    }

    /// Whether it has a stream of this `kind`.
    #[must_use]
    pub fn has(&self, kind: Kind) -> bool {
        self.streams.iter().any(|stream| stream.kind() == kind)
    }

    /// How wide a tile with a picture of it is for its height. Upright ones would make the rows too high.
    #[must_use]
    pub fn ratio(&self) -> Option<f64> {
        let ratio = self.video().map(|video| js::larger(1.0, video.width / video.height));
        ratio.filter(|ratio| ratio.is_finite())
    }
}

const PROBE: [&str; 9] = [
    "-v",
    "warning",
    "-print_format",
    "json",
    "-show_data_hash",
    "md5",
    "-show_format",
    "-show_streams",
    "-show_chapters",
];

/// What ffprobe says when a file doesn't say how long it is. It goes by the first moment then, which can be far off.
const GUESSED: &str = "Estimating duration from bitrate";

/// Looks into a `file`.
///
/// # Errors
///
/// When it is broken, or there is neither a video nor a sound in it.
pub async fn clip_of(file: &Item) -> Done<Clip> {
    let args = owned(&PROBE).into_iter().chain([file.path.clone()]);
    let said = program("ffprobe", args).run().await?;
    let told: Json = serde_json::from_str(&said.text)
        .map_err(|why| Fault::broken(format!("ffprobe says what is no JSON of {}: {why}", file.name)))?;
    let format = told.get("format").unwrap_or(&Json::Null);
    let name = text_in(format, "format_name");
    let streams: Vec<Stream> = list_in(&told, "streams")
        .iter()
        .map(|stream| stream_of(stream, name))
        .collect();
    let is_any = streams
        .iter()
        .any(|stream| matches!(stream.kind(), Kind::Video | Kind::Audio));
    if !is_any {
        return Err(Fault::said(say!("There is no video and no sound in it")));
    }
    let start = some(number_in(format, "start_time"))
        .filter(|start| start.abs() < 1e9)
        .unwrap_or(0.0);
    let is_told = !said.errors.contains(GUESSED);
    let seconds = match seconds_in(number_in(format, "duration")).filter(|_| is_told) {
        Some(seconds) => seconds,
        None => measured(file).await?,
    };
    let (tags, tags_at) = match streams.first() {
        Some(first) if name == "ogg" => (first.of().tags.clone(), "s:0"),
        _ => (tags_in(format), "g"),
    };
    let chapters = list_in(&told, "chapters").iter().map(|chapter| Chapter {
        start: number_in(chapter, "start_time") - start,
        end: number_in(chapter, "end_time") - start,
        title: tag(&tags_in(chapter), "title").map(str::to_owned),
    });
    let is_somewhere = |chapter: &Chapter| [chapter.start, chapter.end].iter().all(|second| second.abs() < 1e9);
    Ok(Clip {
        file: file.clone(),
        format: name.to_owned(),
        seconds,
        start,
        chapters: chapters.filter(is_somewhere).collect(),
        streams,
        tags,
        tags_at,
    })
}

/// How long a file is that doesn't say it itself, as when a browser has recorded it. All of it has to be read for that.
async fn measured(file: &Item) -> Done<f64> {
    let length = Rc::new(Cell::new(0.0));
    let mut args = owned(&["-i", &file.path, "-map", "0:v?", "-map", "0:a?"]);
    args.extend(owned(&["-c", "copy", "-f", "null"]));
    let heard = Rc::clone(&length);
    let tell: Tell = Rc::new(move |seconds, _| {
        heard.set(seconds);
        Box::pin(async { Ok(()) })
    });
    make("-", Command::of(args), &tell).await?;
    Ok(seconds_in(length.get()).unwrap_or(0.0))
}

/// The list that is called `key`.
fn list_in<'a>(told: &'a Json, key: &str) -> &'a [Json] {
    told.get(key)
        .and_then(Json::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// The text that is called `key`, or an empty one.
fn text_in<'a>(told: &'a Json, key: &str) -> &'a str {
    told.get(key).and_then(Json::as_str).unwrap_or_default()
}

/// The number that is called `key`. ffprobe writes some as numbers and some as texts. Without one, it is none.
fn number_in(told: &Json, key: &str) -> f64 {
    match told.get(key) {
        Some(Json::String(text)) => js::number(text),
        Some(Json::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// A number that says something: one that is there, and isn't 0.
fn some(number: f64) -> Option<f64> {
    (number.is_finite() && number != 0.0).then_some(number)
}

/// So many seconds, if anything can be so long or so short.
fn seconds_in(number: f64) -> Option<f64> {
    (1e-6..1e9).contains(&number).then_some(number)
}

fn tags_in(told: &Json) -> Tags {
    let tags = told.get("tags").and_then(Json::as_object);
    let tags = tags.into_iter().flatten();
    tags.filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
        .collect()
}

fn stream_of(told: &Json, format: &str) -> Stream {
    let (codec, in_file) = (text_in(told, "codec_name"), text_in(told, "codec_tag_string"));
    let tags = tags_in(told);
    let bits_per_second = match told.get("bit_rate") {
        Some(_) => number_in(told, "bit_rate"),
        None => tag(&tags, "BPS").map_or(f64::NAN, js::number),
    };
    let seconds = seconds_in(number_in(told, "duration")).or_else(|| seconds_of(tag(&tags, "DURATION")?));
    let mut of = Basics {
        index: told.get("index").and_then(Json::as_u64).unwrap_or(0),
        codec: codec.to_owned(),
        setting: setting_of(told),
        bits_per_second: some(bits_per_second),
        seconds,
        tags,
    };
    match text_in(told, "codec_type") {
        "video" => {
            let disposition = told.get("disposition").unwrap_or(&Json::Null);
            if some(number_in(disposition, "attached_pic")).is_some() {
                Stream::Other(Kind::Cover, of)
            } else {
                Stream::Video(video_of(told, of, format))
            }
        }
        "audio" => Stream::Sound(sound_of(told, of)),
        "subtitle" => Stream::Other(Kind::Subtitle, of),
        "attachment" => Stream::Other(Kind::Attachment, of),
        _ => {
            // What cameras write besides, ffmpeg only knows by the four letters that stand before it in the file.
            if codec == "bin_data" || codec.is_empty() {
                in_file.clone_into(&mut of.codec);
            }
            Stream::Other(Kind::Data, of)
        }
    }
}

/// The seconds that "00:01:02.500000000" stands for, as an MKV writes it.
fn seconds_of(clock: &str) -> Option<f64> {
    seconds_in(clock.split(':').fold(0.0, |all, part| all * 60.0 + js::number(part)))
}

fn setting_of(told: &Json) -> String {
    let is_of = [
        "index",
        "codec_name",
        "extradata_hash",
        "time_base",
        "width",
        "height",
        "pix_fmt",
        "sample_rate",
        "channels",
    ];
    let settings = is_of.map(|key| told.get(key).map(Json::to_string).unwrap_or_default());
    format!("{} {}", settings.join(" "), turn_of(told))
}

/// By how many degrees a picture is to be turned.
fn turn_of(told: &Json) -> f64 {
    let sides = list_in(told, "side_data_list").iter();
    let turn = sides
        .map(|side| number_in(side, "rotation"))
        .find(|turn| !turn.is_nan());
    turn.unwrap_or(0.0)
}

fn video_of(told: &Json, of: Basics, format: &str) -> Video {
    // The first is far too high for an AVI with empty pictures in it, and the second for one that changes its pace.
    let rates = ["avg_frame_rate", "r_frame_rate"].map(|key| part_of(text_in(told, key), '/'));
    let slowest = rates.into_iter().filter(|rate| *rate > 0.0).reduce(f64::min);
    let side = |key| {
        some(number_in(told, key))
            .filter(|side| (1.0..1e6).contains(side))
            .unwrap_or(0.0)
    };
    // Pixels are wider than high on DVDs and with some cameras.
    let shape = some(part_of(text_in(told, "sample_aspect_ratio"), ':')).unwrap_or(1.0);
    let (wide, high) = (js::round(side("width") * shape), side("height"));
    let is_lying = turn_of(told) % 180.0 != 0.0;
    Video {
        width: if is_lying { high } else { wide },
        height: if is_lying { wide } else { high },
        frames_per_second: slowest.unwrap_or(0.0),
        bits: bits_in(text_in(told, "pix_fmt")),
        hdr: match text_in(told, "color_transfer") {
            "smpte2084" => Some(Hdr::Hdr10),
            "arib-std-b67" => Some(Hdr::Hlg),
            _ => None,
        },
        is_interlaced: matches!(text_in(told, "field_order"), "tt" | "bb" | "tb" | "bt"),
        // An AVI only has the order in which they are read. That isn't the one in which they are seen.
        is_timed: format != "avi" || of.codec != "h264",
        of,
    }
}

fn sound_of(told: &Json, of: Basics) -> Sound {
    let number = |key| some(number_in(told, key));
    Sound {
        of,
        channels: number("channels").unwrap_or(0.0),
        layout: text_in(told, "channel_layout").to_owned(),
        samples_per_second: number("sample_rate").unwrap_or(0.0),
        bits: number("bits_per_raw_sample")
            .or_else(|| number("bits_per_sample"))
            .unwrap_or(0.0),
    }
}

/// How many bits a color has in pixels with such a name: 10 in "yuv420p10le" and in "p010le", and 8 in "yuv420p".
fn bits_in(pixels: &str) -> u32 {
    let name = pixels.strip_suffix("le").or_else(|| pixels.strip_suffix("be"));
    let digits = name.and_then(|name| name.rsplit_once('p')).map(|(_, digits)| digits);
    let digits = digits.map(|digits| digits.strip_prefix('0').unwrap_or(digits));
    let bits = digits.and_then(|digits| digits.parse().ok());
    bits.filter(|bits| (9..20).contains(bits)).unwrap_or(8)
}

/// The number that "30000/1001" or "4:3" is. It is 0 for "0/0", which stands for nothing.
fn part_of(text: &str, sign: char) -> f64 {
    let (over, under) = text.split_once(sign).unwrap_or((text, ""));
    some(js::number(over) / js::number(under)).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_with_more_bits_say_so_in_their_name() {
        for (pixels, bits) in [
            ("yuv420p", 8),
            ("yuv420p10le", 10),
            ("p010le", 10),
            ("yuv444p12be", 12),
            ("yuv420p9le", 9),
            ("yuv444p16le", 16),
            ("nv12", 8),
            ("rgb24", 8),
            ("", 8),
        ] {
            assert_eq!(bits_in(pixels), bits, "{pixels}");
        }
    }

    #[test]
    fn nothing_over_nothing_is_no_part() {
        for (text, sign, part) in [
            ("25/1", '/', 25.0),
            ("64:45", ':', 64.0 / 45.0),
            ("0/0", '/', 0.0),
            ("30/0", '/', 0.0),
            ("", '/', 0.0),
            ("N/A", '/', 0.0),
        ] {
            assert_eq!(part_of(text, sign).to_bits(), f64::to_bits(part), "{text}");
        }
        assert_eq!(seconds_of("00:01:02.500000000"), Some(62.5));
        assert_eq!(seconds_of("N/A"), None);
    }
}
