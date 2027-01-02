//! MP4 and what is built like it: M4V, MOV, M4A, M4B, 3GP, 3G2 and F4V. All of it is boxes in boxes.

use super::codecs::{
    self, AudioConfig, VideoConfig, aspect_of, hdr_of, layout_of, matrix_of, primaries_of, transfer_of,
};
use super::languages::{normalized, unpacked};
use super::reader::{Slice, Source, latin1, utf8};
use super::types::{
    AudioTrack, BitrateMode, Chapter, Cover, Flags, Format, FpsMode, Mastering, Place, Range, Scope, SubtitleTrack,
    Tag, VideoTrack,
};
use super::{Parsed, unless_empty, unless_zero};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::trimmed;
use std::collections::HashSet;

/// The most that is read of what is said of the tracks.
const MOST_MOOV: f64 = 12.0 * 1024.0 * 1024.0;

/// How many samples of a track are looked at for its chapters.
const MOST_SAMPLES: usize = 200;

/// The name of a box.
type Name = [u8; 4];

/// A box, by where it is.
#[derive(Debug, Clone, Copy)]
struct Bounds {
    name: Name,
    data: usize,
    end: usize,
}

impl Bounds {
    /// What is in it.
    fn of(self, bytes: &[u8]) -> &[u8] {
        bytes.get(self.data..self.end).unwrap_or_default()
    }

    const fn len(self) -> usize {
        self.end - self.data
    }
}

/// A name as text.
fn text_of(name: Name) -> String {
    name.iter().copied().map(char::from).collect()
}

fn named(names: &[(&[u8; 4], &'static str)], name: Name) -> Option<&'static str> {
    names.iter().find(|(own, _)| **own == name).map(|(_, text)| *text)
}

const VIDEO: [(&[u8; 4], &str); 23] = [
    (b"avc1", "H.264 / AVC"),
    (b"avc3", "H.264 / AVC"),
    (b"hvc1", "H.265 / HEVC"),
    (b"hev1", "H.265 / HEVC"),
    (b"dvh1", "H.265 / HEVC (Dolby Vision)"),
    (b"dvhe", "H.265 / HEVC (Dolby Vision)"),
    (b"av01", "AV1"),
    (b"vp09", "VP9"),
    (b"vp08", "VP8"),
    (b"mp4v", "MPEG-4 Visual"),
    (b"apch", "Apple ProRes 422 HQ"),
    (b"apcn", "Apple ProRes 422"),
    (b"apcs", "Apple ProRes 422 LT"),
    (b"apco", "Apple ProRes 422 Proxy"),
    (b"ap4h", "Apple ProRes 4444"),
    (b"ap4x", "Apple ProRes 4444 XQ"),
    (b"AVdn", "Avid DNxHD / DNxHR"),
    (b"mjpa", "Motion JPEG"),
    (b"mjpb", "Motion JPEG"),
    (b"jpeg", "Motion JPEG"),
    (b"mjp2", "JPEG 2000"),
    (b"icod", "Apple Intermediate"),
    (b"theo", "Theora"),
];

const AUDIO: [(&[u8; 4], &str); 25] = [
    (b"mp4a", "AAC"),
    (b"ac-3", "AC-3"),
    (b"ec-3", "E-AC-3"),
    (b"mlpa", "Dolby TrueHD"),
    (b"dtsc", "DTS"),
    (b"dtsh", "DTS-HD"),
    (b"dtsl", "DTS-HD MA"),
    (b"dtse", "DTS Express"),
    (b"dtsx", "DTS:X"),
    (b"alac", "ALAC"),
    (b"Opus", "Opus"),
    (b"fLaC", "FLAC"),
    (b"lpcm", "PCM"),
    (b"sowt", "PCM (Little-Endian)"),
    (b"twos", "PCM (Big-Endian)"),
    (b"fl32", "PCM (32-bit Float)"),
    (b"fl64", "PCM (64-bit Float)"),
    (b"in24", "PCM (24-bit)"),
    (b"in32", "PCM (32-bit)"),
    (b"raw ", "PCM (Unsigned 8-bit)"),
    (b"ulaw", "G.711 μ-law"),
    (b"alaw", "G.711 A-law"),
    (b"samr", "AMR-NB"),
    (b"sawb", "AMR-WB"),
    (b".mp3", "MP3"),
];

const SUBTITLES: [(&[u8; 4], &str); 8] = [
    (b"tx3g", "Timed Text (TX3G)"),
    (b"text", "QuickTime Text"),
    (b"wvtt", "WebVTT"),
    (b"stpp", "TTML / IMSC"),
    (b"c608", "CEA-608"),
    (b"c708", "CEA-708"),
    (b"mp4s", "VobSub"),
    (b"sbtl", "Timed Text"),
];

const TAGS: [(&[u8; 4], &str); 18] = [
    (b"\xa9nam", "Title"),
    (b"\xa9ART", "Artist"),
    (b"aART", "Album Artist"),
    (b"\xa9alb", "Album"),
    (b"\xa9day", "Year"),
    (b"\xa9gen", "Genre"),
    (b"\xa9too", "Encoder"),
    (b"\xa9cmt", "Comment"),
    (b"\xa9wrt", "Composer"),
    (b"\xa9grp", "Grouping"),
    (b"desc", "Description"),
    (b"ldes", "Long Description"),
    (b"cprt", "Copyright"),
    (b"tvsh", "Show"),
    (b"tven", "Episode ID"),
    (b"tvnn", "Network"),
    (b"\xa9xyz", "GPS"),
    (b"purd", "Purchase Date"),
];

const BRANDS: [(&[u8; 4], &str); 14] = [
    (b"isom", "ISO Base Media"),
    (b"iso2", "ISO Base Media v2"),
    (b"mp41", "MP4 v1"),
    (b"mp42", "MP4 v2"),
    (b"qt  ", "QuickTime"),
    (b"M4V ", "Apple M4V"),
    (b"M4A ", "Apple M4A"),
    (b"M4B ", "Apple Audiobook"),
    (b"3gp4", "3GPP"),
    (b"3gp5", "3GPP"),
    (b"3gp6", "3GPP"),
    (b"3g2a", "3GPP2"),
    (b"dash", "MPEG-DASH"),
    (b"av01", "AV1"),
];

/// The header of a box: its name, how long all of it is, and how much of that the header takes.
fn header(bytes: &[u8], at: usize, left: f64) -> (Name, f64, usize) {
    let mut slice = Slice::new(bytes, at);
    let size = slice.u32be();
    let name = slice.name();
    match size {
        1 if slice.has(8) => (name, slice.u64be(), 16),
        0 => (name, left, 8),
        size => (name, size.into(), 8),
    }
}

/// The boxes in `bytes`, from one place to another.
fn boxes(bytes: &[u8], from: usize, to: usize) -> Vec<Bounds> {
    let (mut all, mut at, end) = (Vec::new(), from, to.min(bytes.len()));
    let within = bytes.get(..end).unwrap_or_default();
    while at + 8 <= end && all.len() < 512 {
        let (name, size, head) = header(within, at, nearest_f64(end - at));
        let size = saturating_usize(size);
        if size < head || size > end - at {
            break;
        }
        all.push(Bounds {
            name,
            data: at + head,
            end: at + size,
        });
        at += size;
    }
    all
}

/// All boxes in some bytes.
fn boxes_in(bytes: &[u8]) -> Vec<Bounds> {
    boxes(bytes, 0, bytes.len())
}

fn found(all: &[Bounds], name: Name) -> Option<Bounds> {
    all.iter().copied().find(|own| own.name == name)
}

/// Where the parts of the file are that matter here.
#[derive(Default)]
struct Layout {
    brand: Name,
    brands: Vec<String>,
    moov: Option<(f64, f64)>,
    media: Option<f64>,
}

/// Goes from one box to the next. What is in the largest, the pictures and the sound, is passed over.
async fn layout_in(source: &mut Source) -> Done<Layout> {
    let (mut layout, mut at) = (Layout::default(), 0.0);
    for _ in 0..512 {
        if at + 8.0 > source.size {
            break;
        }
        let bytes = source.read(at, 16.0).await?;
        if bytes.len() < 8 {
            break;
        }
        let (name, size, head) = header(&bytes, 0, source.size - at);
        let head = nearest_f64(head);
        if size < head || at + size > source.size + 4.0 {
            break;
        }
        match &name {
            b"ftyp" => {
                let bytes = source.read(at + head, (size - head).min(256.0)).await?;
                if let Some((brand, rest)) = bytes.split_first_chunk() {
                    layout.brand = *brand;
                    layout.brands.push(trimmed(&text_of(*brand)).to_owned());
                    let (others, _) = rest.get(4..).unwrap_or_default().as_chunks();
                    for other in others {
                        let other = trimmed(&text_of(*other)).to_owned();
                        if !other.is_empty() && !layout.brands.contains(&other) {
                            layout.brands.push(other);
                        }
                    }
                }
            }
            b"moov" => layout.moov = Some((at, size)),
            b"mdat" if layout.media.is_none() => layout.media = Some(at),
            _ => {}
        }
        at += size;
        if layout.moov.is_some() && layout.media.is_some() {
            break;
        }
    }
    Ok(layout)
}

/// Reads such a file, with its picture when that is wanted.
pub async fn parse(source: &mut Source, has_cover: bool) -> Done<Parsed> {
    let layout = layout_in(source).await?;
    let mut parsed = Parsed::default();
    let container = &mut parsed.container;
    container.format = if layout.brand == *b"qt  " {
        Format::QuickTime
    } else {
        Format::Mp4
    };
    let brand = trimmed(&text_of(layout.brand)).to_owned();
    container.profile = named(&BRANDS, layout.brand)
        .map(str::to_owned)
        .or_else(|| unless_empty(brand));
    if layout.brand == [0; 4] {
        container.profile = None;
    }
    container.brands = Some(layout.brands).filter(|brands| !brands.is_empty());
    container.is_fast = layout.moov.zip(layout.media).map(|((moov, _), media)| moov < media);
    let Some((at, size)) = layout.moov.filter(|(_, size)| *size > 8.0) else {
        return Ok(parsed);
    };
    let bytes = source.read(at, size.min(MOST_MOOV)).await?;
    if bytes.len() < 16 {
        return Ok(parsed);
    }
    let head = if Slice::new(&bytes, 0).u32be() == 1 { 16 } else { 8 };
    let all = boxes(&bytes, head, bytes.len());
    let mut timescale = 1_000.0;
    for part in &all {
        match &part.name {
            b"mvhd" => {
                let movie = Movie::read(part.of(&bytes));
                timescale = if movie.timescale == 0.0 {
                    1_000.0
                } else {
                    movie.timescale
                };
                parsed.container.duration = movie.duration.or(parsed.container.duration);
                parsed.container.created = movie.created.or(parsed.container.created);
            }
            b"udta" => user_data(part.of(&bytes), &mut parsed, has_cover),
            b"meta" => meta(part.of(&bytes), &mut parsed, has_cover),
            _ => {}
        }
    }
    let tracks = all.iter().filter(|part| part.name == *b"trak");
    let tracks: Vec<Track> = tracks
        .filter_map(|part| Track::read(part.of(&bytes), timescale))
        .collect();
    // QuickTime has its chapters in a track of texts, to which the others point.
    let of_chapters: HashSet<u32> = tracks.iter().flat_map(|track| track.chapters.iter().copied()).collect();
    for track in tracks {
        if track.id.is_some_and(|id| of_chapters.contains(&id)) {
            if parsed.chapters.is_empty() && !track.texts.is_empty() {
                parsed.chapters = chapters_of(source, &track).await?;
            }
            continue;
        }
        match track.kind {
            Kind::Video(video) => parsed.video.push(VideoTrack {
                index: parsed.video.len() + 1,
                ..*video
            }),
            Kind::Audio(audio) => parsed.audio.push(AudioTrack {
                index: parsed.audio.len() + 1,
                ..*audio
            }),
            Kind::Subtitle(subtitle) => parsed.subtitles.push(SubtitleTrack {
                index: parsed.subtitles.len() + 1,
                ..*subtitle
            }),
        }
    }
    let Parsed { container, tags, .. } = &mut parsed;
    if let Some(duration) = container.duration.filter(|duration| *duration > 0.0) {
        container.bitrate = Some(js::round(source.size * 8.0 / duration));
    }
    for tag in tags {
        match tag.key.as_str() {
            "Encoder" if container.writing_app.is_none() => container.writing_app = Some(tag.value.clone()),
            "Title" if container.title.is_none() => container.title = Some(tag.value.clone()),
            _ => {}
        }
    }
    Ok(parsed)
}

/// A time as a Mac has it, in seconds since 1904, in milliseconds since 1970. Before 1971 and after 2100 it is none.
fn mac_date(seconds: f64) -> Option<f64> {
    const BEGIN: f64 = 2_082_844_800.0;
    let milliseconds = (seconds - BEGIN) * 1_000.0;
    (31_536_000_000.0..4_133_980_800_000.0)
        .contains(&milliseconds)
        .then_some(milliseconds)
}

/// What is said of the film as a whole.
struct Movie {
    timescale: f64,
    duration: Option<f64>,
    created: Option<f64>,
}

impl Movie {
    fn read(bytes: &[u8]) -> Self {
        let mut slice = Slice::new(bytes, 0);
        let (mut created, mut timescale, mut duration) = (0.0, 1_000.0, 0.0);
        if slice.has(20) {
            let version = slice.u8();
            slice.skip(3);
            if version == 1 && slice.has(28) {
                created = slice.u64be();
                slice.skip(8);
                timescale = slice.u32be().into();
                duration = slice.u64be();
            } else {
                created = slice.u32be().into();
                slice.skip(4);
                timescale = slice.u32be().into();
                duration = slice.u32be().into();
            }
        }
        Self {
            timescale,
            duration: (timescale > 0.0 && duration > 0.0).then_some(duration / timescale),
            created: mac_date(created),
        }
    }
}

/// What a track is.
enum Kind {
    Video(Box<VideoTrack>),
    Audio(Box<AudioTrack>),
    Subtitle(Box<SubtitleTrack>),
}

/// A track.
struct Track {
    id: Option<u32>,
    kind: Kind,
    /// The numbers of the tracks that have its chapters.
    chapters: Vec<u32>,
    /// Where its texts are, how long each is, and when.
    texts: Vec<(f64, f64, f64)>,
}

/// What a track says of itself, whatever it is.
struct About {
    id: Option<u32>,
    width: f64,
    height: f64,
    rotation: f64,
    duration: f64,
    bitrate: Option<f64>,
    bytes: Option<f64>,
    language: Option<String>,
    title: Option<String>,
    flags: Flags,
}

/// What stands around the media of a track.
struct Frame {
    head: Option<Head>,
    chapters: Vec<u32>,
    name: Option<String>,
}

impl Frame {
    fn read(bytes: &[u8], parts: &[Bounds], timescale: f64) -> Self {
        let (mut head, mut chapters, mut name) = (None, Vec::new(), None);
        for part in parts {
            let within = |name: Name| {
                let own = boxes(bytes, part.data, part.end);
                own.into_iter().filter(move |own| own.name == name)
            };
            match &part.name {
                b"tkhd" => head = Some(Head::read(part.of(bytes), timescale)),
                b"tref" => {
                    for own in within(*b"chap") {
                        let (numbers, _) = own.of(bytes).as_chunks();
                        chapters.extend(numbers.iter().map(|number| u32::from_be_bytes(*number)));
                    }
                }
                b"udta" => {
                    for own in within(*b"name") {
                        name = unless_empty(utf8(own.of(bytes))).or(name);
                    }
                }
                _ => {}
            }
        }
        Self { head, chapters, name }
    }
}

/// What the media of a track say of themselves.
#[derive(Default)]
struct Media {
    timescale: f64,
    duration: f64,
    language: Option<String>,
    /// What is to be done with them: "vide", "soun".
    handler: Name,
    name: Option<String>,
}

impl Media {
    fn read(bytes: &[u8], parts: &[Bounds]) -> Self {
        let mut media = Self::default();
        for part in parts {
            match &part.name {
                b"mdhd" => (media.timescale, media.duration, media.language) = media_head(part.of(bytes)),
                b"elng" => {
                    let language = utf8(bytes.get(part.data + 4..part.end).unwrap_or_default());
                    media.language = normalized(&language).or_else(|| media.language.take());
                }
                b"hdlr" => {
                    let rest = bytes.get(part.data..).unwrap_or_default();
                    if let Some(own) = rest.get(8..12) {
                        media.handler.copy_from_slice(own);
                        let name = utf8(bytes.get(part.data + 24..part.end).unwrap_or_default());
                        let name = unless_empty(name.trim_start_matches('\0').to_owned());
                        let name = name.filter(|name| !is_usual(name));
                        media.name = name.or_else(|| media.name.take());
                    }
                }
                _ => {}
            }
        }
        media
    }
}

impl Track {
    fn read(bytes: &[u8], timescale: f64) -> Option<Self> {
        let all = boxes_in(bytes);
        let Frame { head, chapters, name } = Frame::read(bytes, &all, timescale);
        let media = found(&all, *b"mdia")?;
        let parts = boxes(bytes, media.data, media.end);
        let media = Media::read(bytes, &parts);
        let info = found(&parts, *b"minf")?;
        let table = found(&boxes(bytes, info.data, info.end), *b"stbl")?;
        let table = boxes(bytes, table.data, table.end);
        let times = found(&table, *b"stts").and_then(|part| Times::read(part.of(bytes), media.timescale));
        let sizes = found(&table, *b"stsz").and_then(|part| Sizes::read(part.of(bytes)));
        let (head, handler) = (head.unwrap_or_default(), media.handler);
        let of_times = times.as_ref().map_or(0.0, |times| times.duration);
        let durations = [media.duration, head.duration, of_times];
        let duration = durations.into_iter().find(|duration| *duration != 0.0).unwrap_or(0.0);
        let size = sizes.as_ref().map(|sizes| sizes.total);
        let bitrate = size.filter(|size| *size > 0.0 && duration > 0.0);
        let about = About {
            id: head.id,
            width: head.width,
            height: head.height,
            rotation: head.rotation,
            duration,
            bitrate: bitrate.map(|size| js::round(size * 8.0 / duration)),
            bytes: size,
            language: media.language,
            title: name.or(media.name),
            flags: Flags {
                is_enabled: Some(head.is_enabled),
                is_default: Some(head.is_enabled),
                ..Flags::default()
            },
        };
        let is_text = matches!(&handler, b"text" | b"sbtl");
        let places = table.iter().find(|part| matches!(&part.name, b"stco" | b"co64"));
        let texts = match (places, &sizes, &times) {
            (Some(part), Some(sizes), Some(times)) if is_text => {
                let places = places_in(part.of(bytes), part.name == *b"co64");
                let each = places.into_iter().zip(&sizes.each).zip(&times.each);
                each.map(|((place, size), time)| (place, *size, *time)).collect()
            }
            _ => Vec::new(),
        };
        let descriptions = found(&table, *b"stsd").filter(|part| part.len() >= 16)?;
        let entry = *boxes(bytes, descriptions.data + 8, descriptions.end).first()?;
        let (kind, own) = (entry.name, entry.of(bytes));
        let kind = match &handler {
            b"vide" => Kind::Video(Box::new(video_of(kind, own, &about, times.as_ref()))),
            b"soun" => Kind::Audio(Box::new(audio_of(kind, own, &about))),
            b"sbtl" | b"subt" | b"text" | b"clcp" | b"subp" => Kind::Subtitle(Box::new(SubtitleTrack {
                index: 0,
                id: about.id.map(f64::from),
                format: named(&SUBTITLES, kind).map_or_else(|| text_of(kind), str::to_owned),
                codec_id: Some(text_of(kind)),
                language: about.language.clone(),
                title: about.title.clone(),
                frame_count: sizes.as_ref().map(|sizes| sizes.count),
                flags: about.flags,
            })),
            _ => return None,
        };
        Some(Self {
            id: about.id,
            kind,
            chapters,
            texts,
        })
    }
}

/// Whether a track is only called what programs call all of theirs.
fn is_usual(name: &str) -> bool {
    let usual = ["VideoHandler", "SoundHandler", "Core Media ", "IsoMedia", "GPAC"];
    usual.iter().any(|usual| {
        let begin = name.get(..usual.len());
        begin.is_some_and(|begin| begin.eq_ignore_ascii_case(usual))
    })
}

/// What stands at the beginning of a track.
struct Head {
    id: Option<u32>,
    is_enabled: bool,
    duration: f64,
    width: f64,
    height: f64,
    rotation: f64,
}

impl Default for Head {
    /// A track that says nothing is there to be played.
    fn default() -> Self {
        Self {
            id: None,
            is_enabled: true,
            duration: 0.0,
            width: 0.0,
            height: 0.0,
            rotation: 0.0,
        }
    }
}

impl Head {
    fn read(bytes: &[u8], timescale: f64) -> Self {
        let mut slice = Slice::new(bytes, 0);
        let (version, flags) = (slice.u8(), slice.u24be());
        let (mut id, mut duration) = (0, 0.0);
        if version == 1 && slice.has(32) {
            slice.skip(16);
            id = slice.u32be();
            slice.skip(4);
            duration = slice.u64be();
        } else if slice.has(20) {
            slice.skip(8);
            id = slice.u32be();
            slice.skip(4);
            duration = slice.u32be().into();
        }
        slice.skip(16);
        // How it is turned, as a matrix.
        let mut part = || f64::from(slice.i32be()) / 65_536.0;
        let (a, b) = (part(), part());
        slice.skip(4);
        let mut part = || f64::from(slice.i32be()) / 65_536.0;
        let (c, d) = (part(), part());
        slice.skip(16);
        let mut size = || js::round(f64::from(slice.u32be()) / 65_536.0);
        let (width, height) = (size(), size());
        let mut rotation = js::round(b.atan2(a).to_degrees());
        if rotation < 0.0 {
            rotation += 360.0;
        }
        let is_nothing = [a, b, c, d].iter().all(|part| part.abs() < 0.01);
        if rotation >= 360.0 || is_nothing {
            rotation = 0.0;
        }
        Self {
            id: Some(id),
            is_enabled: flags & 1 != 0,
            duration: if timescale > 0.0 && duration > 0.0 {
                duration / timescale
            } else {
                0.0
            },
            width,
            height,
            rotation,
        }
    }
}

/// How many parts a second of a track has, how many seconds it lasts, and its language.
fn media_head(bytes: &[u8]) -> (f64, f64, Option<String>) {
    let mut slice = Slice::new(bytes, 0);
    if !slice.has(20) {
        return (0.0, 0.0, None);
    }
    let version = slice.u8();
    slice.skip(3);
    let (timescale, duration) = if version == 1 && slice.has(28) {
        slice.skip(16);
        (slice.u32be(), slice.u64be())
    } else {
        slice.skip(8);
        (slice.u32be(), f64::from(slice.u32be()))
    };
    let (timescale, language) = (f64::from(timescale), unpacked(slice.u16be()));
    let seconds = if timescale > 0.0 && duration > 0.0 {
        duration / timescale
    } else {
        0.0
    };
    (timescale, seconds, language)
}

/// When the samples of a track are.
struct Times {
    fps: Option<f64>,
    mode: Option<FpsMode>,
    count: f64,
    duration: f64,
    /// Those of the first ones.
    each: Vec<f64>,
}

impl Times {
    fn read(bytes: &[u8], timescale: f64) -> Option<Self> {
        let mut slice = Slice::new(bytes, 0);
        if !slice.has(8) || timescale <= 0.0 {
            return None;
        }
        slice.skip(4);
        let (mut samples, mut ticks) = (0.0, 0.0);
        let (mut others, mut usual, mut most) = (0, None, 0);
        let mut each = Vec::new();
        for _ in 0..slice.u32be().min(100_000) {
            if !slice.has(8) {
                break;
            }
            let (count, step) = (slice.u32be(), slice.u32be());
            for number in 0..count {
                if each.len() >= MOST_SAMPLES {
                    break;
                }
                each.push((ticks + f64::from(number) * f64::from(step)) / timescale);
            }
            if step > 0 {
                if count > most {
                    (most, usual) = (count, Some(step));
                }
                if usual != Some(step) && count > 1 {
                    others += 1;
                }
            }
            samples += f64::from(count);
            ticks += f64::from(count) * f64::from(step);
        }
        if samples == 0.0 || ticks <= 0.0 {
            return None;
        }
        let duration = ticks / timescale;
        // The last picture can stay for another time, and 29.97 in a second don't come out even.
        let is_variable = others >= 2 && f64::from(most) / samples < 0.92;
        Some(Self {
            fps: Some(samples / duration).filter(|fps| *fps > 0.5 && *fps < 1_000.0),
            mode: (samples >= 5.0).then_some(if is_variable {
                FpsMode::Variable
            } else {
                FpsMode::Constant
            }),
            count: samples,
            duration,
            each,
        })
    }
}

/// How large the samples of a track are.
struct Sizes {
    total: f64,
    count: f64,
    /// Those of the first ones.
    each: Vec<f64>,
}

impl Sizes {
    fn read(bytes: &[u8]) -> Option<Self> {
        let mut slice = Slice::new(bytes, 0);
        if !slice.has(12) {
            return None;
        }
        slice.skip(4);
        let (fixed, count) = (slice.u32be(), slice.u32be());
        if fixed > 0 {
            return Some(Self {
                total: f64::from(fixed) * f64::from(count),
                count: count.into(),
                each: vec![fixed.into(); MOST_SAMPLES.min(count as usize)],
            });
        }
        let (sizes, _) = bytes.get(12..).unwrap_or_default().as_chunks();
        let sizes = sizes
            .iter()
            .take((count as usize).min(500_000))
            .map(|size| u32::from_be_bytes(*size));
        Some(Self {
            total: nearest_f64(sizes.clone().map(u64::from).sum::<u64>()),
            count: count.into(),
            each: sizes.take(MOST_SAMPLES).map(f64::from).collect(),
        })
    }
}

/// Where the first parts of a track are in the file.
fn places_in(bytes: &[u8], is_long: bool) -> Vec<f64> {
    let mut slice = Slice::new(bytes, 0);
    if !slice.has(8) {
        return Vec::new();
    }
    slice.skip(4);
    let mut places = Vec::new();
    for _ in 0..slice.u32be().min(200) {
        if is_long && slice.has(8) {
            places.push(slice.u64be());
        } else if !is_long && slice.has(4) {
            places.push(slice.u32be().into());
        }
    }
    places
}

/// What is known of a track's encoding by itself goes before what was known of it.
fn take_config(video: &mut VideoTrack, config: VideoConfig) {
    video.profile = config.profile.or_else(|| video.profile.take());
    video.level = config.level.or_else(|| video.level.take());
    video.tier = config.tier.or(video.tier);
    video.bit_depth = config.bit_depth.or(video.bit_depth);
    video.chroma = config.chroma.map(str::to_owned).or_else(|| video.chroma.take());
    video.scan = config.scan.or(video.scan);
    video.ref_frames = config.ref_frames.or(video.ref_frames);
    video.sar = config.sar.or_else(|| video.sar.take());
    video.primaries = config.primaries.or(video.primaries);
    video.transfer = config.transfer.or(video.transfer);
    video.matrix = config.matrix.or(video.matrix);
    video.range = config.range.or(video.range);
    if video.dolby_vision.is_none() {
        video.hdr = config.hdr.map(str::to_owned).or_else(|| video.hdr.take());
    }
}

/// How many bits a track has in a second, as `btrt` says it: on average, or at the most.
fn bitrate_in(bytes: &[u8]) -> Option<f64> {
    let mut slice = Slice::new(bytes, 4);
    let (most, usual) = (slice.u32be(), slice.u32be());
    unless_zero(usual.into()).or_else(|| unless_zero(most.into()))
}

fn video_of(kind: Name, bytes: &[u8], about: &About, times: Option<&Times>) -> VideoTrack {
    let mut slice = Slice::new(bytes, 24);
    let width = unless_zero(slice.u16be().into()).unwrap_or(about.width);
    let height = unless_zero(slice.u16be().into()).unwrap_or(about.height);
    slice.skip(14);
    let length = slice.u8();
    let compressor = if (1..=31).contains(&length) {
        latin1(slice.slice(length.into()))
    } else {
        String::new()
    };
    let codec = named(&VIDEO, kind)
        .map(str::to_owned)
        .or_else(|| unless_empty(compressor));
    let (bit_depth, chroma) = match &kind {
        b"ap4h" | b"ap4x" => (Some(12.0), Some("4:4:4".to_owned())),
        [b'a', b'p', ..] => (Some(10.0), Some("4:2:2".to_owned())),
        _ => (None, None),
    };
    let mut video = VideoTrack {
        id: about.id.map(f64::from),
        codec: codec.unwrap_or_else(|| text_of(kind)),
        codec_id: Some(text_of(kind)),
        width,
        height,
        rotation: unless_zero(about.rotation),
        fps: times.and_then(|times| times.fps),
        fps_mode: times.and_then(|times| times.mode),
        frame_count: times.map(|times| times.count),
        bitrate: about.bitrate,
        duration: unless_zero(about.duration),
        stream_bytes: about.bytes,
        language: about.language.clone(),
        title: about.title.clone(),
        flags: about.flags,
        bit_depth,
        chroma,
        ..VideoTrack::default()
    };
    let mut shape = (1.0, 1.0);
    for part in boxes(bytes, 78, bytes.len()) {
        let own = part.of(bytes);
        let mut slice = Slice::new(own, 0);
        match &part.name {
            b"avcC" => take_config(&mut video, codecs::avc(own).unwrap_or_default()),
            b"hvcC" => take_config(&mut video, codecs::hevc(own).unwrap_or_default()),
            b"av1C" => take_config(&mut video, codecs::av1(own).unwrap_or_default()),
            b"vpcC" => take_config(&mut video, codecs::vp9(own)),
            b"dvcC" | b"dvvC" | b"dvwC" => {
                if let Some(vision) = codecs::dolby_vision(own) {
                    video.hdr = Some(vision.label.clone());
                    video.dolby_vision = Some(vision);
                }
            }
            b"colr" => colors(own, &mut video),
            b"pasp" if own.len() >= 8 => {
                let (wide, high) = (slice.u32be().max(1), slice.u32be().max(1));
                shape = (wide.into(), high.into());
                if wide != high {
                    video.sar = Some(format!("{wide}:{high}"));
                }
            }
            b"mdcv" if own.len() >= 24 => {
                slice.skip(16);
                let mut light = || f64::from(slice.u32be()) / 10_000.0;
                let (brightest, darkest) = (light(), light());
                if brightest > 0.0 {
                    video.mastering = Some(Mastering {
                        brightest: Some(brightest),
                        darkest: Some(darkest),
                        primaries: None,
                    });
                }
            }
            b"clli" if own.len() >= 4 => {
                video.max_cll = unless_zero(slice.u16be().into()).or(video.max_cll);
                video.max_fall = unless_zero(slice.u16be().into()).or(video.max_fall);
            }
            b"btrt" if own.len() >= 12 => {
                video.bitrate = video.bitrate.and_then(unless_zero).or_else(|| bitrate_in(own));
            }
            _ => {}
        }
    }
    let (wide, high) = (js::round(video.width * shape.0 / shape.1), video.height);
    let is_turned = matches!(saturating_usize(about.rotation), 90 | 270);
    let (wide, high) = if is_turned { (high, wide) } else { (wide, high) };
    video.display_width = Some(wide);
    video.display_height = Some(high);
    video.dar = aspect_of(wide, high);
    video
}

fn colors(bytes: &[u8], video: &mut VideoTrack) {
    let mut slice = Slice::new(bytes, 0);
    let is_long = bytes.starts_with(b"nclx");
    if !slice.has(10) || !(is_long || bytes.starts_with(b"nclc")) {
        return;
    }
    slice.skip(4);
    video.primaries = primaries_of(slice.u16be().into()).or(video.primaries);
    let transfer = slice.u16be().into();
    video.transfer = transfer_of(transfer).or(video.transfer);
    video.matrix = matrix_of(slice.u16be().into()).or(video.matrix);
    if is_long && slice.has(1) {
        let is_full = slice.u8() & 0x80 != 0;
        video.range = Some(if is_full { Range::Full } else { Range::Limited });
    }
    if video.dolby_vision.is_none() {
        let hdr = hdr_of(Some(transfer), video.transfer);
        video.hdr = hdr.map(str::to_owned).or_else(|| video.hdr.take());
    }
}

/// What a sound says of its own encoding goes before what was known of it, but for how many bits it has.
fn take_sound(audio: &mut AudioTrack, config: AudioConfig) {
    if let Some(codec) = config.codec {
        codec.clone_into(&mut audio.codec);
    }
    audio.profile = config.profile.or_else(|| audio.profile.take());
    audio.channels = config.channels.or(audio.channels);
    audio.layout = config.layout.or_else(|| audio.layout.take());
    audio.sample_rate = config.sample_rate.or(audio.sample_rate);
    audio.bit_depth = config.bit_depth.or(audio.bit_depth);
    audio.bitrate = audio.bitrate.or(config.bitrate);
    audio.spatial = config.spatial.map(str::to_owned).or_else(|| audio.spatial.take());
}

fn audio_of(kind: Name, bytes: &[u8], about: &About) -> AudioTrack {
    let mut slice = Slice::new(bytes, 8);
    let version = slice.u16be();
    slice.skip(6);
    let mut channels = f64::from(slice.u16be());
    let mut depth = f64::from(slice.u16be());
    slice.skip(4);
    let mut rate = js::round(f64::from(slice.u32be()) / 65_536.0);
    // QuickTime has more in its second and third version.
    let inside = match version {
        1 => 44,
        2 if bytes.len() >= 64 => {
            let mut slice = Slice::new(bytes, 32);
            let own = js::round(slice.f64be());
            rate = if own.is_nan() || own == 0.0 { rate } else { own };
            channels = unless_zero(slice.u32be().into()).unwrap_or(channels);
            slice.skip(4);
            depth = unless_zero(slice.u32be().into()).unwrap_or(depth);
            64
        }
        _ => 28,
    };
    let is_lossless = matches!(&kind, b"alac" | b"fLaC" | b"lpcm" | b"sowt" | b"twos");
    let has_depth = matches!(&kind, b"lpcm" | b"sowt" | b"twos" | b"in24" | b"in32");
    let mut audio = AudioTrack {
        id: about.id.map(f64::from),
        codec: named(&AUDIO, kind).map_or_else(|| text_of(kind), str::to_owned),
        codec_id: Some(text_of(kind)),
        channels: unless_zero(channels),
        layout: layout_of(unless_zero(channels)),
        sample_rate: unless_zero(rate),
        bit_depth: unless_zero(depth).filter(|_| has_depth),
        bitrate: about.bitrate,
        bitrate_mode: is_lossless.then_some(BitrateMode::Lossless),
        duration: unless_zero(about.duration),
        stream_bytes: about.bytes,
        language: about.language.clone(),
        title: about.title.clone(),
        flags: about.flags,
        ..AudioTrack::default()
    };
    for part in boxes(bytes, inside, bytes.len()) {
        let own = part.of(bytes);
        match &part.name {
            b"esds" => take_sound(&mut audio, codecs::esds(own)),
            b"dac3" => {
                if let Some(config) = codecs::ac3(own) {
                    // All that it says counts here, also where it says nothing.
                    audio.codec = "AC-3".into();
                    audio.channels = config.channels;
                    audio.layout = config.layout;
                    audio.sample_rate = config.sample_rate;
                    audio.bitrate = config.bitrate;
                }
            }
            b"dec3" => take_sound(&mut audio, codecs::eac3(own).unwrap_or_default()),
            b"alac" => {
                take_sound(&mut audio, codecs::alac(own));
                audio.bitrate_mode = Some(BitrateMode::Lossless);
            }
            b"dOps" => {
                let config = codecs::opus(own, true);
                take_sound(
                    &mut audio,
                    AudioConfig {
                        profile: None,
                        ..config
                    },
                );
            }
            b"dfLa" if own.len() >= 42 => {
                let packed = Slice::new(own, 18).u32be();
                let channels = f64::from(((packed >> 9) & 7) + 1);
                audio.codec = "FLAC".into();
                audio.sample_rate = unless_zero((packed >> 12).into()).or(audio.sample_rate);
                audio.channels = Some(channels);
                audio.layout = layout_of(Some(channels));
                audio.bit_depth = Some(f64::from(((packed >> 4) & 0x1f) + 1));
                audio.bitrate_mode = Some(BitrateMode::Lossless);
            }
            b"btrt" if own.len() >= 12 && audio.bitrate.is_none_or(|bitrate| bitrate == 0.0) => {
                audio.bitrate = bitrate_in(own);
            }
            _ => {}
        }
    }
    audio
}

fn tag(key: impl Into<String>, value: String) -> Tag {
    Tag {
        scope: Scope::General,
        key: key.into(),
        value,
    }
}

/// What the person's programs have noted.
fn user_data(bytes: &[u8], parsed: &mut Parsed, has_cover: bool) {
    for part in boxes_in(bytes) {
        let own = part.of(bytes);
        match &part.name {
            b"meta" => meta(own, parsed, has_cover),
            b"chpl" => chapters_in(own, &mut parsed.chapters),
            b"\xa9xyz" => {
                let text = quicktime_text(own);
                if let Some(place) = place_in(&text) {
                    parsed.place = Some(place);
                    parsed.tags.push(tag("GPS", text));
                }
            }
            name => {
                let text = || unless_empty(quicktime_text(own));
                if let Some((key, text)) = named(&TAGS, *name).and_then(|key| Some((key, text()?))) {
                    parsed.tags.push(tag(key, text));
                }
            }
        }
    }
}

/// The names of what Apple's programs note, as they write them for each other.
fn keys_in(bytes: &[u8], all: &[Bounds]) -> Vec<String> {
    let mut keys = Vec::new();
    for part in all.iter().filter(|part| part.name == *b"keys") {
        let mut slice = Slice::new(bytes, part.data);
        if !slice.has(8) {
            continue;
        }
        slice.skip(4);
        for _ in 0..slice.u32be().min(256) {
            if !slice.has(8) {
                break;
            }
            let length = slice.u32be() as usize;
            slice.skip(4);
            if length >= 8 {
                keys.push(slice.utf8(length - 8));
            }
        }
    }
    keys
}

/// The tags, as iTunes has them and as `QuickTime` does.
fn meta(bytes: &[u8], parsed: &mut Parsed, has_cover: bool) {
    // QuickTime leaves out the version and the flags sometimes.
    let begin = if bytes.len() >= 12 && bytes.starts_with(&[0; 4]) {
        4
    } else {
        0
    };
    let all = boxes(bytes, begin, bytes.len());
    let keys = keys_in(bytes, &all);
    let Some(list) = found(&all, *b"ilst") else { return };
    for item in boxes(bytes, list.data, list.end) {
        let parts = boxes(bytes, item.data, item.end);
        let Some(data) = found(&parts, *b"data").filter(|data| data.len() >= 8) else {
            continue;
        };
        let kind = Slice::new(bytes, data.data).u32be();
        let payload = data.of(bytes).get(8..).unwrap_or_default();
        if item.name == *b"covr" {
            if has_cover && parsed.cover.is_none() && (1..=2 << 20).contains(&payload.len()) {
                parsed.cover = Some(Cover {
                    mime: if kind == 14 { "image/png" } else { "image/jpeg" }.into(),
                    bytes: payload.into(),
                    description: None,
                });
            }
            continue;
        }
        let usual = named(&TAGS, item.name).map(str::to_owned);
        let label = if item.name == *b"----" {
            let name = found(&parts, *b"name").filter(|name| name.len() > 4);
            name.map(|name| utf8(name.of(bytes).get(4..).unwrap_or_default()))
        } else {
            let key = || keys.get((u32::from_be_bytes(item.name) as usize).checked_sub(1)?);
            usual.or_else(|| key().map(|key| plain_key(key).to_owned()))
        };
        let Some(label) = label.and_then(unless_empty) else {
            continue;
        };
        let value = match (kind, &item.name) {
            (1, _) => utf8(payload),
            (_, b"trkn" | b"disk") => {
                let mut slice = Slice::new(payload, 2);
                let (number, all) = (slice.u16be(), slice.u16be());
                match (number, all) {
                    _ if payload.len() < 6 => String::new(),
                    (0, _) => String::new(),
                    (number, 0) => number.to_string(),
                    (number, all) => format!("{number}/{all}"),
                }
            }
            (21, _) if payload.len() <= 4 => {
                let number = payload.iter().fold(0, |number, byte| (number << 8) | i32::from(*byte));
                number.to_string()
            }
            _ => String::new(),
        };
        if value.is_empty() {
            continue;
        }
        if label == "GPS" || label.to_lowercase().contains("location") {
            parsed.place = place_in(&value).or(parsed.place);
        }
        parsed.tags.push(tag(label, value));
    }
}

fn plain_key(key: &str) -> &str {
    match key.strip_prefix("com.apple.quicktime.") {
        Some("location.ISO6709") => "GPS",
        Some("make") => "Camera Make",
        Some("model") => "Camera Model",
        Some("software") => "Software",
        Some("creationdate") => "Recorded",
        Some("title") => "Title",
        Some("author") => "Author",
        Some("comment") => "Comment",
        Some(own) => own,
        None => key,
    }
}

/// A text with its length and its language before it, or as it is.
fn quicktime_text(bytes: &[u8]) -> String {
    let length = usize::from(Slice::new(bytes, 0).u16be());
    let text = bytes.get(4..4 + length).filter(|_| length > 0);
    utf8(text.unwrap_or(bytes))
}

/// The place in "+48.8566+002.3522+035.0/", as phones write it.
#[must_use]
pub fn place_in(text: &str) -> Option<Place> {
    fn number<'a>(text: &mut &'a str) -> Option<&'a str> {
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let rest = text.strip_prefix(['+', '-'])?;
        let whole = digits(rest);
        if whole == 0 {
            return None;
        }
        let fraction = rest
            .get(whole..)
            .and_then(|rest| rest.strip_prefix('.'))
            .map_or(0, digits);
        let end = 1 + whole + if fraction == 0 { 0 } else { 1 + fraction };
        let (number, rest) = text.split_at_checked(end)?;
        *text = rest;
        Some(number)
    }
    let mut left = trimmed(text);
    let (lat, lon) = (js::number(number(&mut left)?), js::number(number(&mut left)?));
    (lat.abs() <= 90.0 && lon.abs() <= 180.0).then(|| Place {
        lat,
        lon,
        altitude: number(&mut left).map(js::number),
    })
}

/// Each chapter ends where the next one begins.
pub(super) fn close(chapters: &mut [Chapter]) {
    let starts: Vec<f64> = chapters.iter().skip(1).map(|chapter| chapter.start).collect();
    for (chapter, next) in chapters.iter_mut().zip(starts) {
        chapter.end = Some(next);
    }
}

/// The chapters as Nero writes them.
fn chapters_in(bytes: &[u8], chapters: &mut Vec<Chapter>) {
    let mut slice = Slice::new(bytes, 0);
    if !slice.has(9) {
        return;
    }
    let version = slice.u8();
    slice.skip(if version == 1 { 7 } else { 3 });
    for index in 1..=usize::from(slice.u8().min(200)) {
        if !slice.has(9) {
            break;
        }
        let start = slice.u64be() / 10_000_000.0;
        let length = slice.u8();
        chapters.push(Chapter {
            index,
            start,
            title: unless_empty(slice.utf8(length.into())),
            ..Chapter::default()
        });
    }
    close(chapters);
}

/// The chapters as `QuickTime` has them: each is a text in the track.
async fn chapters_of(source: &mut Source, track: &Track) -> Done<Vec<Chapter>> {
    let mut chapters = Vec::new();
    for (place, size, start) in track.texts.iter().take(100) {
        if !(2.0..=1_024.0).contains(size) {
            continue;
        }
        let bytes = source.read(*place, *size).await?;
        let Some((length, text)) = bytes.split_first_chunk() else {
            continue;
        };
        let title = text.get(..u16::from_be_bytes(*length).into()).map(utf8);
        chapters.push(Chapter {
            index: chapters.len() + 1,
            start: *start,
            title: title.and_then(unless_empty),
            ..Chapter::default()
        });
    }
    close(&mut chapters);
    Ok(chapters)
}
