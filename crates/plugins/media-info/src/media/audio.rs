//! Files with sound alone: MP3, FLAC, Ogg with Opus, Vorbis, Theora or FLAC in it, AAC as it is, and Apple's CAF.

use super::codecs::{self, aspect_of, layout_of};
use super::iso::close;
use super::reader::{Bits, Slice, Source, ascii, hex, latin1, utf8, utf16};
use super::riff::tag;
use super::types::{AudioTrack, BitrateMode, Chapter, Cover, Flags, Format, Tag, VideoTrack};
use super::{Parsed, unless_empty, unless_zero};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;

/// The most bytes of a picture, and of the tags before the sound.
const MOST: usize = 2 << 20;

/// How much is looked at for the first sound, and for the last.
const PROBE: f64 = 65_536.0;

/// A track that plays.
fn playing() -> Flags {
    Flags {
        is_default: Some(true),
        ..Flags::default()
    }
}

/// A length in four bytes of seven bits each.
fn synchsafe(bytes: &[u8]) -> usize {
    let own = bytes.iter().take(4);
    own.fold(0, |length, byte| (length << 7) | usize::from(byte & 0x7f))
}

/// How long the tags are that stand at the beginning of a file, when they are ID3.
fn id3_length(bytes: &[u8]) -> Option<usize> {
    let is_id3 = bytes.len() >= 10 && bytes.starts_with(b"ID3");
    is_id3.then(|| 10 + synchsafe(bytes.get(6..).unwrap_or_default()))
}

/// The head of a piece of MP3.
struct Frame {
    offset: usize,
    version: u8,
    layer: u8,
    bitrate: f64,
    sample_rate: f64,
    mode: u8,
}

impl Frame {
    /// The first one in some bytes.
    fn find(bytes: &[u8]) -> Option<Self> {
        (0..bytes.len().saturating_sub(3)).find_map(|offset| Self::at(bytes, offset))
    }

    fn at(bytes: &[u8], offset: usize) -> Option<Self> {
        const V1_L3: [u16; 16] = [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 0];
        const V2_L3: [u16; 16] = [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160, 0];
        const L2: [u16; 16] = [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 0];
        const L1: [u16; 16] = [0, 32, 64, 96, 128, 160, 192, 224, 256, 320, 352, 384, 416, 448, 0, 0];
        let &[0xff, kind, rates, mode] = bytes.get(offset..offset + 4)? else {
            return None;
        };
        let (version, layer) = ((kind >> 3) & 3, 4 - ((kind >> 1) & 3));
        if kind & 0xe0 != 0xe0 || version == 1 || layer == 4 {
            return None;
        }
        let of_version: [u16; 3] = match version {
            3 => [44_100, 48_000, 32_000],
            2 => [22_050, 24_000, 16_000],
            _ => [11_025, 12_000, 8_000],
        };
        let table = match (layer, version) {
            (1, _) => L1,
            (2, _) => L2,
            (_, 3) => V1_L3,
            _ => V2_L3,
        };
        let bitrate = table[usize::from(rates >> 4)];
        let sample_rate = *of_version.get(usize::from((rates >> 2) & 3))?;
        (bitrate > 0).then(|| Self {
            offset,
            version,
            layer,
            bitrate: f64::from(bitrate) * 1_000.0,
            sample_rate: sample_rate.into(),
            mode: mode >> 6,
        })
    }

    fn samples(&self) -> f64 {
        match (self.layer, self.version) {
            (1, _) => 384.0,
            (2, _) | (_, 3) => 1_152.0,
            _ => 576.0,
        }
    }

    fn is_mono(&self) -> bool {
        self.mode == 3
    }

    fn name(&self) -> String {
        let version = match self.version {
            3 => "MPEG-1",
            2 => "MPEG-2",
            _ => "MPEG-2.5",
        };
        format!("{version} Layer {}", self.layer)
    }
}

/// What the first piece of an MP3 says of all of them.
struct Whole {
    duration: Option<f64>,
    bitrate: f64,
    is_variable: bool,
    encoder: Option<String>,
}

impl Whole {
    /// Out of the bytes that the first piece is in, and of how many there are in all.
    fn read(frame: &Frame, probe: &[u8], all: f64) -> Self {
        let mut whole = Self {
            duration: None,
            bitrate: frame.bitrate,
            is_variable: false,
            encoder: None,
        };
        let side = match (frame.version == 3, frame.is_mono()) {
            (true, true) | (false, false) => 17,
            (true, false) => 32,
            (false, true) => 9,
        };
        let at = frame.offset + 4 + side;
        let sign = probe.get(at..at + 16).and_then(<[u8]>::first_chunk);
        if let Some(sign @ (b"Xing" | b"Info")) = sign {
            whole.is_variable = sign == b"Xing";
            let mut slice = Slice::new(probe, at + 4);
            let flags = slice.u32be();
            let frames = if flags & 1 != 0 { slice.u32be() } else { 0 };
            let bytes = if flags & 2 != 0 { slice.u32be().into() } else { all };
            slice.skip(if flags & 4 != 0 { 100 } else { 0 });
            slice.skip(if flags & 8 != 0 { 4 } else { 0 });
            if slice.has(9) {
                let name = slice.ascii(9);
                let name = trimmed(&name).trim_end_matches('.');
                let known = ["lame", "lavf", "lavc", "gogo", "fhg"];
                let is_known = known.iter().any(|own| name.to_lowercase().starts_with(own));
                whole.encoder = is_known.then(|| name.to_owned());
            }
            whole.takes(frame, frames, bytes);
        }
        let at = frame.offset + 36;
        if whole.duration.is_none_or(|duration| duration == 0.0)
            && probe.get(at..at + 26).is_some_and(|own| own.starts_with(b"VBRI"))
        {
            whole.is_variable = true;
            let mut slice = Slice::new(probe, at + 10);
            let bytes = unless_zero(slice.u32be().into()).unwrap_or(all);
            whole.takes(frame, slice.u32be(), bytes);
        }
        if whole.duration.is_none_or(|duration| duration == 0.0) && whole.bitrate > 0.0 && all > 0.0 {
            whole.duration = Some(all * 8.0 / whole.bitrate);
        }
        whole
    }

    fn takes(&mut self, frame: &Frame, frames: u32, bytes: f64) {
        if frames > 0 {
            let duration = f64::from(frames) * frame.samples() / frame.sample_rate;
            self.duration = Some(duration);
            self.bitrate = js::round(bytes * 8.0 / duration);
        }
    }
}

/// Reads MP3.
pub async fn mp3(source: &mut Source, has_cover: bool) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Mp3;
    let head = source.read(0.0, source.size.min(10.0)).await?;
    let mut begin = 0;
    if let Some(length) = id3_length(&head) {
        begin = length + if head[5] & 0x10 != 0 { 10 } else { 0 };
        let bytes = source.read(0.0, nearest_f64(begin.min(MOST))).await?;
        id3(&bytes, head[3], &mut parsed, has_cover);
    }
    let all = source.size - nearest_f64(begin);
    let probe = source.read(nearest_f64(begin), all.min(PROBE)).await?;
    if let Some(frame) = Frame::find(&probe) {
        let whole = Whole::read(&frame, &probe, all.max(0.0));
        let container = &mut parsed.container;
        container.profile = Some(frame.name());
        container.duration = whole.duration;
        container.bitrate = Some(whole.bitrate);
        container.writing_app.clone_from(&whole.encoder);
        parsed.audio.push(AudioTrack {
            index: 1,
            codec: format!("MP{}", frame.layer),
            profile: Some(frame.name()),
            channels: Some(if frame.is_mono() { 1.0 } else { 2.0 }),
            layout: ["Stereo", "Joint Stereo", "Dual Channel", "Mono"]
                .get(usize::from(frame.mode))
                .map(|mode| (*mode).to_owned()),
            sample_rate: Some(frame.sample_rate),
            bitrate: Some(whole.bitrate),
            bitrate_mode: Some(if whole.is_variable {
                BitrateMode::Variable
            } else {
                BitrateMode::Constant
            }),
            duration: whole.duration,
            encoder: whole.encoder,
            flags: playing(),
            ..AudioTrack::default()
        });
    }
    // The first kind of tags stood at the end.
    if parsed.tags.is_empty() && source.size >= 128.0 {
        let tail = source.read(source.size - 128.0, 128.0).await?;
        if tail.len() == 128 && tail.starts_with(b"TAG") {
            let places = [
                ("Title", 3..33),
                ("Artist", 33..63),
                ("Album", 63..93),
                ("Year", 93..97),
            ];
            parsed.tags.extend(places.into_iter().filter_map(|(key, place)| {
                let text = unless_empty(latin1(tail.get(place)?))?;
                Some(tag(key, text))
            }));
        }
    }
    take_tags(&mut parsed);
    Ok(parsed)
}

fn id3(bytes: &[u8], version: u8, parsed: &mut Parsed, has_cover: bool) {
    const NAMES: [(&str, &str); 17] = [
        ("TIT2", "Title"),
        ("TPE1", "Artist"),
        ("TPE2", "Album Artist"),
        ("TALB", "Album"),
        ("TRCK", "Track"),
        ("TPOS", "Disc"),
        ("TYER", "Year"),
        ("TDRC", "Date"),
        ("TCON", "Genre"),
        ("TSSE", "Encoder"),
        ("TCOM", "Composer"),
        ("TCOP", "Copyright"),
        ("TBPM", "BPM"),
        ("TT2", "Title"),
        ("TP1", "Artist"),
        ("TAL", "Album"),
        ("TYE", "Year"),
    ];
    let is_old = version == 2;
    let (name_length, head) = if is_old { (3, 6) } else { (4, 10) };
    let mut left = bytes.get(10..).unwrap_or_default();
    while left.len() >= head && left[0] != 0 {
        let name = ascii(left.get(..name_length).unwrap_or_default());
        let is_name = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
        if name.len() < 3 || !name.bytes().all(is_name) {
            break;
        }
        let mut slice = Slice::new(left, name_length);
        let size = match version {
            2 => slice.u24be() as usize,
            4 => synchsafe(left.get(4..).unwrap_or_default()),
            _ => slice.u32be() as usize,
        };
        let Some(data) = left.get(head..head + size).filter(|data| !data.is_empty()) else {
            break;
        };
        left = left.get(head + size..).unwrap_or_default();
        if let Some((_, key)) = NAMES.iter().find(|(own, _)| *own == name) {
            let text = id3_text(data).replace('\0', " / ");
            parsed
                .tags
                .extend(unless_empty(trimmed(&text).to_owned()).map(|text| tag(*key, text)));
        } else if name == "TXXX" && data.len() > 2 {
            let text = id3_text(data);
            let mut parts = text.split('\0');
            if let (Some(key), Some(value)) = (parts.next(), parts.next())
                && !key.is_empty()
                && !value.is_empty()
            {
                parsed.tags.push(tag(key, value.to_owned()));
            }
        } else if matches!(name.as_str(), "APIC" | "PIC") && has_cover && parsed.cover.is_none() && data.len() > 16 {
            parsed.cover = id3_picture(data, name == "PIC");
        }
    }
}

/// A text with the number of its encoding before it.
fn id3_text(bytes: &[u8]) -> String {
    match bytes {
        [] | [_] => String::new(),
        [0, text @ ..] => latin1(text),
        [1, text @ ..] => utf16(text, true),
        [2, text @ ..] => utf16(text, false),
        [_, text @ ..] => utf8(text),
    }
}

fn id3_picture(bytes: &[u8], is_old: bool) -> Option<Cover> {
    let (encoding, rest) = bytes.split_first()?;
    let until_zero = |bytes: &[u8]| bytes.iter().position(|byte| *byte == 0);
    let (mime, rest) = if is_old {
        let (kind, rest) = rest.split_at_checked(3)?;
        let is_png = kind.eq_ignore_ascii_case(b"png");
        (if is_png { "image/png" } else { "image/jpeg" }.to_owned(), rest)
    } else {
        let end = until_zero(rest)?;
        let mime = unless_empty(latin1(rest.get(..end)?));
        (mime.unwrap_or_else(|| "image/jpeg".into()), rest.get(end + 1..)?)
    };
    // What kind of picture it is, and what is said of it.
    let rest = rest.get(1..)?;
    let begin = if matches!(encoding, 1 | 2) {
        let pairs = rest.as_chunks::<2>().0;
        pairs.iter().position(|pair| *pair == [0, 0]).unwrap_or(pairs.len()) * 2 + 2
    } else {
        until_zero(rest)? + 1
    };
    let picture = rest
        .get(begin..)
        .filter(|picture| (1..=MOST).contains(&picture.len()))?;
    Some(Cover {
        mime,
        bytes: picture.into(),
        description: None,
    })
}

/// What FLAC says of its sound.
struct Stream {
    rate: f64,
    channels: f64,
    depth: f64,
    samples: f64,
}

/// Reads FLAC.
pub async fn flac(source: &mut Source, has_cover: bool) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Flac;
    let (mut at, mut stream) = (4.0, None);
    for _ in 0..64 {
        if at + 4.0 > source.size {
            break;
        }
        let &[kind, one, two, three] = source.read(at, 4.0).await?.as_slice() else {
            break;
        };
        let (length, data) = (f64::from(u32::from_be_bytes([0, one, two, three])), at + 4.0);
        at = data + length;
        match kind & 0x7f {
            0 if length >= 34.0 => {
                let bytes = source.read(data, 34.0).await?;
                if let Some(sum) = bytes.get(18..34) {
                    let mut bits = Bits::new(&bytes, 10);
                    let mut next = |count: usize| f64::from(bits.read(count));
                    stream = Some(Stream {
                        rate: next(20),
                        channels: next(3) + 1.0,
                        depth: next(5) + 1.0,
                        samples: next(4) * 4_294_967_296.0 + next(32),
                    });
                    if sum.iter().any(|byte| *byte != 0) {
                        parsed.container.md5 = Some(hex(sum));
                    }
                }
            }
            4 if length > 0.0 => {
                let bytes = source.read(data, length.min(524_288.0)).await?;
                comments(&bytes, &mut parsed);
            }
            5 if length >= 396.0 => {
                let bytes = source.read(data, length.min(131_072.0)).await?;
                let rate = stream.as_ref().map_or(44_100.0, |stream: &Stream| stream.rate);
                cues(&bytes, rate, &mut parsed.chapters);
            }
            6 if has_cover && parsed.cover.is_none() && length > 32.0 && length <= nearest_f64(MOST) => {
                let bytes = source.read(data, length).await?;
                parsed.cover = flac_picture(&bytes);
            }
            _ => {}
        }
        if kind & 0x80 != 0 {
            break;
        }
    }
    if let Some(stream) = stream.filter(|stream| stream.rate > 0.0) {
        let duration = (stream.samples > 0.0).then_some(stream.samples / stream.rate);
        let bytes = (source.size - at).max(0.0);
        let bitrate = duration.map(|duration| js::round(bytes * 8.0 / duration));
        let plain = stream.rate * stream.channels * stream.depth;
        parsed.container.duration = duration;
        parsed.container.bitrate = duration.map(|duration| js::round(source.size * 8.0 / duration));
        parsed.audio.push(AudioTrack {
            index: 1,
            codec: "FLAC".into(),
            channels: Some(stream.channels),
            layout: layout_of(Some(stream.channels)),
            sample_rate: Some(stream.rate),
            bit_depth: Some(stream.depth),
            bitrate,
            bitrate_mode: Some(BitrateMode::Lossless),
            compression: bitrate.and_then(unless_zero).map(|bitrate| bitrate / plain),
            duration,
            sample_count: unless_zero(stream.samples),
            stream_bytes: Some(bytes),
            flags: playing(),
            ..AudioTrack::default()
        });
    }
    take_tags(&mut parsed);
    Ok(parsed)
}

/// The tags that FLAC, Opus and Vorbis share.
fn comments(bytes: &[u8], parsed: &mut Parsed) {
    let mut slice = Slice::new(bytes, 0);
    if !slice.has(8) {
        return;
    }
    let length = slice.u32le() as usize;
    let writer = unless_empty(slice.utf8(length));
    let app = &mut parsed.container.writing_app;
    *app = app.take().and_then(unless_empty).or(writer);
    if !slice.has(4) {
        return;
    }
    for _ in 0..slice.u32le().min(256) {
        if !slice.has(4) {
            break;
        }
        let length = slice.u32le() as usize;
        if !slice.has(length) {
            break;
        }
        let entry = slice.utf8(length);
        let Some((key, value)) = entry.split_once('=').filter(|(key, _)| !key.is_empty()) else {
            continue;
        };
        let (key, value) = (trimmed(key), trimmed(value));
        if !value.is_empty() && key.to_uppercase() != "METADATA_BLOCK_PICTURE" {
            parsed.tags.push(tag(plain_key(key), value.to_owned()));
        }
    }
}

fn plain_key(key: &str) -> &str {
    match key.to_uppercase().as_str() {
        "TITLE" => "Title",
        "ARTIST" => "Artist",
        "ALBUMARTIST" => "Album Artist",
        "ALBUM" => "Album",
        "DATE" => "Date",
        "YEAR" => "Year",
        "TRACKNUMBER" => "Track",
        "DISCNUMBER" => "Disc",
        "GENRE" => "Genre",
        "ENCODER" => "Encoder",
        "COMMENT" => "Comment",
        "COMPOSER" => "Composer",
        "COPYRIGHT" => "Copyright",
        "ISRC" => "ISRC",
        "REPLAYGAIN_TRACK_GAIN" => "ReplayGain Track",
        "REPLAYGAIN_ALBUM_GAIN" => "ReplayGain Album",
        "R128_TRACK_GAIN" => "R128 Track Gain",
        "R128_ALBUM_GAIN" => "R128 Album Gain",
        _ => key,
    }
}

/// Where the tracks of a CD begin.
fn cues(bytes: &[u8], rate: f64, chapters: &mut Vec<Chapter>) {
    if bytes.len() < 396 || rate <= 0.0 {
        return;
    }
    let mut slice = Slice::new(bytes, 395);
    for _ in 0..slice.u8().min(99) {
        if !slice.has(36) {
            break;
        }
        let (offset, number) = (slice.u64be(), slice.u8());
        slice.skip(26);
        let places = slice.u8();
        slice.skip(usize::from(places) * 12);
        // These two stand for the end.
        if !matches!(number, 170 | 255) {
            chapters.push(Chapter {
                index: chapters.len() + 1,
                start: offset / rate,
                title: Some(format!("Track {number}")),
                ..Chapter::default()
            });
        }
    }
    close(chapters);
}

fn flac_picture(bytes: &[u8]) -> Option<Cover> {
    let mut slice = Slice::new(bytes, 0);
    if !slice.has(32) {
        return None;
    }
    slice.skip(4);
    let length = slice.u32be() as usize;
    let mime = unless_empty(slice.ascii(length)).unwrap_or_else(|| "image/jpeg".into());
    let length = slice.u32be() as usize;
    let description = unless_empty(slice.utf8(length));
    slice.skip(16);
    let length = slice.u32be() as usize;
    let is_there = (1..=MOST).contains(&length) && slice.has(length);
    is_there.then(|| Cover {
        mime,
        bytes: slice.slice(length).into(),
        description,
    })
}

/// The streams of an Ogg file, by their numbers.
#[derive(Default)]
struct Streams {
    /// How many samples each has in a second.
    rates: Vec<(u32, f64)>,
    /// How many samples of Opus aren't heard.
    skipped: f64,
}

/// Reads Ogg.
pub async fn ogg(source: &mut Source) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Ogg;
    let head = source.read(0.0, source.size.min(PROBE)).await?;
    let (mut streams, mut at) = (Streams::default(), 0);
    for _ in 0..16 {
        let Some(page) = head
            .get(at..)
            .filter(|page| page.len() >= 27 && page.starts_with(b"OggS"))
        else {
            break;
        };
        let number = Slice::new(page, 14).u32le();
        let begin = 27 + usize::from(page[26]);
        let Some(parts) = page.get(27..begin) else { break };
        let length: usize = parts.iter().map(|part| usize::from(*part)).sum();
        let rest = page.get(begin..).unwrap_or_default();
        let data = rest.get(..length).unwrap_or(rest);
        ogg_page(data, number, &mut streams, &mut parsed);
        at += begin + data.len();
    }
    if !streams.rates.is_empty() && source.size > 27.0 {
        // The last page says how many samples there were.
        let length = source.size.min(PROBE);
        let tail = source.read(source.size - length, length).await?;
        let last = (0..(tail.len() + 1).saturating_sub(27)).rev().find_map(|at| {
            let page = tail.get(at..)?.strip_prefix(b"OggS")?;
            let mut slice = Slice::new(page, 2);
            let (samples, number) = (slice.u64le(), slice.u32le());
            let (_, rate) = streams.rates.iter().rev().find(|(own, _)| *own == number)?;
            let is_count = *rate > 0.0 && samples > 0.0 && samples < 4_503_599_627_370_496.0;
            is_count.then(|| (samples - streams.skipped).max(0.0) / rate)
        });
        parsed.container.duration = last;
    }
    if let Some(duration) = parsed.container.duration.filter(|duration| *duration > 0.0) {
        parsed.container.bitrate = Some(js::round(source.size * 8.0 / duration));
        if let Some(audio) = parsed.audio.first_mut() {
            audio.duration = Some(duration);
            audio.bitrate = audio.bitrate.or(parsed.container.bitrate);
        }
    }
    take_tags(&mut parsed);
    Ok(parsed)
}

fn ogg_page(data: &[u8], number: u32, streams: &mut Streams, parsed: &mut Parsed) {
    let (index, profile) = (parsed.audio.len() + 1, &mut parsed.container.profile);
    if data.len() >= 19 && data.starts_with(b"OpusHead") {
        *profile = Some("Opus".into());
        let config = codecs::opus(data, false);
        streams.skipped = Slice::new(data, 10).u16le().into();
        streams.rates.push((number, 48_000.0));
        parsed.audio.push(AudioTrack {
            index,
            codec: "Opus".into(),
            profile: config.profile,
            channels: config.channels,
            layout: config.layout,
            sample_rate: Some(48_000.0),
            flags: playing(),
            ..AudioTrack::default()
        });
    } else if let Some(own) = data.strip_prefix(b"OpusTags") {
        comments(own, parsed);
    } else if data.len() >= 30 && data.starts_with(b"\x01vorbis") {
        *profile = profile.take().or_else(|| Some("Vorbis".into()));
        let config = codecs::vorbis(data);
        streams.rates.extend(config.sample_rate.map(|rate| (number, rate)));
        parsed.audio.push(AudioTrack {
            index,
            codec: "Vorbis".into(),
            channels: config.channels,
            layout: config.layout,
            sample_rate: config.sample_rate,
            bitrate: config.bitrate,
            bitrate_mode: Some(BitrateMode::Variable),
            flags: playing(),
            ..AudioTrack::default()
        });
    } else if let Some(own) = data.strip_prefix(b"\x03vorbis") {
        comments(own, parsed);
    } else if data.len() >= 42 && data.starts_with(b"\x80theora") {
        *profile = Some("Theora".into());
        parsed.video.push(theora(data, parsed.video.len() + 1));
    } else if data.len() >= 51 && data.starts_with(b"\x7fFLAC") {
        *profile = Some("FLAC in Ogg".into());
        let mut bits = Bits::new(data, 23);
        let (rate, channels) = (f64::from(bits.read(20)), f64::from(bits.read(3) + 1));
        streams.rates.extend(unless_zero(rate).map(|rate| (number, rate)));
        parsed.audio.push(AudioTrack {
            index,
            codec: "FLAC".into(),
            channels: Some(channels),
            layout: layout_of(Some(channels)),
            sample_rate: unless_zero(rate),
            bit_depth: Some(f64::from(bits.read(5) + 1)),
            bitrate_mode: Some(BitrateMode::Lossless),
            flags: playing(),
            ..AudioTrack::default()
        });
    }
}

fn theora(data: &[u8], index: usize) -> VideoTrack {
    let mut slice = Slice::new(data, 14);
    let (width, height) = (f64::from(slice.u24be()), f64::from(slice.u24be()));
    slice.skip(2);
    let (pictures, seconds) = (f64::from(slice.u32be()), f64::from(slice.u32be()));
    slice.skip(7);
    let bitrate = f64::from(slice.u24be());
    let chroma = match (slice.u8() >> 3) & 3 {
        0 => Some("4:2:0"),
        2 => Some("4:2:2"),
        3 => Some("4:4:4"),
        _ => None,
    };
    VideoTrack {
        index,
        codec: "Theora".into(),
        width,
        height,
        display_width: Some(width),
        display_height: Some(height),
        dar: aspect_of(width, height),
        fps: (seconds > 0.0).then_some(pictures / seconds),
        chroma: chroma.map(str::to_owned),
        bit_depth: Some(8.0),
        bitrate: unless_zero(bitrate),
        flags: playing(),
        ..VideoTrack::default()
    }
}

/// Reads AAC without a container.
pub async fn aac(source: &mut Source) -> Done<Parsed> {
    const RATES: [u32; 13] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000, 7_350,
    ];
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Aac;
    parsed.container.profile = Some("ADTS".into());
    let probe = source.read(0.0, source.size.min(PROBE)).await?;
    let begin = id3_length(&probe).unwrap_or(0).min(probe.len());
    let first = probe
        .get(begin..begin + 7)
        .filter(|own| own[0] == 0xff && own[1] & 0xf0 == 0xf0);
    let Some(first) = first.filter(|_| probe.len() >= 7) else {
        return Ok(parsed);
    };
    let profile = ["Main", "LC", "SSR", "LTP"].get(usize::from(first[2] >> 6));
    let rate = RATES
        .get(usize::from((first[2] >> 2) & 0xf))
        .map(|rate| f64::from(*rate));
    let channels = match ((first[2] & 1) << 2) | (first[3] >> 6) {
        0 => None,
        7 => Some(8.0),
        channels => Some(channels.into()),
    };
    // How large the first pieces are says how long all of them last.
    let (mut frames, mut bytes, mut left) = (0.0, 0.0, probe.get(begin..).unwrap_or_default());
    while let &[0xff, kind, _, one, two, three, _, ..] = left {
        let length = (usize::from(one & 3) << 11) | (usize::from(two) << 3) | usize::from(three >> 5);
        if frames >= 100.0 || kind & 0xf0 != 0xf0 || length < 7 {
            break;
        }
        bytes += nearest_f64(length);
        frames += 1.0;
        left = left.get(length..).unwrap_or_default();
    }
    let bitrate = rate
        .filter(|_| frames > 0.0)
        .map(|rate| js::round(bytes * 8.0 / (frames * 1_024.0 / rate)));
    let duration = bitrate
        .filter(|bitrate| *bitrate > 0.0)
        .map(|bitrate| (source.size - nearest_f64(begin)) * 8.0 / bitrate);
    parsed.container.duration = duration;
    parsed.container.bitrate = bitrate;
    parsed.audio.push(AudioTrack {
        index: 1,
        codec: "AAC".into(),
        profile: profile.map(|profile| (*profile).to_owned()),
        channels,
        layout: layout_of(channels),
        sample_rate: rate,
        bitrate,
        duration,
        flags: playing(),
        ..AudioTrack::default()
    });
    Ok(parsed)
}

/// Reads CAF.
pub async fn caf(source: &mut Source) -> Done<Parsed> {
    let mut parsed = Parsed::default();
    parsed.container.format = Format::Caf;
    parsed.container.profile = Some("Core Audio Format".into());
    let (mut at, mut sound, mut samples) = (8.0, 0.0, 0.0);
    for _ in 0..64 {
        if at + 12.0 > source.size {
            break;
        }
        let head = source.read(at, 12.0).await?;
        if head.len() < 12 {
            break;
        }
        let (size, data) = (Slice::new(&head, 4).u64be(), at + 12.0);
        match &head[..4] {
            b"desc" if size >= 32.0 => parsed.audio.push(caf_sound(&source.read(data, 32.0).await?)),
            b"pakt" if size >= 24.0 => samples = Slice::new(&source.read(data, 24.0).await?, 8).u64be(),
            b"data" => {
                let is_known = size > 0.0 && size < source.size;
                let own = if is_known { size } else { source.size - data };
                sound = (own - 4.0).max(0.0);
                if size >= source.size {
                    break;
                }
            }
            b"info" if size > 4.0 => {
                let bytes = source.read(data, size.min(PROBE)).await?;
                let count = Slice::new(&bytes, 0).u32be().min(128) as usize;
                let text = utf8(bytes.get(4..).unwrap_or_default());
                let parts: Vec<&str> = text.split('\0').collect();
                let pairs = parts.as_chunks::<2>().0.iter().take(count);
                let own = pairs.filter(|[key, value]| !key.is_empty() && !value.is_empty());
                parsed
                    .tags
                    .extend(own.map(|[key, value]| tag(*key, (*value).to_owned())));
            }
            _ => {}
        }
        if size <= 0.0 {
            break;
        }
        at = data + size;
    }
    if let Some(audio) = parsed.audio.first_mut() {
        let rate = audio.sample_rate.filter(|_| samples > 0.0).map(|rate| samples / rate);
        let long = audio.bitrate.and_then(unless_zero).filter(|_| sound > 0.0);
        audio.duration = rate.or_else(|| long.map(|bitrate| sound * 8.0 / bitrate));
        parsed.container.duration = audio.duration;
        if let Some(duration) = audio.duration.filter(|duration| *duration > 0.0) {
            parsed.container.bitrate = Some(js::round(source.size * 8.0 / duration));
            audio.bitrate = audio.bitrate.or(parsed.container.bitrate);
        }
    }
    Ok(parsed)
}

fn caf_sound(bytes: &[u8]) -> AudioTrack {
    let mut slice = Slice::new(bytes, 0);
    let rate = js::round(slice.f64be());
    let sign = slice.fourcc();
    slice.skip(4);
    let mut next = || f64::from(slice.u32be());
    let (bytes, frames, channels, depth) = (next(), next(), next(), next());
    let codec = match sign.as_str() {
        "lpcm" => "PCM",
        "aac " => "AAC",
        "alac" => "ALAC",
        "opus" => "Opus",
        "flac" => "FLAC",
        sign => trimmed(sign),
    };
    let is_steady = bytes > 0.0 && frames > 0.0 && rate > 0.0;
    AudioTrack {
        index: 1,
        codec: codec.to_owned(),
        codec_id: Some(trimmed(&sign).to_owned()),
        channels: unless_zero(channels),
        layout: layout_of(unless_zero(channels)),
        sample_rate: unless_zero(rate),
        bit_depth: unless_zero(depth),
        bitrate: is_steady.then(|| js::round(bytes * 8.0 * rate / frames)),
        bitrate_mode: matches!(codec, "PCM" | "ALAC" | "FLAC").then_some(BitrateMode::Lossless),
        flags: playing(),
        ..AudioTrack::default()
    }
}

/// What the tags say of the file and of its first sound.
fn take_tags(parsed: &mut Parsed) {
    let Parsed {
        container, audio, tags, ..
    } = parsed;
    let is_none = |text: &Option<String>| text.as_ref().is_none_or(String::is_empty);
    let mut audio = audio.first_mut();
    for Tag { key, value, .. } in tags {
        let value = || Some(value.clone());
        match key.as_str() {
            "Title" if is_none(&container.title) => container.title = value(),
            "Encoder" if is_none(&container.writing_app) => container.writing_app = value(),
            _ => {}
        }
        let Some(audio) = &mut audio else { continue };
        match key.as_str() {
            "ReplayGain Track" | "R128 Track Gain" => audio.gain = value(),
            "ReplayGain Album" | "R128 Album Gain" => audio.album_gain = value(),
            "Encoder" if is_none(&audio.encoder) => audio.encoder = value(),
            _ => {}
        }
    }
}
