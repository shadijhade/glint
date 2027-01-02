//! The containers of Windows Media (ASF, WMV, WMA), of Flash (FLV), and of television and Blu-ray (MPEG-TS, M2TS).

use super::codecs::{self, aspect_of, layout_of};
use super::languages::normalized;
use super::reader::{Slice, Source, ascii, utf16};
use super::riff::{tag, wave};
use super::types::{AudioTrack, BitrateMode, Container, Flags, Format, SubtitleTrack, VideoTrack};
use super::{Parsed, unless_empty, unless_zero};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;

/// The first track of its kind plays.
fn playing(is_first: bool) -> Flags {
    Flags {
        is_default: Some(is_first),
        ..Flags::default()
    }
}

/// How many bits the whole file has in a second.
fn take_bitrate(container: &mut Container, source: &Source) {
    if let Some(duration) = container.duration.filter(|duration| *duration > 0.0) {
        container.bitrate = Some(js::round(source.size * 8.0 / duration));
    }
}

/// The name of something in ASF.
type Guid = [u8; 16];

/// What ASF begins with.
pub const ASF: Guid = 0x3026_b275_8e66_cf11_a6d9_00aa_0062_ce6c_u128.to_be_bytes();
const ASF_FILE: Guid = 0xa1dc_ab8c_47a9_cf11_8ee4_00c0_0c20_5365_u128.to_be_bytes();
const ASF_STREAM: Guid = 0x9107_dcb7_b7a9_cf11_8ee6_00c0_0c20_5365_u128.to_be_bytes();
const ASF_ABOUT: Guid = 0x3326_b275_8e66_cf11_a6d9_00aa_0062_ce6c_u128.to_be_bytes();
const ASF_MORE: Guid = 0x40a4_d0d2_07e3_d211_97f0_00a0_c95e_a850_u128.to_be_bytes();
const ASF_VIDEO: Guid = 0xc0ef_19bc_4d5b_cf11_a8fd_0080_5f5c_442b_u128.to_be_bytes();
const ASF_AUDIO: Guid = 0x409e_69f8_4d5b_cf11_a8fd_0080_5f5c_442b_u128.to_be_bytes();

/// Reads ASF.
pub async fn asf(source: &mut Source) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Asf;
    parsed.container.profile = Some("Windows Media".into());
    let top = source.read(0.0, 30.0).await?;
    if top.len() < 30 || !top.starts_with(&ASF) {
        return Ok(parsed);
    }
    let size = Slice::new(&top, 16).u64le();
    let bytes = source.read(0.0, size.min(2_097_152.0)).await?;
    let mut left = bytes.get(30..).unwrap_or_default();
    while let Some((guid, rest)) = left.split_first_chunk::<16>() {
        let size = saturating_usize(Slice::new(rest, 0).u64le());
        let Some(body) = left.get(24..size) else { break };
        match *guid {
            ASF_FILE if body.len() >= 80 => asf_file(body, &mut parsed.container),
            ASF_STREAM if body.len() >= 54 => asf_stream(body, &mut parsed),
            ASF_ABOUT if body.len() >= 10 => {
                let mut slice = Slice::new(body, 0);
                let lengths = [(); 5].map(|()| slice.u16le());
                let keys = ["Title", "Artist", "Copyright", "Description", "Rating"];
                for (key, length) in keys.into_iter().zip(lengths) {
                    let text = unless_empty(utf16(slice.slice(length.into()), true));
                    parsed.tags.extend(text.map(|text| tag(key, text)));
                }
            }
            ASF_MORE if body.len() >= 2 => {
                let mut slice = Slice::new(body, 0);
                for _ in 0..slice.u16le().min(128) {
                    if !slice.has(4) {
                        break;
                    }
                    let length = slice.u16le();
                    let key = utf16(slice.slice(length.into()), true);
                    let (kind, length) = (slice.u16le(), slice.u16le());
                    let value = slice.slice(length.into());
                    if kind == 0
                        && !key.is_empty()
                        && let Some(value) = unless_empty(utf16(value, true))
                    {
                        parsed.tags.push(tag(key.strip_prefix("WM/").unwrap_or(&key), value));
                    }
                }
            }
            _ => {}
        }
        left = left.get(size..).unwrap_or_default();
    }
    take_bitrate(&mut parsed.container, source);
    Ok(parsed)
}

fn asf_file(body: &[u8], container: &mut Container) {
    let mut slice = Slice::new(body, 40);
    let long = slice.u64le();
    slice.skip(8);
    // How long is read before anything is played.
    let before = slice.u64le();
    slice.skip(12);
    let bitrate = f64::from(slice.u32le());
    let duration = long / 10_000_000.0 - before / 1_000.0;
    container.duration = Some(duration).filter(|duration| *duration > 0.0).or(container.duration);
    container.bitrate = unless_zero(bitrate).or(container.bitrate);
}

fn asf_stream(body: &[u8], parsed: &mut Parsed) {
    const NAMES: [(&str, &str); 6] = [
        ("WMV1", "WMV7"),
        ("WMV2", "WMV8"),
        ("WMV3", "WMV9"),
        ("WVC1", "VC-1"),
        ("MP43", "MPEG-4 v3"),
        ("H264", "H.264 / AVC"),
    ];
    let length = Slice::new(body, 40).u32le() as usize;
    let data = body.get(54..).unwrap_or_default();
    let data = data.get(..length).unwrap_or(data);
    if body.starts_with(&ASF_VIDEO) && data.len() >= 51 {
        let mut slice = Slice::new(data, 0);
        let (width, height) = (f64::from(slice.u32le()), f64::from(slice.u32le()));
        slice.skip(19);
        let sign = unless_empty(trimmed(&slice.fourcc().to_uppercase()).to_owned());
        let codec = sign.as_deref().unwrap_or("Windows Media Video");
        let known = NAMES.iter().find(|(own, _)| *own == codec);
        parsed.video.push(VideoTrack {
            index: parsed.video.len() + 1,
            codec: known.map_or(codec, |(_, name)| *name).to_owned(),
            codec_id: sign.clone(),
            width,
            height,
            display_width: Some(width),
            display_height: Some(height),
            dar: aspect_of(width, height),
            flags: playing(parsed.video.is_empty()),
            ..VideoTrack::default()
        });
    } else if body.starts_with(&ASF_AUDIO) && data.len() >= 16 {
        parsed.audio.push(wave(data, parsed.audio.len() + 1, None));
    }
}

/// A value as Flash writes it.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(f64),
    Text(String),
    Object(Vec<(String, Self)>),
    /// Something that isn't asked for here.
    Other,
}

/// Reads the next value, which can have others in it.
fn value_in(slice: &mut Slice<'_>, depth: usize) -> Value {
    fn text(slice: &mut Slice<'_>) -> String {
        let length = slice.u16be();
        slice.utf8(length.into())
    }
    if !slice.has(1) || depth > 4 {
        return Value::Other;
    }
    match slice.u8() {
        0 => Value::Number(slice.f64be()),
        1 => {
            slice.skip(1);
            Value::Other
        }
        2 => Value::Text(text(slice)),
        kind @ (3 | 8) => {
            slice.skip(if kind == 8 { 4 } else { 0 });
            let mut pairs: Vec<(String, Value)> = Vec::new();
            for _ in 0..128 {
                if !slice.has(3) {
                    break;
                }
                let key = text(slice);
                if key.is_empty() && slice.bytes.get(slice.offset) == Some(&9) {
                    slice.skip(1);
                    break;
                }
                let value = value_in(slice, depth + 1);
                pairs.retain(|(own, _)| *own != key);
                pairs.push((key, value));
            }
            Value::Object(pairs)
        }
        10 => {
            for _ in 0..slice.u32be().min(128) {
                value_in(slice, depth + 1);
            }
            Value::Other
        }
        _ => Value::Other,
    }
}

/// What a film of Flash says of itself.
struct Meta(Vec<(String, Value)>);

impl Meta {
    fn read(bytes: &[u8]) -> Self {
        let mut slice = Slice::new(bytes, 0);
        if value_in(&mut slice, 0) != Value::Text("onMetaData".into()) {
            return Self(Vec::new());
        }
        match value_in(&mut slice, 0) {
            Value::Object(pairs) => Self(pairs),
            _ => Self(Vec::new()),
        }
    }

    fn get(&self, key: &str) -> Option<&Value> {
        self.0.iter().find(|(own, _)| own == key).map(|(_, value)| value)
    }

    fn number(&self, key: &str) -> Option<f64> {
        match self.get(key) {
            Some(Value::Number(number)) if number.is_finite() => Some(*number),
            _ => None,
        }
    }

    /// The number of a codec.
    fn code(&self, key: &str) -> Option<u8> {
        let number = self
            .number(key)
            .filter(|number| *number >= 0.0 && number.fract() == 0.0)?;
        u8::try_from(saturating_usize(number)).ok()
    }

    fn text(&self, key: &str) -> Option<String> {
        match self.get(key) {
            Some(Value::Text(text)) => Some(trimmed(text).to_owned()),
            _ => None,
        }
    }
}

const fn flash_video(code: u8) -> Option<&'static str> {
    Some(match code {
        2 => "Sorenson H.263",
        3 => "Screen Video",
        4 => "VP6",
        5 => "VP6 Alpha",
        7 => "H.264 / AVC",
        12 => "H.265 / HEVC",
        _ => return None,
    })
}

const fn flash_audio(code: u8) -> Option<&'static str> {
    Some(match code {
        0 => "PCM",
        1 => "ADPCM",
        2 => "MP3",
        3 => "PCM (Little-Endian)",
        6 => "Nellymoser",
        10 => "AAC",
        11 => "Speex",
        _ => return None,
    })
}

/// Reads FLV.
pub async fn flv(source: &mut Source) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Flv;
    parsed.container.profile = Some("Flash Video".into());
    let bytes = source.read(0.0, source.size.min(131_072.0)).await?;
    if bytes.len() < 13 || !bytes.starts_with(b"FLV") {
        return Ok(parsed);
    }
    let mut at = Slice::new(&bytes, 5).u32be() as usize + 4;
    let (mut meta, mut video, mut audio) = (Meta(Vec::new()), None, None);
    for _ in 0..20 {
        let Some(&[kind, one, two, three, ..]) = bytes.get(at..).and_then(<[u8]>::first_chunk::<11>) else {
            break;
        };
        let size = u32::from_be_bytes([0, one, two, three]) as usize;
        let rest = bytes.get(at + 11..).unwrap_or_default();
        let data = rest.get(..size).unwrap_or(rest);
        match kind {
            18 if meta.0.is_empty() => meta = Meta::read(data),
            9 if video.is_none() && data.len() >= 2 => video = Some(flv_video(data)),
            8 if audio.is_none() && data.len() >= 2 => audio = Some(flv_audio(data)),
            _ => {}
        }
        at += 11 + size + 4;
    }
    parsed.container.duration = meta.number("duration").filter(|duration| *duration > 0.0);
    let app = meta.text("encoder").or_else(|| meta.text("metadatacreator"));
    parsed.container.writing_app = app.and_then(unless_empty);
    let size = |key: &str| meta.number(key).and_then(unless_zero);
    let (wide, high) = (size("width"), size("height"));
    let known = video.or_else(|| {
        let codec = meta.code("videocodecid").and_then(flash_video);
        wide.zip(high).map(|_| VideoTrack {
            index: 1,
            codec: codec.unwrap_or("Video").to_owned(),
            flags: playing(true),
            ..VideoTrack::default()
        })
    });
    parsed.video.extend(known.map(|mut video| {
        if video.width == 0.0 {
            video.width = wide.map_or(0.0, js::round);
        }
        if video.height == 0.0 {
            video.height = high.map_or(0.0, js::round);
        }
        video.display_width = Some(video.width);
        video.display_height = Some(video.height);
        video.dar = aspect_of(video.width, video.height);
        video.fps = meta.number("framerate").or(video.fps);
        video.bitrate = meta
            .number("videodatarate")
            .filter(|rate| *rate > 0.0)
            .map(|rate| js::round(rate * 1_000.0));
        video.duration = parsed.container.duration;
        video
    }));
    let (speed, rate) = (size("audiodatarate"), meta.number("audiosamplerate"));
    let known = audio.or_else(|| {
        let codec = meta.code("audiocodecid").and_then(flash_audio);
        speed.or_else(|| rate.and_then(unless_zero)).map(|_| AudioTrack {
            index: 1,
            codec: codec.unwrap_or("Audio").to_owned(),
            flags: playing(true),
            ..AudioTrack::default()
        })
    });
    parsed.audio.extend(known.map(|mut audio| {
        audio.bitrate = speed
            .filter(|speed| *speed > 0.0)
            .map(|speed| js::round(speed * 1_000.0));
        audio.sample_rate = audio.sample_rate.or(rate);
        audio.duration = parsed.container.duration;
        audio
    }));
    take_bitrate(&mut parsed.container, source);
    Ok(parsed)
}

fn flv_video(data: &[u8]) -> VideoTrack {
    let code = data[0] & 0xf;
    let mut video = VideoTrack {
        index: 1,
        codec: flash_video(code).map_or_else(|| format!("Codec {code}"), str::to_owned),
        codec_id: Some(code.to_string()),
        flags: playing(true),
        ..VideoTrack::default()
    };
    if code == 7
        && data.len() > 5
        && data[1] == 0
        && let Some(config) = data.get(5..).and_then(codecs::avc)
    {
        video.profile = config.profile;
        video.level = config.level;
        video.bit_depth = config.bit_depth;
        video.chroma = config.chroma.map(str::to_owned);
        video.scan = config.scan;
        video.ref_frames = config.ref_frames;
        video.width = config.width.unwrap_or(0.0);
        video.height = config.height.unwrap_or(0.0);
        video.sar = config.sar;
        video.range = config.range;
        video.primaries = config.primaries;
        video.transfer = config.transfer;
        video.matrix = config.matrix;
        video.hdr = config.hdr.map(str::to_owned);
    }
    video
}

fn flv_audio(data: &[u8]) -> AudioTrack {
    let (head, code) = (data[0], data[0] >> 4);
    let channels = if head & 1 == 1 { 2.0 } else { 1.0 };
    let rates = [5_512.0, 11_025.0, 22_050.0, 44_100.0];
    let mut audio = AudioTrack {
        index: 1,
        codec: flash_audio(code).map_or_else(|| format!("Audio {code}"), str::to_owned),
        channels: Some(channels),
        layout: layout_of(Some(channels)),
        sample_rate: rates.get(usize::from((head >> 2) & 3)).copied(),
        bit_depth: matches!(code, 0 | 3).then_some(if head & 2 != 0 { 16.0 } else { 8.0 }),
        flags: playing(true),
        ..AudioTrack::default()
    };
    if code == 10
        && data[1] == 0
        && let Some(config) = data.get(2..).and_then(codecs::aac)
    {
        audio.profile = config.profile;
        audio.channels = config.channels;
        audio.layout = config.layout;
        audio.sample_rate = config.sample_rate;
    }
    audio
}

/// What a track of television is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Video,
    Audio,
    Subtitle,
}

/// What the numbers of the tracks stand for.
const STREAMS: [(u8, Kind, &str); 19] = [
    (0x01, Kind::Video, "MPEG-1"),
    (0x02, Kind::Video, "MPEG-2"),
    (0x03, Kind::Audio, "MP2"),
    (0x04, Kind::Audio, "MP3"),
    (0x0f, Kind::Audio, "AAC (ADTS)"),
    (0x10, Kind::Video, "MPEG-4 Visual"),
    (0x11, Kind::Audio, "AAC (LATM)"),
    (0x1b, Kind::Video, "H.264 / AVC"),
    (0x24, Kind::Video, "H.265 / HEVC"),
    (0x80, Kind::Audio, "LPCM (Blu-ray)"),
    (0x81, Kind::Audio, "AC-3"),
    (0x82, Kind::Audio, "DTS"),
    (0x83, Kind::Audio, "Dolby TrueHD"),
    (0x84, Kind::Audio, "E-AC-3"),
    (0x85, Kind::Audio, "DTS-HD"),
    (0x86, Kind::Audio, "DTS-HD MA"),
    (0x87, Kind::Audio, "E-AC-3"),
    (0x90, Kind::Subtitle, "PGS (Blu-ray)"),
    (0xea, Kind::Video, "VC-1"),
];

/// A packet of television.
struct Packet<'a> {
    /// The number of the track.
    track: u16,
    /// Whether something begins in it.
    begins: bool,
    /// What the clock says in it, in seconds.
    clock: Option<f64>,
    data: &'a [u8],
}

impl<'a> Packet<'a> {
    fn read(bytes: &'a [u8]) -> Option<Self> {
        let &[0x47, first, second, third, ..] = bytes else {
            return None;
        };
        let (mut data, has_more) = (bytes.get(4..)?, third & 0x20 != 0);
        let mut clock = None;
        if has_more {
            let length = usize::from(*data.first()?);
            if length >= 7 && data.get(1)? & 0x10 != 0 {
                // The rest counts parts of its steps.
                clock = Some(nearest_f64(Slice::new(data, 2).u40be() >> 7) / 90_000.0);
            }
            data = data.get(1 + length..).unwrap_or_default();
        }
        Some(Self {
            track: u16::from_be_bytes([first & 0x1f, second]),
            begins: first & 0x40 != 0,
            clock,
            data: if third & 0x10 == 0 { &[] } else { data },
        })
    }

    /// The table with this number that begins here, and where the sum at its end begins.
    fn table(&self, number: u8) -> Option<(&'a [u8], usize)> {
        let begin = 1 + usize::from(*self.data.first()?);
        let table = self
            .data
            .get(begin..)
            .filter(|table| table.len() >= 12 && table[0] == number)?;
        let length = usize::from(u16::from_be_bytes([table[1] & 0xf, table[2]]));
        Some((table, (length + 3).saturating_sub(4).min(table.len())))
    }
}

/// How long the packets are, and where the first one begins.
#[must_use]
pub fn packets_in(bytes: &[u8]) -> Option<(usize, usize)> {
    [188, 192].into_iter().find_map(|size| {
        let last = bytes.len().checked_sub(size * 3)?.min(size * 2);
        let is_first = |at: &usize| (0..3).all(|number| bytes.get(at + number * size) == Some(&0x47));
        (0..=last).find(is_first).map(|begin| (size, begin))
    })
}

/// How much is looked at for the tracks, and for the last moment.
const PROBE: f64 = 262_144.0;

/// Reads MPEG-TS.
pub async fn television(source: &mut Source) -> Done<Parsed> {
    let head = source.read(0.0, source.size.min(PROBE)).await?;
    let found = packets_in(&head);
    let is_disc = matches!(found, Some((192, _)));
    let mut parsed = Parsed::default();
    parsed.container.format = Format::MpegTs;
    parsed.container.profile = Some(if is_disc { "BDAV (M2TS)" } else { "MPEG-TS" }.into());
    let Some((size, begin)) = found else {
        return Ok(parsed);
    };
    let (mut map, mut clock, mut first, mut is_known) = (None, None, None, false);
    for packet in each_packet(&head, size, begin) {
        if first.is_none() && clock.is_none_or(|clock| clock == packet.track) {
            first = packet.clock;
        }
        if !packet.begins || packet.data.is_empty() {
            continue;
        }
        if packet.track == 0 && map.is_none() {
            let programs = packet
                .table(0)
                .and_then(|(table, end)| table.get(8..end))
                .unwrap_or_default();
            let mut programs = programs.as_chunks::<4>().0.iter();
            map = programs.find_map(|[one, two, three, four]| {
                ([one, two] != [&0, &0]).then(|| u16::from_be_bytes([three & 0x1f, *four]))
            });
        } else if map == Some(packet.track)
            && !is_known
            && let Some((table, end)) = packet.table(2)
            && let Some(&[one, two, three, four]) = table.get(8..).and_then(<[u8]>::first_chunk)
        {
            clock = Some(u16::from_be_bytes([one & 0x1f, two]));
            let about = usize::from(u16::from_be_bytes([three & 0xf, four]));
            take_streams(table.get(12 + about..end).unwrap_or_default(), &mut parsed);
            is_known = true;
        }
    }
    if let Some(first) = first
        && source.size > nearest_f64(size * 2)
    {
        let length = source.size.min(PROBE);
        let tail = source.read(source.size - length, length).await?;
        let last = packets_in(&tail).and_then(|(size, begin)| {
            let own = each_packet(&tail, size, begin).filter(|packet| clock.is_none_or(|clock| clock == packet.track));
            own.filter_map(|packet| packet.clock).last()
        });
        if let Some(last) = last.filter(|last| *last > first) {
            parsed.container.duration = Some(last - first);
            take_bitrate(&mut parsed.container, source);
        }
    }
    Ok(parsed)
}

fn each_packet(bytes: &[u8], size: usize, begin: usize) -> impl Iterator<Item = Packet<'_>> {
    let places = (begin..bytes.len()).step_by(size);
    places.filter_map(|at| Packet::read(bytes.get(at..at + 188)?))
}

fn take_streams(table: &[u8], parsed: &mut Parsed) {
    let mut left = table;
    while let &[number, one, two, three, four, ref rest @ ..] = left {
        let length = usize::from(u16::from_be_bytes([three & 0xf, four]));
        let about = rest.get(..length).unwrap_or(rest);
        left = rest.get(length..).unwrap_or_default();
        let (language, own) = described(about);
        let usual = STREAMS.iter().find(|(own, ..)| *own == number);
        let Some((kind, codec)) = usual.map(|(_, kind, codec)| (*kind, *codec)).or(own) else {
            continue;
        };
        let id = Some(f64::from(u16::from_be_bytes([one & 0x1f, two])));
        let codec_id = Some(format!("0x{number:02X}"));
        match kind {
            Kind::Video => parsed.video.push(VideoTrack {
                index: parsed.video.len() + 1,
                id,
                codec: codec.to_owned(),
                codec_id,
                language,
                flags: playing(parsed.video.is_empty()),
                ..VideoTrack::default()
            }),
            Kind::Audio => {
                let is_lossless = ["TrueHD", "LPCM", "MA"].iter().any(|own| codec.contains(own));
                parsed.audio.push(AudioTrack {
                    index: parsed.audio.len() + 1,
                    id,
                    codec: codec.to_owned(),
                    codec_id,
                    bitrate_mode: is_lossless.then_some(BitrateMode::Lossless),
                    language,
                    flags: playing(parsed.audio.is_empty()),
                    ..AudioTrack::default()
                });
            }
            Kind::Subtitle => parsed.subtitles.push(SubtitleTrack {
                index: parsed.subtitles.len() + 1,
                id,
                format: codec.to_owned(),
                codec_id,
                language,
                ..SubtitleTrack::default()
            }),
        }
    }
}

/// The language of a track, and what it is when its number doesn't say that.
fn described(bytes: &[u8]) -> (Option<String>, Option<(Kind, &'static str)>) {
    let (mut language, mut kind, mut left) = (None, None, bytes);
    while let [sign, length, rest @ ..] = left {
        let Some((data, rest)) = rest.split_at_checked(usize::from(*length)) else {
            break;
        };
        left = rest;
        match (sign, data) {
            (0x0a | 0x59, [_, _, _, ..]) => {
                language = normalized(&ascii(data.get(..3).unwrap_or_default()));
                if *sign == 0x59 {
                    kind = Some((Kind::Subtitle, "DVB Subtitle"));
                }
            }
            (0x6a, _) | (0x05, [b'A', b'C', b'-', b'3', ..]) => kind = Some((Kind::Audio, "AC-3")),
            (0x7a, _) | (0x05, [b'E', b'A', b'C', b'3', ..]) => kind = Some((Kind::Audio, "E-AC-3")),
            (0x05, [b'H', b'E', b'V', b'C', ..]) => kind = Some((Kind::Video, "H.265 / HEVC")),
            (0x05, [b'O', b'p', b'u', b's', ..]) => kind = Some((Kind::Audio, "Opus")),
            _ => {}
        }
    }
    (language, kind)
}
