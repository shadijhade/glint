//! Matroska and WebM. All of it is elements in elements. A table at the beginning says where each part is, so the pictures and the
//! sound are never read.

use super::codecs::{self, aspect_of, hdr_of, layout_of, matrix_of, primaries_of, transfer_of};
use super::languages::normalized;
use super::reader::{Slice, Source, ascii, utf8};
use super::types::{
    Attachment, AudioTrack, BitrateMode, Chapter, Container, Cover, Flags, Format, Mastering, Range, Scan, Scope,
    SubtitleTrack, Tag, VideoTrack,
};
use super::{Parsed, has_word, unless_zero};
use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use std::collections::BTreeMap;

const HEADER: u32 = 0x1a45_dfa3;
const SEGMENT: u32 = 0x1853_8067;
const SEEK_HEAD: u32 = 0x114d_9b74;
const INFO: u32 = 0x1549_a966;
const TRACKS: u32 = 0x1654_ae6b;
const CLUSTER: u32 = 0x1f43_b675;
const CHAPTERS: u32 = 0x1043_a770;
const ATTACHMENTS: u32 = 0x1941_a469;
const TAGS: u32 = 0x1254_c367;

/// How much is read at the beginning, and of a second table.
const HEAD: f64 = 65_536.0;

const VIDEO: [(&str, &str); 12] = [
    ("V_MPEG4", "MPEG-4 Visual"),
    ("V_MPEG4/ISO/AVC", "H.264 / AVC"),
    ("V_MPEGH/ISO/HEVC", "H.265 / HEVC"),
    ("V_AV1", "AV1"),
    ("V_VP9", "VP9"),
    ("V_VP8", "VP8"),
    ("V_MPEG2", "MPEG-2"),
    ("V_MPEG1", "MPEG-1"),
    ("V_THEORA", "Theora"),
    ("V_PRORES", "Apple ProRes"),
    ("V_FFV1", "FFV1"),
    ("V_MS/VFW/FOURCC", "VfW Video"),
];

const AUDIO: [(&str, &str); 20] = [
    ("A_AAC", "AAC"),
    ("A_AAC/MPEG4/LC", "AAC"),
    ("A_AAC/MPEG4/LC/SBR", "AAC"),
    ("A_AAC/MPEG2/LC", "AAC"),
    ("A_AC3", "AC-3"),
    ("A_EAC3", "E-AC-3"),
    ("A_TRUEHD", "Dolby TrueHD"),
    ("A_DTS", "DTS"),
    ("A_DTS/EXPRESS", "DTS Express"),
    ("A_DTS/LOSSLESS", "DTS-HD MA"),
    ("A_FLAC", "FLAC"),
    ("A_OPUS", "Opus"),
    ("A_VORBIS", "Vorbis"),
    ("A_MPEG/L3", "MP3"),
    ("A_MPEG/L2", "MP2"),
    ("A_ALAC", "ALAC"),
    ("A_PCM/INT/LIT", "PCM"),
    ("A_PCM/INT/BIG", "PCM"),
    ("A_PCM/FLOAT/IEEE", "PCM (Float)"),
    ("A_WAVPACK4", "WavPack"),
];

const SUBTITLES: [(&str, &str); 11] = [
    ("S_TEXT/UTF8", "SubRip (SRT)"),
    ("S_TEXT/ASCII", "SubRip (SRT)"),
    ("S_TEXT/ASS", "ASS"),
    ("S_TEXT/SSA", "SSA"),
    ("S_TEXT/WEBVTT", "WebVTT"),
    ("S_TEXT/USF", "USF"),
    ("S_HDMV/PGS", "PGS (Blu-ray)"),
    ("S_HDMV/TEXTST", "HDMV TextST"),
    ("S_VOBSUB", "VobSub"),
    ("S_DVBSUB", "DVB Subtitle"),
    ("S_KATE", "Kate"),
];

/// What a codec is called: as people know it, as the file calls it, or by its sign.
fn codec_name(names: &[(&str, &str)], sign: &str, own: Option<&String>) -> String {
    let known = names.iter().find(|(name, _)| *name == sign);
    known
        .map_or_else(|| own.map_or(sign, String::as_str), |(_, name)| *name)
        .to_owned()
}

/// What an element says of itself.
#[derive(Debug, Clone, Copy)]
struct Head {
    id: u32,
    /// How long all this is.
    length: usize,
    /// How many bytes come behind it, when that is known.
    size: Option<u64>,
}

/// The number of an element at `at`, and how long it is.
fn id_at(bytes: &[u8], at: usize) -> Option<(u32, usize)> {
    let left = bytes.get(at..)?;
    let length = left.first()?.leading_zeros() as usize + 1;
    let own = left.get(..length).filter(|_| length <= 4)?;
    Some((own.iter().fold(0, |id, byte| (id << 8) | u32::from(*byte)), length))
}

/// The head of an element at `at`.
fn head_at(bytes: &[u8], at: usize) -> Option<Head> {
    let (id, before) = id_at(bytes, at)?;
    let left = bytes.get(at + before..)?;
    let length = left.first()?.leading_zeros() as usize + 1;
    let own = left.get(..length).filter(|_| length <= 8)?;
    let size = own.iter().fold(0_u64, |size, byte| (size << 8) | u64::from(*byte)) ^ (1 << (7 * length));
    Some(Head {
        id,
        length: before + length,
        // Ones alone say that nobody knew.
        size: (size != (1 << (7 * length)) - 1).then_some(size),
    })
}

/// An element with what is in it.
#[derive(Debug, Clone, Copy)]
struct Element<'a> {
    id: u32,
    data: &'a [u8],
}

/// The elements in some bytes.
fn elements(bytes: &[u8]) -> Vec<Element<'_>> {
    let (mut all, mut at) = (Vec::new(), 0);
    while at < bytes.len() && all.len() < 4_096 {
        let Some(head) = head_at(bytes, at) else { break };
        let begin = at + head.length;
        let rest = bytes.get(begin..).unwrap_or_default();
        let size = head
            .size
            .and_then(|size| usize::try_from(size).ok())
            .unwrap_or(usize::MAX);
        let data = rest.get(..size).unwrap_or(rest);
        all.push(Element { id: head.id, data });
        if head.size.is_none() {
            break;
        }
        at = begin + data.len();
    }
    all
}

impl Element<'_> {
    /// What is in it, as elements again.
    fn each(self) -> Vec<Self> {
        elements(self.data)
    }

    /// As a whole number. It is made of seven bytes at the most.
    fn uint(self) -> f64 {
        let own = self.data.get(..7).unwrap_or(self.data);
        nearest_f64(own.iter().fold(0_u64, |number, byte| (number << 8) | u64::from(*byte)))
    }

    /// The same for one that can be below zero.
    fn int(self) -> f64 {
        let own = self.data.get(..7).unwrap_or(self.data);
        let Some((first, rest)) = own.split_first() else {
            return 0.0;
        };
        let first = i64::from(first.cast_signed());
        nearest_f64(rest.iter().fold(first, |number, byte| (number << 8) | i64::from(*byte)))
    }

    /// A number with a fraction, in four bytes or in eight.
    fn float(self) -> f64 {
        let mut slice = Slice::new(self.data, 0);
        match self.data.len() {
            4 => slice.f32be(),
            8 => slice.f64be(),
            _ => 0.0,
        }
    }

    fn is_set(self) -> bool {
        self.code() == 1
    }

    fn code(self) -> u32 {
        saturating_u32(self.uint())
    }

    fn utf8(self) -> String {
        utf8(self.data)
    }

    fn ascii(self) -> String {
        ascii(self.data)
    }
}

/// Where each part of the file is.
type Places = BTreeMap<u32, f64>;

/// Reads the table that says where each part is, from `begin` on.
fn take_places(bytes: &[u8], begin: f64, places: &mut Places) {
    for seek in elements(bytes).into_iter().filter(|own| own.id == 0x4dbb) {
        let (mut id, mut place) = (0, None);
        for own in seek.each() {
            match own.id {
                0x53ab => id = own.code(),
                0x53ac => place = Some(own.uint()),
                _ => {}
            }
        }
        if let Some(place) = place.filter(|_| id != 0) {
            places.entry(id).or_insert(begin + place);
        }
    }
}

/// What is in the element at `offset`, when it has this number: `most` bytes of it at the most.
async fn data_at(source: &mut Source, offset: f64, id: u32, most: f64) -> Done<Option<Vec<u8>>> {
    let head = head_at(&source.read(offset, 16.0).await?, 0);
    let Some((length, size)) = head
        .filter(|head| head.id == id)
        .and_then(|head| Some((head.length, head.size?)))
    else {
        return Ok(None);
    };
    let data = source
        .read(offset + nearest_f64(length), nearest_f64(size).min(most))
        .await?;
    Ok(Some(data).filter(|data| !data.is_empty()))
}

/// Which track a number stands for.
#[derive(Debug, Clone, Copy)]
enum Which {
    Video(usize),
    Audio(usize),
    Subtitle(usize),
}

/// The tracks by the numbers that tags name them by.
type Numbers = BTreeMap<u64, Which>;

/// Reads such a file: only what its columns need when `is_quick`, and with its picture when that is wanted.
pub async fn parse(source: &mut Source, has_cover: bool, is_quick: bool) -> Done<Parsed> {
    let head = source.read(0.0, source.size.min(HEAD)).await?;
    let (mut kind, mut at) = ("matroska".to_owned(), 0);
    if let Some(first) = head_at(&head, 0).filter(|first| first.id == HEADER) {
        let rest = head.get(first.length..).unwrap_or_default();
        let size = first
            .size
            .and_then(|size| usize::try_from(size).ok())
            .unwrap_or(usize::MAX);
        let data = rest.get(..size).unwrap_or(rest);
        for own in elements(data).into_iter().filter(|own| own.id == 0x4282) {
            kind = own.ascii().to_lowercase();
        }
        at = first.length + data.len();
    }
    let format = if kind == "webm" { Format::WebM } else { Format::Matroska };
    let mut parsed = Parsed {
        container: Container {
            format,
            profile: Some(format.name().to_owned()),
            ..Container::default()
        },
        ..Parsed::default()
    };
    let Some(segment) = head_at(&head, at).filter(|segment| segment.id == SEGMENT) else {
        return Ok(parsed);
    };
    let begin = at + segment.length;
    let places = places_in(source, &head, begin, is_quick).await?;
    let mut numbers = Numbers::new();
    let place = |id: u32| places.get(&id).copied();
    if let Some(place) = place(INFO)
        && let Some(data) = data_at(source, place, INFO, 262_144.0).await?
    {
        info(&data, &mut parsed.container);
    }
    if let Some(place) = place(TRACKS)
        && let Some(data) = data_at(source, place, TRACKS, 4_194_304.0).await?
    {
        tracks(&data, &mut parsed, &mut numbers);
    }
    // They say how many bits each track has.
    let most = if is_quick { 131_072.0 } else { 2_097_152.0 };
    if let Some(place) = place(TAGS)
        && let Some(data) = data_at(source, place, TAGS, most).await?
    {
        tags(&data, &mut parsed, &numbers);
    }
    if !is_quick {
        if let Some(place) = place(CHAPTERS)
            && let Some(data) = data_at(source, place, CHAPTERS, 1_048_576.0).await?
        {
            parsed.chapters = chapters(&data);
        }
        if let Some(place) = place(ATTACHMENTS)
            && let Some(data) = data_at(source, place, ATTACHMENTS, 4_194_304.0).await?
        {
            attachments(&data, &mut parsed, has_cover);
        }
    }
    if let Some(duration) = parsed.container.duration.filter(|duration| *duration > 0.0) {
        parsed.container.bitrate = Some(js::round(source.size * 8.0 / duration));
    }
    Ok(parsed)
}

/// Where each part is: what the tables say, and what stands in `head` from `begin` on.
async fn places_in(source: &mut Source, head: &[u8], begin: usize, is_quick: bool) -> Done<Places> {
    let (mut places, mut seen) = (Places::new(), Vec::new());
    let (first, mut at) = (nearest_f64(begin), begin);
    while at + 4 <= head.len() {
        let Some(own) = head_at(head, at).filter(|own| own.id != CLUSTER) else {
            break;
        };
        let data = at + own.length;
        let end = own.size.and_then(|size| data.checked_add(usize::try_from(size).ok()?));
        let whole = head.get(data..end.unwrap_or(head.len()));
        match (own.id, whole) {
            (SEEK_HEAD, Some(whole)) => {
                seen.push(nearest_f64(at));
                take_places(whole, first, &mut places);
            }
            (INFO | TRACKS | CHAPTERS | TAGS | ATTACHMENTS, _) => {
                places.entry(own.id).or_insert_with(|| nearest_f64(at));
            }
            _ => {}
        }
        match end {
            Some(end) => at = end,
            None => break,
        }
    }
    // A second table stands at the end often, with the places of the chapters and the tags.
    if let Some(second) = places
        .get(&SEEK_HEAD)
        .copied()
        .filter(|second| !is_quick && !seen.contains(second))
        && let Some(data) = data_at(source, second, SEEK_HEAD, HEAD).await?
    {
        take_places(&data, first, &mut places);
    }
    Ok(places)
}

fn info(bytes: &[u8], container: &mut Container) {
    /// The first moment of 2001, from which its times count.
    const BEGIN: f64 = 978_307_200_000.0;
    let (mut scale, mut duration) = (1_000_000.0, 0.0);
    for own in elements(bytes) {
        match own.id {
            0x2a_d7b1 => scale = unless_zero(own.uint()).unwrap_or(1_000_000.0),
            0x4489 => duration = own.float(),
            0x4d80 => container.muxing_app = Some(own.utf8()),
            0x5741 => container.writing_app = Some(own.utf8()),
            0x7ba9 => container.title = Some(own.utf8()),
            0x4461 => {
                let date = (BEGIN + own.int() / 1_000_000.0).trunc();
                container.created = (0.0..4_133_980_800_000.0)
                    .contains(&date)
                    .then_some(date)
                    .or(container.created);
            }
            _ => {}
        }
    }
    if duration > 0.0 {
        container.duration = Some(duration * scale / 1_000_000_000.0);
    }
}

/// What is said of a track, whatever it is.
#[derive(Default)]
struct About<'a> {
    number: f64,
    uid: f64,
    kind: u32,
    sign: String,
    name: Option<String>,
    private: &'a [u8],
    /// How many nanoseconds a picture stays.
    step: f64,
    language: Option<String>,
    tag: Option<String>,
    title: Option<String>,
    flags: Flags,
    video: Option<&'a [u8]>,
    audio: &'a [u8],
    vision: Option<&'a [u8]>,
}

impl<'a> About<'a> {
    fn read(entry: Element<'a>) -> Self {
        let mut about = Self {
            flags: Flags {
                is_enabled: Some(true),
                is_default: Some(true),
                ..Flags::default()
            },
            ..Self::default()
        };
        for own in entry.each() {
            match own.id {
                0xd7 => about.number = own.uint(),
                0x73c5 => about.uid = own.uint(),
                0x83 => about.kind = own.code(),
                0x86 => about.sign = own.ascii(),
                0x25_8688 => about.name = Some(own.utf8()),
                0x63a2 => about.private = own.data,
                0x23_e383 => about.step = own.uint(),
                0x22_b59c => about.language = normalized(&own.ascii()),
                0x22_b59d => about.tag = normalized(&own.ascii()),
                0x536e => about.title = Some(own.utf8()),
                0x88 => about.flags.is_default = Some(own.is_set()),
                0x55aa => about.flags.is_forced = Some(own.is_set()),
                0xb9 => about.flags.is_enabled = Some(own.is_set()),
                0x55ab => about.flags.is_for_deaf = Some(own.is_set()),
                0x55ac => about.flags.is_for_blind = Some(own.is_set()),
                0x55ae => about.flags.is_original = Some(own.is_set()),
                0x55af => about.flags.is_commentary = Some(own.is_set()),
                0xe0 => about.video = Some(own.data),
                0xe1 => about.audio = own.data,
                0x41e4 => {
                    let (mut kind, mut data) = (0, None);
                    for more in own.each() {
                        match more.id {
                            0x41e7 => kind = more.code(),
                            0x41ed => data = Some(more.data),
                            _ => {}
                        }
                    }
                    // "dvcC" and "dvvC": Dolby Vision.
                    if matches!(kind, 0x6476_6343 | 0x6476_7643) {
                        about.vision = data.or(about.vision);
                    }
                }
                _ => {}
            }
        }
        about.language = about.tag.take().or_else(|| about.language.take());
        about
    }
}

fn tracks(bytes: &[u8], parsed: &mut Parsed, numbers: &mut Numbers) {
    for entry in elements(bytes).into_iter().filter(|own| own.id == 0xae) {
        let about = About::read(entry);
        let which = if about.kind == 1 {
            parsed.video.push(video_of(&about, parsed.video.len() + 1));
            Which::Video(parsed.video.len() - 1)
        } else if about.kind == 2 {
            parsed.audio.push(audio_of(&about, parsed.audio.len() + 1));
            Which::Audio(parsed.audio.len() - 1)
        } else if about.kind == 17 {
            parsed.subtitles.push(SubtitleTrack {
                index: parsed.subtitles.len() + 1,
                id: Some(about.number),
                format: codec_name(&SUBTITLES, &about.sign, about.name.as_ref()),
                codec_id: Some(about.sign),
                language: about.language,
                title: about.title,
                frame_count: None,
                flags: about.flags,
            });
            Which::Subtitle(parsed.subtitles.len() - 1)
        } else {
            continue;
        };
        if about.uid != 0.0 {
            numbers.insert(about.uid.to_bits(), which);
        }
    }
}

fn video_of(about: &About<'_>, index: usize) -> VideoTrack {
    let mut video = VideoTrack {
        index,
        id: Some(about.number),
        codec: codec_name(&VIDEO, &about.sign, about.name.as_ref()),
        codec_id: Some(about.sign.clone()),
        fps: (about.step > 0.0).then_some(1_000_000_000.0 / about.step),
        language: about.language.clone(),
        title: about.title.clone(),
        flags: about.flags,
        ..VideoTrack::default()
    };
    if let Some(data) = about.video {
        let (mut unit, mut wide, mut high) = (0.0, 0.0, 0.0);
        for own in elements(data) {
            match own.id {
                0xb0 => video.width = own.uint(),
                0xba => video.height = own.uint(),
                0x54b0 => wide = own.uint(),
                0x54ba => high = own.uint(),
                0x54b2 => unit = own.uint(),
                0x9a => match own.code() {
                    1 => video.scan = Some(Scan::Interlaced),
                    2 => video.scan = Some(Scan::Progressive),
                    _ => {}
                },
                0x55b0 => colors(own, &mut video),
                _ => {}
            }
        }
        let has_own = unit == 0.0 && wide > 0.0 && high > 0.0;
        video.display_width = Some(if has_own { wide } else { video.width });
        video.display_height = Some(if has_own { high } else { video.height });
    }
    let private = Some(about.private).filter(|private| !private.is_empty());
    let config = match about.sign.as_str() {
        "V_MPEG4/ISO/AVC" => private.and_then(codecs::avc),
        "V_MPEGH/ISO/HEVC" => private.and_then(codecs::hevc),
        "V_AV1" => private.and_then(codecs::av1),
        "V_VP9" => private.map(codecs::vp9_in_matroska),
        _ => None,
    };
    if let Some(config) = config {
        // What the container says of the colors goes before what the codec does.
        video.profile = config.profile;
        video.level = config.level;
        video.tier = config.tier;
        video.bit_depth = video.bit_depth.or(config.bit_depth);
        video.chroma = video.chroma.or_else(|| config.chroma.map(str::to_owned));
        video.scan = video.scan.or(config.scan);
        video.ref_frames = config.ref_frames;
        video.primaries = video.primaries.or(config.primaries);
        video.transfer = video.transfer.or(config.transfer);
        video.matrix = video.matrix.or(config.matrix);
        video.range = video.range.or(config.range);
        video.hdr = video.hdr.or_else(|| config.hdr.map(str::to_owned));
    }
    if let Some(vision) = about.vision.and_then(codecs::dolby_vision) {
        video.hdr = Some(vision.label.clone());
        video.dolby_vision = Some(vision);
    }
    video.dar = video
        .display_width
        .zip(video.display_height)
        .and_then(|(wide, high)| aspect_of(wide, high));
    video
}

fn colors(element: Element<'_>, video: &mut VideoTrack) {
    let (mut across, mut down) = (None, None);
    for own in element.each() {
        match own.id {
            0x55b1 => video.matrix = matrix_of(own.code()),
            0x55b2 => {
                let depth = Some(own.uint()).filter(|bits| (8.0..=16.0).contains(bits));
                video.bit_depth = depth.or(video.bit_depth);
            }
            0x55b3 => across = Some(own.code()),
            0x55b4 => down = Some(own.code()),
            0x55b9 => match own.code() {
                1 => video.range = Some(Range::Limited),
                2 => video.range = Some(Range::Full),
                _ => {}
            },
            0x55ba => {
                video.transfer = transfer_of(own.code());
                let hdr = hdr_of(Some(own.code()), video.transfer);
                video.hdr = hdr.map(str::to_owned).or_else(|| video.hdr.take());
            }
            0x55bb => video.primaries = primaries_of(own.code()),
            0x55bc => video.max_cll = unless_zero(own.uint()).or(video.max_cll),
            0x55bd => video.max_fall = unless_zero(own.uint()).or(video.max_fall),
            0x55d0 => {
                let (mut brightest, mut darkest) = (0.0, 0.0);
                for more in own.each() {
                    match more.id {
                        0x55d9 => brightest = more.float(),
                        0x55da => darkest = more.float(),
                        _ => {}
                    }
                }
                if brightest > 0.0 {
                    video.mastering = Some(Mastering {
                        brightest: Some(brightest),
                        darkest: Some(darkest),
                        primaries: None,
                    });
                }
            }
            _ => {}
        }
    }
    let chroma = match (across, down) {
        (Some(1), Some(1)) => "4:2:0",
        (Some(1), Some(0)) => "4:2:2",
        (Some(0), Some(0)) => "4:4:4",
        _ => return,
    };
    video.chroma = Some(chroma.to_owned());
}

fn audio_of(about: &About<'_>, index: usize) -> AudioTrack {
    let (mut rate, mut output, mut channels, mut depth) = (8_000.0, 0.0, 1.0, 0.0);
    for own in elements(about.audio) {
        match own.id {
            0xb5 => rate = js::round(own.float()),
            0x78b5 => output = js::round(own.float()),
            0x9f => channels = own.uint(),
            0x6264 => depth = own.uint(),
            _ => {}
        }
    }
    let sign = about.sign.as_str();
    let is_lossless = matches!(sign, "A_FLAC" | "A_TRUEHD" | "A_ALAC" | "A_DTS/LOSSLESS") || sign.starts_with("A_PCM");
    let has_depth = is_lossless || sign.starts_with("A_DTS") || sign == "A_WAVPACK4";
    let mut audio = AudioTrack {
        index,
        id: Some(about.number),
        codec: codec_name(&AUDIO, sign, about.name.as_ref()),
        codec_id: Some(sign.to_owned()),
        channels: unless_zero(channels),
        sample_rate: unless_zero(output).or_else(|| unless_zero(rate)),
        bit_depth: unless_zero(depth).filter(|_| has_depth),
        bitrate_mode: is_lossless.then_some(BitrateMode::Lossless),
        language: about.language.clone(),
        title: about.title.clone(),
        flags: about.flags,
        ..AudioTrack::default()
    };
    take_private(&mut audio, sign, about.private);
    audio.layout = layout_of(audio.channels);
    // Nothing else says it in this container.
    let hint = format!(
        "{} {}",
        about.title.as_deref().unwrap_or_default(),
        about.name.as_deref().unwrap_or_default()
    );
    if has_word(&hint, &["atmos"]) {
        audio.spatial = Some("Dolby Atmos".into());
    } else if has_word(&hint, &["dtsx", "dts:x", "dts x", "dts-x"]) {
        audio.spatial = Some("DTS:X".into());
    }
    audio
}

/// What is kept for the decoder says more about a sound.
fn take_private(audio: &mut AudioTrack, sign: &str, private: &[u8]) {
    match sign {
        "A_AAC/MPEG4/LC/SBR" => audio.profile = Some("HE-AAC (SBR)".into()),
        _ if sign.starts_with("A_AAC") => {
            if let Some(config) = codecs::aac(private) {
                audio.profile = config.profile;
                audio.sample_rate = config.sample_rate.or(audio.sample_rate);
                audio.channels = config.channels.or(audio.channels);
            }
        }
        "A_OPUS" if !private.is_empty() => {
            let config = codecs::opus(private, false);
            audio.channels = config.channels.or(audio.channels);
            audio.sample_rate = config.sample_rate.or(audio.sample_rate);
        }
        "A_VORBIS" => {
            let mut begins = private.windows(7);
            if let Some(at) = begins.position(|own| own == b"\x01vorbis") {
                audio.bitrate = codecs::vorbis(private.get(at..).unwrap_or_default()).bitrate;
            }
        }
        "A_FLAC" if private.len() >= 42 => {
            let packed = Slice::new(private, 18).u32be();
            audio.sample_rate = unless_zero((packed >> 12).into()).or(audio.sample_rate);
            audio.channels = Some(f64::from(((packed >> 9) & 7) + 1));
            audio.bit_depth = Some(f64::from(((packed >> 4) & 0x1f) + 1));
        }
        _ => {}
    }
}

/// The chapters of the first edition that has any.
fn chapters(bytes: &[u8]) -> Vec<Chapter> {
    let editions = elements(bytes).into_iter().filter(|own| own.id == 0x45b9);
    let mut all = editions
        .map(|edition| {
            let mut all = Vec::new();
            for atom in edition.each().into_iter().filter(|own| own.id == 0xb6) {
                all.extend(chapter_of(atom, all.len() + 1));
            }
            all
        })
        .find(|all| !all.is_empty())
        .unwrap_or_default();
    let starts: Vec<f64> = all.iter().skip(1).map(|chapter| chapter.start).collect();
    for (chapter, next) in all.iter_mut().zip(starts) {
        chapter.end = chapter.end.or(Some(next));
    }
    all
}

fn chapter_of(atom: Element<'_>, index: usize) -> Option<Chapter> {
    let (mut start, mut end, mut title, mut language) = (None, None, None::<String>, None);
    for own in atom.each() {
        match own.id {
            0x91 => start = Some(own.uint() / 1_000_000_000.0),
            0x92 => end = Some(own.uint() / 1_000_000_000.0),
            0x80 if title.as_ref().is_none_or(String::is_empty) => {
                for more in own.each() {
                    match more.id {
                        0x85 => title = Some(more.utf8()),
                        0x437c | 0x437d => language = normalized(&more.ascii()),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    start.map(|start| Chapter {
        index,
        start,
        end,
        title,
        language,
    })
}

/// How many seconds "01:02:03.5" is.
fn seconds_of(text: &str) -> Option<f64> {
    let text = trimmed(text);
    let mut parts = text.split(':');
    let (hours, minutes, seconds) = (parts.next()?, parts.next()?, parts.next()?);
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let (whole, fraction) = seconds.split_once('.').unwrap_or((seconds, "0"));
    let is_time = [hours, minutes, whole, fraction].iter().all(|part| is_digits(part)) && parts.next().is_none();
    is_time.then(|| js::number(hours) * 3_600.0 + js::number(minutes) * 60.0 + js::number(seconds))
}

/// Keeps a number where there is none yet.
fn keep(own: &mut Option<f64>, number: f64) {
    if number > 0.0 && own.is_none_or(|own| own == 0.0) {
        *own = Some(number);
    }
}

fn tags(bytes: &[u8], parsed: &mut Parsed, numbers: &Numbers) {
    for own in elements(bytes).into_iter().filter(|own| own.id == 0x7373) {
        let (mut targets, mut pairs) = (Vec::new(), Vec::new());
        for part in own.each() {
            if part.id == 0x63c0 {
                let uids = part.each().into_iter().filter(|own| own.id == 0x63c5);
                targets.extend(uids.map(|own| own.uint().to_bits()));
            } else if part.id == 0x67c8 {
                let (mut key, mut value) = (String::new(), String::new());
                for more in part.each() {
                    match more.id {
                        0x45a3 => key = more.utf8(),
                        0x4487 => value = more.utf8(),
                        _ => {}
                    }
                }
                if !key.is_empty() && !value.is_empty() {
                    pairs.push((key, value));
                }
            }
        }
        if targets.is_empty() {
            let own = pairs.into_iter().filter(|(key, _)| !key.starts_with("_STATISTICS"));
            parsed.tags.extend(own.map(|(key, value)| Tag {
                scope: Scope::General,
                key,
                value,
            }));
            continue;
        }
        for which in targets.iter().filter_map(|target| numbers.get(target)) {
            for (key, value) in &pairs {
                track_tag(parsed, *which, key, value);
            }
        }
    }
}

/// What is said of a track: how large it is and how long, or something for the person.
fn track_tag(parsed: &mut Parsed, which: Which, key: &str, value: &str) {
    let upper = key.to_uppercase();
    // A language can stand behind it.
    let plain = upper.split_once('-').map_or(upper.as_str(), |(plain, _)| plain);
    let (mut video, mut audio) = match which {
        Which::Video(at) => (parsed.video.get_mut(at), None),
        Which::Audio(at) => (None, parsed.audio.get_mut(at)),
        Which::Subtitle(_) => (None, None),
    };
    match plain {
        "BPS" | "NUMBER_OF_BYTES" | "DURATION" => {
            let number = if plain == "DURATION" {
                seconds_of(value).unwrap_or(0.0)
            } else {
                js::number(value)
            };
            let own = match (&mut video, &mut audio, plain) {
                (Some(video), _, "BPS") => &mut video.bitrate,
                (Some(video), _, "DURATION") => &mut video.duration,
                (Some(video), ..) => &mut video.stream_bytes,
                (_, Some(audio), "BPS") => &mut audio.bitrate,
                (_, Some(audio), "DURATION") => &mut audio.duration,
                (_, Some(audio), _) => &mut audio.stream_bytes,
                _ => return,
            };
            keep(own, number);
            return;
        }
        "NUMBER_OF_FRAMES" => {
            let own = match which {
                Which::Video(_) => video.map(|video| &mut video.frame_count),
                Which::Subtitle(at) => parsed.subtitles.get_mut(at).map(|own| &mut own.frame_count),
                Which::Audio(_) => None,
            };
            if let Some(own) = own {
                keep(own, js::number(value));
            }
            return;
        }
        _ => {}
    }
    if upper == "ENCODER" {
        let encoder = match (video, audio) {
            (Some(video), _) => Some(&mut video.encoder),
            (_, Some(audio)) => Some(&mut audio.encoder),
            _ => None,
        };
        if let Some(encoder) = encoder.filter(|encoder| encoder.is_none()) {
            *encoder = Some(value.to_owned());
            return;
        }
    }
    if !upper.starts_with("_STATISTICS") {
        parsed.tags.push(Tag {
            scope: match which {
                Which::Video(_) => Scope::Video,
                Which::Audio(_) => Scope::Audio,
                Which::Subtitle(_) => Scope::Subtitle,
            },
            key: key.to_owned(),
            value: value.to_owned(),
        });
    }
}

fn attachments(bytes: &[u8], parsed: &mut Parsed, has_cover: bool) {
    for file in elements(bytes).into_iter().filter(|own| own.id == 0x61a7) {
        let (mut name, mut mime, mut description, mut data) = (String::new(), None::<String>, None, &[][..]);
        for own in file.each() {
            match own.id {
                0x466e => name = own.utf8(),
                0x4660 => mime = Some(own.ascii()),
                0x467e => description = Some(own.utf8()),
                0x465c => data = own.data,
                _ => {}
            }
        }
        let lower = name.to_lowercase();
        let is_picture = mime.as_ref().is_some_and(|mime| {
            ["image/jpeg", "image/png", "image/webp"]
                .iter()
                .any(|kind| mime.eq_ignore_ascii_case(kind))
        });
        let is_cover = ["cover", "poster", "thumb", "folder"]
            .iter()
            .any(|word| lower.contains(word));
        if has_cover && parsed.cover.is_none() && (1..=2 << 20).contains(&data.len()) && is_picture && is_cover {
            parsed.cover = Some(Cover {
                mime: mime.clone().unwrap_or_default(),
                bytes: data.into(),
                description: Some(name.clone()),
            });
        }
        if !name.is_empty() || !data.is_empty() {
            parsed.attachments.push(Attachment {
                name: if name.is_empty() { "attachment".into() } else { name },
                mime,
                size: nearest_f64(data.len()),
                description,
            });
        }
    }
}
