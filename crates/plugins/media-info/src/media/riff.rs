//! AVI, WAV and RF64, and AIFF with AIFF-C: one part after another, each with a name and a length.

use super::codecs::{aspect_of, layout_of};
use super::reader::{Slice, Source, ascii, latin1, utf8};
use super::types::{AudioTrack, BitrateMode, Chapter, Container, Flags, Format, Scope, SubtitleTrack, Tag, VideoTrack};
use super::{Parsed, unless_empty, unless_zero};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;

/// What the numbers of sounds in Windows stand for, and whether they lose nothing.
const SOUNDS: [(u16, &str, bool); 16] = [
    (0x0001, "PCM", true),
    (0x0002, "ADPCM", false),
    (0x0003, "PCM (IEEE Float)", true),
    (0x0006, "G.711 A-law", false),
    (0x0007, "G.711 μ-law", false),
    (0x0011, "IMA ADPCM", false),
    (0x0050, "MPEG Audio", false),
    (0x0055, "MP3", false),
    (0x00ff, "AAC", false),
    (0x0160, "WMA v1", false),
    (0x0161, "WMA v2", false),
    (0x0162, "WMA Pro", false),
    (0x0163, "WMA Lossless", true),
    (0x2000, "AC-3", false),
    (0x2001, "DTS", false),
    (0xf1ac, "FLAC", true),
];

const PICTURES: [(&str, &str); 18] = [
    ("H264", "H.264 / AVC"),
    ("X264", "H.264 / AVC"),
    ("AVC1", "H.264 / AVC"),
    ("HEVC", "H.265 / HEVC"),
    ("H265", "H.265 / HEVC"),
    ("XVID", "Xvid (MPEG-4)"),
    ("DIVX", "DivX (MPEG-4)"),
    ("DX50", "DivX 5 (MPEG-4)"),
    ("MP4V", "MPEG-4 Visual"),
    ("MJPG", "Motion JPEG"),
    ("FFV1", "FFV1"),
    ("HFYU", "HuffYUV"),
    ("LAGS", "Lagarith"),
    ("VP80", "VP8"),
    ("VP90", "VP9"),
    ("WMV3", "WMV9"),
    ("WVC1", "VC-1"),
    ("MPG2", "MPEG-2"),
];

const TAGS: [(&[u8; 4], &str); 11] = [
    (b"INAM", "Title"),
    (b"IART", "Artist"),
    (b"IPRD", "Album"),
    (b"ICRD", "Date"),
    (b"IGNR", "Genre"),
    (b"ICMT", "Comment"),
    (b"ISFT", "Encoder"),
    (b"ICOP", "Copyright"),
    (b"IENG", "Engineer"),
    (b"ITRK", "Track"),
    (b"ISRC", "Source"),
];

pub(super) fn tag(key: impl Into<String>, value: String) -> Tag {
    Tag {
        scope: Scope::General,
        key: key.into(),
        value,
    }
}

fn name_of(name: [u8; 4]) -> String {
    name.iter().copied().map(char::from).collect()
}

/// A part, by its name.
struct Part<'a> {
    name: [u8; 4],
    data: &'a [u8],
}

/// The parts in some bytes.
fn parts(bytes: &[u8]) -> Vec<Part<'_>> {
    let (mut all, mut slice) = (Vec::new(), Slice::new(bytes, 0));
    while slice.has(8) {
        let name = slice.name();
        let size = slice.u32le() as usize;
        all.push(Part {
            name,
            data: slice.slice(size),
        });
        // Each begins at an even place.
        slice.skip(size & 1);
    }
    all
}

/// The name and the length of the part at `at` in the file, and what there is to read of its first bytes.
struct Head {
    name: [u8; 4],
    size: f64,
    /// The same, and even.
    padded: f64,
    kind: [u8; 4],
}

async fn head_at(source: &mut Source, at: f64, is_large_first: bool) -> Done<Option<Head>> {
    if at + 8.0 > source.size {
        return Ok(None);
    }
    let bytes = source.read(at, 12.0).await?;
    let mut slice = Slice::new(&bytes, 4);
    if bytes.len() < 8 {
        return Ok(None);
    }
    let size = if is_large_first { slice.u32be() } else { slice.u32le() };
    let four = |at: usize| {
        bytes
            .get(at..)
            .and_then(<[u8]>::first_chunk)
            .copied()
            .unwrap_or_default()
    };
    Ok(Some(Head {
        name: four(0),
        size: size.into(),
        padded: nearest_f64(u64::from(size) + u64::from(size & 1)),
        kind: four(8),
    }))
}

/// How many bits the whole file has in a second.
fn take_bitrate(container: &mut Container, source: &Source) {
    if let Some(duration) = container.duration.filter(|duration| *duration > 0.0) {
        container.bitrate = Some(js::round(source.size * 8.0 / duration));
    }
}

/// Reads AVI, WAV or RF64.
pub async fn parse(source: &mut Source) -> Done<Parsed> {
    let head = source.read(0.0, 16.0).await?;
    let text = |from: usize| ascii(head.get(from..from + 4).unwrap_or_default());
    match text(8).as_str() {
        "AVI " => avi(source).await,
        "WAVE" => wav(source, text(0) == "RF64").await,
        _ => Ok(Parsed::default()),
    }
}

/// How many pictures a film has, and how long each stays.
#[derive(Default)]
struct Film {
    frames: f64,
    own_frames: f64,
    step: f64,
}

async fn avi(source: &mut Source) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Avi;
    let (mut film, mut at) = (Film::default(), 12.0);
    for _ in 0..64 {
        let Some(head) = head_at(source, at, false).await? else {
            break;
        };
        if head.name == *b"LIST" {
            match &head.kind {
                b"hdrl" => {
                    let bytes = source.read(at + 12.0, (head.size - 4.0).min(2_097_152.0)).await?;
                    film = avi_header(&bytes, &mut parsed);
                }
                b"INFO" => {
                    let bytes = source.read(at + 12.0, (head.size - 4.0).min(131_072.0)).await?;
                    take_tags(&bytes, &mut parsed.tags);
                }
                _ => {}
            }
        }
        if head.padded == 0.0 && head.name == [0; 4] {
            break;
        }
        at += 8.0 + head.padded;
    }
    let frames = unless_zero(film.own_frames).unwrap_or(film.frames);
    let Parsed {
        container, video, tags, ..
    } = &mut parsed;
    let first = video.first_mut();
    if let Some(video) = first
        && frames > 0.0
    {
        video.frame_count = video.frame_count.or(Some(frames));
        container.duration = video.fps.map(|fps| frames / fps);
    }
    if container.duration.is_none() && film.step > 0.0 && frames > 0.0 {
        container.duration = Some(frames * film.step / 1_000_000.0);
    }
    take_bitrate(container, source);
    for tag in tags {
        match tag.key.as_str() {
            "Encoder" if container.writing_app.is_none() => container.writing_app = Some(tag.value.clone()),
            "Title" if container.title.is_none() => container.title = Some(tag.value.clone()),
            _ => {}
        }
    }
    Ok(parsed)
}

fn avi_header(bytes: &[u8], parsed: &mut Parsed) -> Film {
    let mut film = Film::default();
    for part in parts(bytes) {
        if part.name == *b"avih" && part.data.len() >= 40 {
            let mut slice = Slice::new(part.data, 0);
            film.step = slice.u32le().into();
            slice.skip(12);
            film.frames = slice.u32le().into();
        } else if part.name == *b"LIST" {
            match part.data.split_first_chunk() {
                Some((b"strl", own)) => avi_track(own, parsed),
                Some((b"odml", own)) if own.len() >= 12 && own.starts_with(b"dmlh") => {
                    film.own_frames = Slice::new(own, 8).u32le().into();
                }
                _ => {}
            }
        }
    }
    film
}

fn avi_track(bytes: &[u8], parsed: &mut Parsed) {
    let (mut kind, mut handler) = ([0; 4], [0; 4]);
    let (mut scale, mut rate, mut length) = (0.0, 0.0, 0.0);
    let (mut format, mut name) = (None, None);
    for part in parts(bytes) {
        match &part.name {
            b"strh" if part.data.len() >= 48 => {
                let mut slice = Slice::new(part.data, 0);
                (kind, handler) = (slice.name(), slice.name());
                slice.skip(12);
                (scale, rate) = (slice.u32le().into(), slice.u32le().into());
                slice.skip(4);
                length = slice.u32le().into();
            }
            b"strf" => format = Some(part.data),
            b"strn" => name = Some(latin1(part.data)),
            _ => {}
        }
    }
    let title = name.and_then(unless_empty);
    match (&kind, format) {
        (b"vids", Some(format)) if format.len() >= 40 => {
            let fps = (scale > 0.0 && rate > 0.0).then_some(rate / scale);
            let mut slice = Slice::new(format, 4);
            let (width, height) = (f64::from(slice.u32le()), f64::from(slice.u32le()));
            slice.skip(2);
            let depth = slice.u16le();
            let plain = |name: &str| trimmed(&name.to_uppercase()).to_owned();
            let sign = unless_empty(plain(&slice.fourcc())).or_else(|| unless_empty(plain(&name_of(handler))));
            let codec = sign.as_deref().unwrap_or("Video");
            let known = PICTURES.iter().find(|(own, _)| *own == codec);
            parsed.video.push(VideoTrack {
                index: parsed.video.len() + 1,
                codec: known.map_or(codec, |(_, name)| *name).to_owned(),
                codec_id: sign.clone(),
                width,
                height,
                display_width: Some(width),
                display_height: Some(height),
                dar: aspect_of(width, height),
                fps: fps.filter(|fps| *fps > 0.5 && *fps < 1_000.0),
                frame_count: unless_zero(length),
                bit_depth: matches!(depth, 24 | 32).then_some(8.0),
                duration: fps.filter(|_| length > 0.0).map(|fps| length / fps),
                title,
                flags: Flags {
                    is_default: Some(parsed.video.is_empty()),
                    ..Flags::default()
                },
                ..VideoTrack::default()
            });
        }
        (b"auds", Some(format)) if format.len() >= 16 => {
            let index = parsed.audio.len() + 1;
            parsed.audio.push(wave(format, index, title));
        }
        (b"txts", _) => parsed.subtitles.push(SubtitleTrack {
            index: parsed.subtitles.len() + 1,
            format: "AVI Subtitle".into(),
            codec_id: (kind != [0; 4]).then(|| name_of(handler)),
            title,
            ..SubtitleTrack::default()
        }),
        _ => {}
    }
}

/// A sound as Windows describes one, in AVI, WAV and WMA.
#[must_use]
pub fn wave(bytes: &[u8], index: usize, title: Option<String>) -> AudioTrack {
    let mut slice = Slice::new(bytes, 0);
    let (mut kind, channels) = (slice.u16le(), slice.u16le());
    let (sample_rate, speed) = (f64::from(slice.u32le()), f64::from(slice.u32le()));
    slice.skip(2);
    let (mut depth, mut speakers) = (slice.u16le(), 0);
    // There is more behind it.
    if kind == 0xfffe && bytes.len() >= 40 {
        slice.skip(2);
        depth = Some(slice.u16le()).filter(|depth| *depth > 0).unwrap_or(depth);
        speakers = slice.u32le();
        kind = slice.u16le();
    }
    let known = SOUNDS.iter().find(|(own, ..)| *own == kind);
    let named = match channels {
        6 => Some("5.1"),
        7 => Some("6.1"),
        8 => Some("7.1"),
        _ => None,
    };
    let channels = f64::from(channels);
    let layout = named.filter(|_| speakers & 8 != 0).map(str::to_owned);
    AudioTrack {
        index,
        codec: known.map_or_else(|| format!("Format 0x{kind:X}"), |(_, name, _)| (*name).to_owned()),
        codec_id: Some(format!("0x{kind:04X}")),
        channels: unless_zero(channels),
        layout: layout.or_else(|| layout_of(Some(channels))),
        sample_rate: unless_zero(sample_rate),
        bit_depth: unless_zero(depth.into()),
        bitrate: unless_zero(speed * 8.0),
        bitrate_mode: known.and_then(|(.., is_lossless)| is_lossless.then_some(BitrateMode::Lossless)),
        title,
        flags: Flags {
            is_default: Some(index == 1),
            ..Flags::default()
        },
        ..AudioTrack::default()
    }
}

async fn wav(source: &mut Source, is_rf64: bool) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Wav;
    parsed.container.profile = Some(if is_rf64 { "RF64" } else { "RIFF WAVE" }.into());
    let (mut sound, mut long_sound, mut at) = (0.0, 0.0, 12.0);
    for _ in 0..128 {
        let Some(head) = head_at(source, at, false).await? else {
            break;
        };
        let (size, data) = (head.size, at + 8.0);
        match &head.name {
            b"ds64" if size >= 28.0 => {
                let bytes = source.read(data, 28.0).await?;
                long_sound = Slice::new(&bytes, 8).u64le();
            }
            b"fmt " if size >= 16.0 => {
                let bytes = source.read(data, size.min(256.0)).await?;
                parsed.audio.push(wave(&bytes, 1, None));
            }
            b"data" => {
                let is_long = is_rf64 && size >= f64::from(u32::MAX) && long_sound > 0.0;
                sound = if is_long { long_sound } else { size };
                at += 8.0 + sound + sound % 2.0;
                continue;
            }
            b"LIST" if size >= 4.0 => {
                let bytes = source.read(data, size.min(131_072.0)).await?;
                if let Some(own) = bytes.strip_prefix(b"INFO") {
                    take_tags(own, &mut parsed.tags);
                }
            }
            b"bext" if size >= 346.0 => {
                parsed.container.profile = Some("Broadcast Wave (BWF)".into());
                let bytes = source.read(data, size.min(602.0)).await?;
                broadcast(&bytes, &mut parsed.tags);
            }
            b"cue " if size >= 4.0 => {
                let bytes = source.read(data, size.min(65_536.0)).await?;
                let rate = parsed.audio.first().and_then(|audio| audio.sample_rate);
                cues(&bytes, rate, &mut parsed.chapters);
            }
            _ => {}
        }
        if head.padded <= 0.0 {
            break;
        }
        at += 8.0 + head.padded;
    }
    if let Some(audio) = parsed.audio.first_mut() {
        if sound > 0.0
            && let Some(bitrate) = audio.bitrate
        {
            audio.duration = Some(sound * 8.0 / bitrate);
            parsed.container.duration = audio.duration;
        }
        if let (Some(rate), Some(channels), Some(depth), None) =
            (audio.sample_rate, audio.channels, audio.bit_depth, audio.bitrate)
        {
            audio.bitrate = Some(rate * channels * depth);
        }
    }
    take_bitrate(&mut parsed.container, source);
    Ok(parsed)
}

fn take_tags(bytes: &[u8], tags: &mut Vec<Tag>) {
    for part in parts(bytes) {
        let known = TAGS.iter().find(|(own, _)| **own == part.name);
        if let Some(value) = unless_empty(utf8(part.data)) {
            tags.push(tag(
                known.map_or_else(|| name_of(part.name), |(_, name)| (*name).to_owned()),
                value,
            ));
        }
    }
}

/// What a radio station notes.
fn broadcast(bytes: &[u8], tags: &mut Vec<Tag>) {
    let text = |from: usize, to: usize| {
        let own = bytes.get(from..to.min(bytes.len())).unwrap_or_default();
        unless_empty(latin1(own))
    };
    let named = [
        ("BWF Description", text(0, 256)),
        ("BWF Originator", text(256, 288)),
        ("BWF Reference", text(288, 320)),
        (
            "BWF Date",
            match (text(320, 330), text(330, 338)) {
                (Some(date), Some(time)) => Some(format!("{date} {time}")),
                (date, _) => date,
            },
        ),
    ];
    tags.extend(named.into_iter().filter_map(|(key, value)| Some(tag(key, value?))));
}

fn cues(bytes: &[u8], rate: Option<f64>, chapters: &mut Vec<Chapter>) {
    let Some(rate) = rate.filter(|rate| *rate > 0.0 && bytes.len() >= 4) else {
        return;
    };
    let mut slice = Slice::new(bytes, 0);
    for index in 1..=slice.u32le().min(200) as usize {
        if !slice.has(24) {
            break;
        }
        let number = slice.u32le();
        slice.skip(16);
        chapters.push(Chapter {
            index,
            start: f64::from(slice.u32le()) / rate,
            title: Some(format!("Cue {number}")),
            ..Chapter::default()
        });
    }
}

/// Reads AIFF or AIFF-C.
pub async fn aiff(source: &mut Source) -> Done<Parsed> {
    let head = source.read(0.0, 16.0).await?;
    let is_packed = head.get(8..12) == Some(b"AIFC");
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Aiff;
    parsed.container.profile = Some(if is_packed { "AIFF-C" } else { "AIFF" }.into());
    let mut at = 12.0;
    for _ in 0..64 {
        let Some(head) = head_at(source, at, true).await? else {
            break;
        };
        let key = match &head.name {
            b"NAME" => "Title",
            b"AUTH" => "Artist",
            b"(c) " => "Copyright",
            b"ANNO" => "Comment",
            _ => "",
        };
        if head.name == *b"COMM" && head.size >= 18.0 {
            let bytes = source.read(at + 8.0, head.size.min(256.0)).await?;
            let audio = aiff_sound(&bytes, is_packed);
            parsed.container.duration = audio.duration;
            parsed.audio.push(audio);
        } else if !key.is_empty() {
            let bytes = source.read(at + 8.0, head.size.min(4_096.0)).await?;
            parsed
                .tags
                .extend(unless_empty(latin1(&bytes)).map(|text| tag(key, text)));
        }
        if head.padded <= 0.0 && head.name != *b"SSND" {
            break;
        }
        at += 8.0 + head.padded;
    }
    take_bitrate(&mut parsed.container, source);
    Ok(parsed)
}

fn aiff_sound(bytes: &[u8], is_packed: bool) -> AudioTrack {
    let mut slice = Slice::new(bytes, 0);
    let (channels, frames) = (f64::from(slice.u16be()), f64::from(slice.u32be()));
    let (depth, rate) = (f64::from(slice.u16be()), js::round(slice.f80be()));
    let sign = if is_packed && slice.has(4) {
        slice.fourcc()
    } else {
        "NONE".into()
    };
    let codec = match sign.as_str() {
        "NONE" => "PCM (Big-Endian)",
        "sowt" => "PCM (Little-Endian)",
        "fl32" => "PCM (32-bit Float)",
        "fl64" => "PCM (64-bit Float)",
        "ulaw" => "G.711 μ-law",
        "alaw" => "G.711 A-law",
        sign => sign,
    };
    let is_known = rate > 0.0 && channels > 0.0 && depth > 0.0;
    AudioTrack {
        index: 1,
        codec: codec.to_owned(),
        channels: unless_zero(channels),
        layout: layout_of(unless_zero(channels)),
        sample_rate: unless_zero(rate),
        bit_depth: unless_zero(depth),
        bitrate: is_known.then_some(rate * channels * depth),
        bitrate_mode: codec.starts_with("PCM").then_some(BitrateMode::Lossless),
        duration: (rate > 0.0 && frames > 0.0).then_some(frames / rate),
        sample_count: unless_zero(frames),
        codec_id: Some(sign),
        flags: Flags {
            is_default: Some(true),
            ..Flags::default()
        },
        ..AudioTrack::default()
    }
}
