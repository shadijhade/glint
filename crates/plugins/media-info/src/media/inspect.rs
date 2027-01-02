//! Looks at a file: what it is by its bytes, what its container says, and what there is to say about that.

use super::other::packets_in;
use super::reader::Source;
use super::sidecars::beside;
use super::types::{Format, Report, VIDEO_TYPES, Wanted};
use super::{Parsed, audio, ebml, iso, notes, other, riff};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;

/// What a file is by its first bytes, whatever its name says. Only sound that begins as MP3 and as AAC do goes by its type.
#[must_use]
pub fn sniff(head: &[u8], kind: &str) -> Format {
    /// What the boxes are that an MP4 can begin with.
    const BOXES: [&[u8]; 6] = [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"];
    let has = |at: usize, sign: &[u8]| head.get(at..).is_some_and(|rest| rest.starts_with(sign));
    let is_long = head.len() >= 12;
    if is_long && BOXES.iter().any(|sign| has(4, sign)) {
        return if has(8, b"qt  ") {
            Format::QuickTime
        } else {
            Format::Mp4
        };
    }
    if has(0, &[0x1a, 0x45, 0xdf, 0xa3]) {
        return Format::Matroska;
    }
    if is_long {
        let is_riff = has(0, b"RIFF") || has(0, b"RF64");
        let found = [
            (is_riff && has(8, b"AVI "), Format::Avi),
            (is_riff && has(8, b"WAVE"), Format::Wav),
            (has(0, b"FORM") && (has(8, b"AIFF") || has(8, b"AIFC")), Format::Aiff),
            (has(0, b"fLaC"), Format::Flac),
            (has(0, b"OggS"), Format::Ogg),
            (has(0, b"caff"), Format::Caf),
            (has(0, b"FLV\x01"), Format::Flv),
            (has(0, &other::ASF), Format::Asf),
        ];
        if let Some((_, format)) = found.into_iter().find(|(is_it, _)| *is_it) {
            return format;
        }
    }
    let is_aac = kind == "aac";
    if has(0, b"ID3") {
        return if is_aac { Format::Aac } else { Format::Mp3 };
    }
    match head {
        [0xff, second, _, _, ..] if second & 0xf6 == 0xf0 && is_aac => Format::Aac,
        [0xff, second, _, _, ..] if second & 0xe0 == 0xe0 => Format::Mp3,
        _ if head.len() >= 576 && packets_in(head).is_some() => Format::MpegTs,
        _ => Format::Unknown,
    }
}

/// Looks at `item`.
pub async fn inspect(item: &Item, wanted: Wanted) -> Done<Report> {
    let (budget, page) = if wanted.is_quick {
        (2 << 20, 32 << 10)
    } else {
        (16 << 20, 64 << 10)
    };
    let mut source = Source::new(item, budget, page);
    let head = source.read(0.0, source.size.min(1_024.0)).await?;
    let mut report = Report {
        path: item.path.clone(),
        name: item.name.clone(),
        kind: item.kind(),
        size: item.size,
        ..Report::default()
    };
    if item.size == 0.0 {
        return Ok(report);
    }
    let (source, has_cover) = (&mut source, wanted.has_cover);
    let parsed = match sniff(&head, &report.kind) {
        Format::Unknown => Parsed::default(),
        Format::Mp4 | Format::QuickTime => iso::parse(source, has_cover).await?,
        Format::Matroska | Format::WebM => ebml::parse(source, has_cover, wanted.is_quick).await?,
        Format::Avi | Format::Wav => riff::parse(source).await?,
        Format::Aiff => riff::aiff(source).await?,
        Format::Mp3 => audio::mp3(source, has_cover).await?,
        Format::Flac => audio::flac(source, has_cover).await?,
        Format::Ogg => audio::ogg(source).await?,
        Format::Aac => audio::aac(source).await?,
        Format::Caf => audio::caf(source).await?,
        Format::Asf => other::asf(source).await?,
        Format::Flv => other::flv(source).await?,
        Format::MpegTs => other::television(source).await?,
    };
    report.container = parsed.container;
    report.video = parsed.video;
    report.audio = parsed.audio;
    report.subtitles = parsed.subtitles;
    report.chapters = parsed.chapters;
    report.attachments = parsed.attachments;
    report.tags = parsed.tags;
    report.cover = parsed.cover;
    report.place = parsed.place;
    let is_film = !report.video.is_empty() || VIDEO_TYPES.contains(&report.kind.as_str());
    if wanted.has_sidecars && is_film {
        report.sidecars = beside(item, !wanted.is_quick).await;
    }
    notes::add(&mut report);
    Ok(report)
}
